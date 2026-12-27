use dotenvy::dotenv;
use std::env;

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub brain_url: String,
    pub brain_service_token: String,
    pub jwt_secret: String,
    pub google_client_id: Option<String>,
    pub port: u16,
    pub cpcb_api_key: Option<String>,
    pub openaq_api_key: Option<String>,
    pub fcm_server_key: Option<String>,
    pub openweather_api_key: String,
    // SMTP for direct civic email dispatch
    pub smtp_host: Option<String>,
    pub smtp_port: u16,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from_email: String,
    pub smtp_from_name: String,
    pub civic_grievance_email: String,
}

impl Config {
    pub fn from_env() -> Self {
        dotenv().ok();
        let brain_service_token = env::var("BRAIN_SERVICE_TOKEN").expect("BRAIN_SERVICE_TOKEN required");
        assert!(brain_service_token.len() >= 32 && brain_service_token.is_ascii()
            && brain_service_token.trim() == brain_service_token
            && env::var("JWT_SECRET").ok().as_ref() != Some(&brain_service_token),
            "Use a separate brain service token of at least 32 ASCII bytes");
        let url = reqwest::Url::parse(&env::var("BRAIN_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".into()))
            .expect("Invalid BRAIN_URL");
        assert!(url.username().is_empty() && url.password().is_none() && url.query().is_none()
            && url.fragment().is_none() && (url.scheme() == "https" ||
            (url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))),
            "BRAIN_URL requires HTTPS or loopback HTTP, without credentials");
        Self {
            brain_service_token,
            database_url: env::var("DATABASE_URL")
                .expect("DATABASE_URL must be set (Supabase connection string)"),
            brain_url: url.as_str().trim_end_matches('/').to_owned(),
            jwt_secret: { let secret = env::var("JWT_SECRET").expect("JWT_SECRET is required"); assert!(secret.len() >= 32 && !secret.contains("change-in-production"), "JWT_SECRET must be unique and at least 32 bytes"); secret },
            google_client_id: env::var("GOOGLE_CLIENT_ID").ok().map(|v| v.trim().to_string()),
            port: env::var("GATEWAY_PORT")
                .unwrap_or_else(|_| "3000".to_string())
                .parse()
                .unwrap_or(3000),
            cpcb_api_key: env::var("CPCB_API_KEY").ok(),
            openaq_api_key: env::var("OPENAQ_API_KEY").ok(),
            fcm_server_key: env::var("FCM_SERVER_KEY").ok(),
            openweather_api_key: env::var("OPENWEATHER_API_KEY").unwrap_or_default(),
            smtp_host: env::var("SMTP_HOST").ok(),
            smtp_port: env::var("SMTP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(587),
            smtp_username: env::var("SMTP_USERNAME").ok(),
            smtp_password: env::var("SMTP_PASSWORD").ok(),
            smtp_from_email: env::var("SMTP_FROM_EMAIL").unwrap_or_else(|_| "noreply@grevidea.app".to_string()),
            smtp_from_name: env::var("SMTP_FROM_NAME").unwrap_or_else(|_| "Grevidea Civic Platform".to_string()),
            civic_grievance_email: env::var("CIVIC_GRIEVANCE_EMAIL").unwrap_or_else(|_| "mc@thanecity.gov.in".to_string()),
        }
    }
}
