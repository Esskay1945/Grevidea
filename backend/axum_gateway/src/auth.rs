use crate::error::AppError;
use axum::{
    extract::FromRequestParts,
    http::request::Parts,
};
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Claims {
    pub sub: String,    // user_id (UUID)
    pub email: String,
    pub role: String,   // "user" | "admin"
    pub iat: i64,
    pub exp: i64,
}

impl Claims {
    pub fn new(user_id: Uuid, email: &str, role: &str, secret: &str) -> Result<String, AppError> {
        if !matches!(role, "admin" | "user") { return Err(AppError::Auth("Account unavailable".into())); }
        let now = Utc::now();
        let exp = now + Duration::hours(24);
        let claims = Claims {
            sub: user_id.to_string(),
            email: email.to_string(),
            role: role.to_string(),
            iat: now.timestamp(),
            exp: exp.timestamp(),
        };
        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret.as_bytes()),
        )
        .map_err(|e| AppError::Internal(format!("JWT encode error: {e}")))
    }

    pub fn verify(token: &str, secret: &str) -> Result<Claims, AppError> {
        let mut validation = Validation::default();
        validation.leeway = 0;
        let data = decode::<Claims>(
            token,
            &DecodingKey::from_secret(secret.as_bytes()),
            &validation,
        )
        .map_err(|_| AppError::Auth("Invalid or expired token".into()))?;
        Ok(data.claims)
    }
}

/// Axum extractor — extracts validated Claims from Authorization header
#[derive(Clone)]
pub struct AuthUser(pub Claims);

#[axum::async_trait]
impl FromRequestParts<crate::AppState> for AuthUser
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &crate::AppState) -> Result<Self, Self::Rejection> {
        let config = &state.config;
        let auth_header = parts
            .headers
            .get("Authorization")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::Auth("Missing Authorization header".into()))?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .ok_or_else(|| AppError::Auth("Authorization header must start with 'Bearer '".into()))?;

        let claims = Claims::verify(token, &config.jwt_secret)?;
        claims.check_session(state).await?;
        Ok(AuthUser(claims))
    }
}

/// Hash a password with bcrypt
pub fn hash_password(password: &str) -> Result<String, AppError> {
    bcrypt::hash(password, 12)
        .map_err(|e| AppError::Internal(format!("Hash error: {e}")))
}

/// Verify password against hash
pub fn verify_password(password: &str, hash: &str) -> Result<bool, AppError> {
    bcrypt::verify(password, hash)
        .map_err(|e| AppError::Internal(format!("Verify error: {e}")))
}

impl Claims {
    pub async fn check_session(&self, state: &crate::AppState) -> Result<(), AppError> {
        if self.exp <= Utc::now().timestamp() || !matches!(self.role.as_str(), "user" | "admin") {
            return Err(AppError::Auth("Session expired".into()));
        }
        let id = Uuid::parse_str(&self.sub).map_err(|_|AppError::Auth("Invalid session".into()))?;
        let valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=$1 AND role=$3 AND (password_changed_at IS NULL OR password_changed_at < to_timestamp($2::bigint)))")
            .bind(id).bind(self.iat).bind(&self.role).fetch_one(&state.db).await?;
        if !valid { return Err(AppError::Auth("Session expired. Sign in again.".into())); }
        Ok(())
    }
}
