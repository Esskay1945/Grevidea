/// GCI Brain HTTP Client
/// The Axum gateway calls the Python Brain when LLM reasoning is needed.
/// For deterministic tools, Axum handles them directly without hitting the Brain.

use crate::{config::Config, error::AppError};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::warn;

#[derive(Debug, Clone, Serialize)]
pub struct BrainChatRequest {
    pub message: String,
    pub user_id: String,
    pub context: Option<Value>,
    pub mode: Option<String>, // "direct" | "socratic"
}

#[derive(Debug, Deserialize)]
pub struct BrainChatResponse {
    pub response: String,
    #[serde(default)]
    pub tools_used: Vec<String>,
    #[serde(default)]
    pub memory_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrainEventRequest {
    pub event_type: String,
    pub source: String,
    pub data: Value,
    pub severity: String,
    pub user_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct BrainToolResponse {
    pub success: bool,
    pub result: Value,
    pub tool_name: String,
    pub duration_ms: f64,
}

#[derive(Clone)]
pub struct BrainClient {
    pub http: Client,
    pub base_url: String,
    service: Client,
    token: String,
}

impl BrainClient {
    pub fn new(config: &Config) -> Self {
        Self {
            http: Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .expect("Failed to build HTTP client"),
            base_url: config.brain_url.clone(),
            service: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(std::time::Duration::from_secs(3))
                .timeout(std::time::Duration::from_secs(75))
                .build().expect("Brain client"),
            token: config.brain_service_token.clone(),
        }
    }

    /// Only this client carries the service credential. External APIs use http.
    pub async fn call<T: serde::de::DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T, AppError> {
        let result = self.service.post(format!("{}/brain/{path}", self.base_url))
            .bearer_auth(&self.token).json(body).send().await
            .map_err(|_| AppError::BrainUnavailable("service".into()))?;
        match result.status().as_u16() {
            200 => result.json().await.map_err(|_| AppError::BrainUnavailable("invalid response".into())),
            400 | 422 => Err(AppError::BadRequest("Invalid feature inputs".into())),
            404 => Err(AppError::NotFound("Unknown feature".into())),
            _ => Err(AppError::BrainUnavailable("service".into())),
        }
    }

    pub async fn reason(&self, req: BrainChatRequest) -> Result<BrainChatResponse, AppError> {
        if req.message.trim().is_empty() || req.message.len() > 8192 ||
            !matches!(req.mode.as_deref(), None | Some("direct" | "socratic")) {
            return Err(AppError::BadRequest("Invalid message or mode".into()));
        }
        self.call("chat", &req).await
    }

    /// Log an event into Brain Mythos memory (fire-and-forget, non-blocking)
    pub async fn log_event(&self, event_type: &str, user_id: Option<&str>, data: Value) {
        let req = BrainEventRequest {
            event_type: event_type.to_string(),
            source: "axum_gateway".to_string(),
            data,
            severity: "info".to_string(),
            user_id: user_id.map(|s| s.to_string()),
        };
        let client = self.clone();
        tokio::spawn(async move {
            if client.call::<Value>("event", &req).await.is_err() {
                warn!("Brain event was not recorded");
            }
        });
    }

    pub async fn status(&self) -> Result<Value, AppError> {
        self.call("ready", &serde_json::json!({})).await
    }
}
