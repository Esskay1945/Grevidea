/// EPIC 1: GCI Brain Proxy Tools (T01–T08)
/// These tools require LLM reasoning — Axum proxies them to the Python GCI Brain.
/// The Brain handles: ClimateGPT, Misinformation Detector, JITAI, Spillover,
/// Disaster Risk Predictor, Eco Persona, Morning Brief, Anxiety Companion.

use crate::{auth::AuthUser, brain_client::BrainChatRequest, error::AppResult, models::*, AppState};
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

// ── T01 — ClimateGPT (RAG-based verified climate chatbot) ────────────────────

#[derive(Deserialize)]
pub struct ClimateGptRequest {
    pub message: String,
    pub mode: Option<String>,
    #[serde(default)]
    pub web_search: Option<bool>,
    #[serde(default)]
    pub paper_search: Option<bool>,
}

#[derive(Serialize)]
pub struct ClimateGptResponse {
    pub response: String,
    pub tools_used: Vec<String>,
    pub sources: Vec<String>,
}

pub async fn climate_gpt(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ClimateGptRequest>,
) -> AppResult<Json<ApiResponse<ClimateGptResponse>>> {
    let brain_req = BrainChatRequest {
        message: req.message,
        user_id: auth.0.sub.clone(),
        context: Some(json!({
            "feature": "climate_gpt",
            "web_search": req.web_search,
            "paper_search": req.paper_search,
        })),
        mode: req.mode.or(Some("direct".to_string())),
    };

    let resp = state.brain.reason(brain_req).await?;

    Ok(Json(ApiResponse::ok(ClimateGptResponse {
        response: resp.response,
        tools_used: resp.tools_used,
        sources: resp.memory_refs,
    })))
}

// ── T02 — Misinformation Detector ────────────────────────────────────────────

#[derive(Deserialize)]
pub struct MisinfRequest {
    pub claim: String,
}

#[derive(Serialize)]
pub struct MisinfResult {
    pub verdict: String,
    pub confidence: f64,
    pub explanation: String,
    pub sources: Vec<String>,
}

pub async fn detect_misinformation(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<MisinfRequest>,
) -> AppResult<Json<ApiResponse<MisinfResult>>> {
    let brain_req = BrainChatRequest {
        message: format!(
            "FACT_CHECK_REQUEST: Analyze this climate claim and determine if it is true, false, or misleading. \
             Use retrieved scientific sources only. Return JSON with verdict (true/false/misleading/unverified), confidence (0-1), explanation, and sources (URLs). If verification is unavailable use unverified and confidence 0. Claim: \"{}\"",
            req.claim
        ),
        user_id: auth.0.sub.clone(),
        context: Some(json!({ "feature": "misinformation_detector" })),
        mode: Some("direct".to_string()),
    };

    let resp = state.brain.reason(brain_req).await?;

    let parsed: Value=serde_json::from_str(resp.response.trim().trim_start_matches("```json").trim_end_matches("```").trim()).unwrap_or(json!({}));
    let raw_verdict=parsed["verdict"].as_str().unwrap_or("unverified");
    let sources=resp.memory_refs;
    let verdict=if sources.is_empty() || !["true","false","misleading"].contains(&raw_verdict) {"unverified"} else {raw_verdict};
    let confidence=if verdict=="unverified" {0.0} else {parsed["confidence"].as_f64().unwrap_or(0.0).clamp(0.0,1.0)};
    Ok(Json(ApiResponse::ok(MisinfResult {verdict:verdict.into(),confidence,explanation:parsed["explanation"].as_str().unwrap_or(&resp.response).to_string(),sources})))

}

// ── T03 — JITAI Nudge Engine ─────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct NudgeRequest {
    pub context: Value,
}

#[derive(Serialize)]
pub struct NudgeResult {
    pub nudge_type: String,
    pub message: String,
    pub action_url: Option<String>,
    pub urgency: String,
}

pub async fn get_nudge(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<NudgeRequest>,
) -> AppResult<Json<ApiResponse<NudgeResult>>> {
    let brain_req = BrainChatRequest {
        message: format!(
            "JITAI_REQUEST: Generate a personalized, context-aware motivational nudge. \
             User context: {}. Generate one short, actionable nudge (max 2 sentences).",
            req.context
        ),
        user_id: auth.0.sub.clone(),
        context: Some(json!({ "feature": "jitai_nudge", "user_context": req.context })),
        mode: Some("direct".to_string()),
    };

    let resp = state.brain.reason(brain_req).await?;

    Ok(Json(ApiResponse::ok(NudgeResult {
        nudge_type: "behavioral".to_string(),
        message: resp.response,
        action_url: Some("/api/v1/carbon/log".to_string()),
        urgency: "low".to_string(),
    })))
}

// ── T04 — Spillover Effect Analyzer ──────────────────────────────────────────

#[derive(Deserialize)]
pub struct SpilloverRequest {
    pub days: Option<i64>,
}

pub async fn analyze_spillover(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SpilloverRequest>,
) -> AppResult<Json<ApiResponse<Value>>> {
    let days=req.days.unwrap_or(30);
    let result=super::planning::decide(&state,&auth,"spillover_analyzer",&json!({"days":days})).await?
        .ok_or_else(||crate::error::AppError::BrainUnavailable("Missing analysis".into()))?;
    Ok(Json(ApiResponse::ok(json!({"analysis":result,"period_days":days}))))
}

// ── T05 — Disaster Risk Predictor ────────────────────────────────────────────

#[derive(Deserialize)]
pub struct DisasterRiskRequest {
    pub city: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

#[derive(Serialize)]
pub struct DisasterRiskResult {
    pub city: String,
    pub risk_type: String,
    pub risk_score: Option<f64>,
    pub risk_label: String,
    pub factors: Value,
    pub ai_explanation: String,
}

pub async fn predict_disaster_risk(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<DisasterRiskRequest>,
) -> AppResult<Json<ApiResponse<Vec<DisasterRiskResult>>>> {
    let (Some(lat),Some(lon))=(req.lat,req.lon) else {
        return Err(crate::error::AppError::BadRequest("Coordinates required for local assessment".into()))
    };
    super::live::validate_coordinates(lat,lon)?;
    let count:i64=sqlx::query_scalar(
        "SELECT count(*) FROM pollution_reports WHERE status='open' AND severity>=3
         AND created_at BETWEEN now()-interval '7 days' AND now()
         AND ST_DWithin(location,ST_SetSRID(ST_MakePoint($1,$2),4326)::geography,5000)")
        .bind(lon).bind(lat).fetch_one(&state.db).await?;
    let weather=super::live::fetch(&state,"https://api.open-meteo.com/v1/forecast",
        &[("latitude",lat.to_string()),("longitude",lon.to_string()),("current","temperature_2m,precipitation".into())]).await?;
    if !weather["current"]["time"].is_string() || !weather["current"]["precipitation"].is_number(){
        return Err(crate::error::AppError::BrainUnavailable("Weather unavailable".into()))
    }
    let factors=json!({"reports_5km_7days":count,"current_weather":weather["current"],
        "weather_units":weather["current_units"],"source":"Open-Meteo and community reports"});
    let resp=state.brain.reason(BrainChatRequest {
        message:"Describe the supplied local evidence and uncertainty. Do not forecast a disaster, suggest a probability or issue warnings. Refer to official local alerts.".into(),
        user_id:auth.0.sub,mode:Some("direct".into()),
        context:Some(json!({"feature":"disaster_risk_predictor","observations":factors})),
    }).await?;
    Ok(Json(ApiResponse::ok(vec![DisasterRiskResult {
        city:req.city, risk_type:"local_context".into(), risk_score:None,
        risk_label:"Unscored observations, not an official alert".into(),factors,ai_explanation:resp.response,
    }])))
}

async fn recent_activity(state:&AppState, auth:&AuthUser)->AppResult<Value> {
    let uid=Uuid::parse_str(&auth.0.sub).map_err(|_|crate::error::AppError::Auth("Invalid account".into()))?;
    let rows:Vec<Value>=sqlx::query_scalar(
        "SELECT jsonb_build_object('category',category,'entries',count(*),'estimated_delta_kg',sum(co2_delta_kg))
         FROM activity_events WHERE user_id=$1 AND occurred_at BETWEEN now()-interval '30 days' AND now() GROUP BY category")
        .bind(uid).fetch_all(&state.db).await?;
    Ok(json!(rows))
}

// ── T06 — Eco Persona Generator ──────────────────────────────────────────────

pub async fn generate_eco_persona(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<ApiResponse<Value>>> {
    let brain_req = BrainChatRequest {
        message: "ECO_PERSONA_REQUEST: Analyze this user's eco-behavior from the supplied activity summary \
                  (transport choices, food habits, civic actions, gamification patterns) and \
                  generate a rich Eco Persona profile. Include: persona archetype name, \
                  3 key strengths, 2 growth areas, and a motivational tagline.".to_string(),
        user_id: auth.0.sub.clone(),
        context: Some(json!({ "feature": "eco_persona_generator", "last_30_days": recent_activity(&state, &auth).await? })),
        mode: Some("direct".to_string()),
    };

    let resp = state.brain.reason(brain_req).await?;

    if let Ok(uid) = Uuid::parse_str(&auth.0.sub) {
        let _ = sqlx::query("UPDATE users SET eco_persona = $1 WHERE id = $2")
            .bind(&resp.response)
            .bind(uid)
            .execute(&state.db).await;
    }

    Ok(Json(ApiResponse::ok(json!({
        "persona": resp.response,
        "generated_at": chrono::Utc::now(),
    }))))
}

// ── T07 — Morning Brief Composer ─────────────────────────────────────────────

pub async fn get_morning_brief(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<ApiResponse<Value>>> {
    let brain_req = BrainChatRequest {
        message: "MORNING_BRIEF_REQUEST: Compose a personalized daily eco-brief for this user. \
                  Include: only available activity evidence and \
                  a motivational insight from their logged activity. Keep it under 150 words.".to_string(),
        user_id: auth.0.sub.clone(),
        context: Some(json!({ "feature": "morning_brief", "last_30_days": recent_activity(&state, &auth).await? })),
        mode: Some("direct".to_string()),
    };

    let resp = state.brain.reason(brain_req).await?;
    Ok(Json(ApiResponse::ok(json!({
        "brief": resp.response,
        "date": chrono::Utc::now().format("%A, %B %d").to_string(),
    }))))
}

// ── T08 — Climate Anxiety Companion ──────────────────────────────────────────

#[derive(Deserialize)]
pub struct AnxietyRequest {
    pub feeling: String,
    pub intensity: u8,
}

pub async fn anxiety_companion(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<AnxietyRequest>,
) -> AppResult<Json<ApiResponse<Value>>> {
    if req.intensity>10 || req.feeling.trim().is_empty() || req.feeling.len()>500 {
        return Err(crate::error::AppError::BadRequest("Invalid feeling or intensity".into()))
    }
    let brain_req = BrainChatRequest {
        message: format!(
            "CLIMATE_ANXIETY_REQUEST: This user is feeling '{}' about climate change \
             at intensity {}/10. Respond with empathy, validate their feelings, \
             provide one grounding technique, and end with one small actionable step \
             they can take today that will actually make a difference. \
             Be warm, not preachy. Max 200 words.",
            req.feeling, req.intensity
        ),
        user_id: auth.0.sub.clone(),
        context: Some(json!({
            "feature": "climate_anxiety_companion",
            "feeling": req.feeling,
            "intensity": req.intensity,
        })),
        mode: Some("socratic".to_string()),
    };

    let resp = state.brain.reason(brain_req).await?;

    Ok(Json(ApiResponse::ok(json!({
        "response": resp.response,
        "points_earned": 0,
        "resources": [
            "Climate Anxiety Support Network (CASN)",
            "Good Grief Network",
            "Climate Psychology Alliance"
        ]
    }))))
}
