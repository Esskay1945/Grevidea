//! Grevidea Gateway — Android-Ready Axum API Server
//!
//! Architecture:
//!   Android App → Axum Gateway (port 3000) → GCI Brain (port 8000)
//!
//! Route namespaces:
//!   /api/v1/*   — Public Android REST API (JWT required for most)
//!   /health     — Health check (public)

mod auth;
mod brain_client;
mod config;
mod error;
mod models;
mod tools;

use axum::{
    http::Method,
    response::Json,
    routing::{delete, get, post, put},
    Router,
};
use brain_client::BrainClient;
use config::Config;
use serde_json::json;
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

/// Shared application state — injected into every handler
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub brain: BrainClient,
    pub config: Arc<Config>,
    pub live_changes: tokio::sync::broadcast::Sender<()>,
}

impl axum::extract::FromRef<AppState> for Arc<Config> {
    fn from_ref(state: &AppState) -> Self {
        state.config.clone()
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize structured logging
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| "grevidea_gateway=debug,tower_http=info".into()))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = Config::from_env();
    let port = config.port;

    info!("🌿 Grevidea Gateway starting on port {port}");
    info!("🧠 GCI Brain endpoint: {}", config.brain_url);

    // Connect to Supabase PostgreSQL (PgBouncer pooler compatible)
    use sqlx::postgres::PgConnectOptions;
    use std::str::FromStr;

    let pg_options = match PgConnectOptions::from_str(&config.database_url) {
        Ok(opts) => opts.statement_cache_capacity(0),
        Err(_) => anyhow::bail!("Invalid database configuration"),
    };

    let db = match PgPoolOptions::new()
        .max_connections(20)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect_with(pg_options.clone())
        .await
    {
        Ok(pool) => {
            info!("✅ Database connected to PostgreSQL (PgBouncer mode, statement cache disabled)");
            pool
        }
        Err(e) => {
            tracing::warn!("⚠️  Database connection not immediately established: {e}. Running with lazy pool.");
            PgPoolOptions::new()
                .max_connections(20)
                .connect_lazy_with(pg_options)
        }
    };

    let brain = BrainClient::new(&config);
    let config = Arc::new(config);

    let (live_changes,_)=tokio::sync::broadcast::channel(128);
    let state = AppState { db, brain, config,live_changes };
    tokio::spawn(tools::delivery::run_worker(state.clone()));
    tokio::spawn(tools::realtime::listen_changes(state.clone()));

    // Native clients do not require CORS. Opt in to a trusted web origin.
    let cors = CorsLayer::new()
        .allow_origin(std::env::var("WEB_ORIGIN").ok().and_then(|s| s.parse::<axum::http::HeaderValue>().ok()).filter(|v| v != "*").into_iter().collect::<Vec<_>>())
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS])
        .allow_headers([axum::http::header::AUTHORIZATION, axum::http::header::CONTENT_TYPE]);

    let app = Router::new()
        .route("/api/v1/live",get(tools::realtime::connect))
        .route("/api/v1/activities",get(tools::analytics::history).post(tools::analytics::record))
        .route("/api/v1/baseline",get(tools::analytics::get_baseline).post(tools::analytics::save_baseline))
        .route("/api/v1/transit/infer",post(tools::transit::infer))
        .route("/api/v1/hazards",get(tools::hazards::alerts))
        .route("/api/v1/rewards/:id/cancel",post(tools::delivery::cancel_reward))
        .route("/api/v1/deliveries",get(tools::delivery::list))
        .route("/api/v1/deliveries/:id/retry",post(tools::delivery::retry))
        .route("/api/v1/trusted-contacts",get(tools::delivery::contacts).post(tools::delivery::save_contact))
        .route("/api/v1/trusted-contacts/:id",delete(tools::delivery::delete_contact))
        .route("/integrations/delivery/receipt",post(tools::delivery::callback))
        .route("/api/v1/integrations/readiness",get(tools::delivery::readiness))
        // ── Health ───────────────────────────────────────────────────
        .route("/api/v1/location/search", get(tools::live::geocode))
        .route("/api/v1/location/address", get(tools::live::reverse_geocode))
        .route("/api/v1/location/route", post(tools::live::route))
        .route("/api/v1/habits/claim", post(tools::live::claim_habit))
        .route("/api/v1/rewards/redeem", post(tools::live::redeem_reward))
        .route("/api/v1/weather", get(tools::live::weather))
        .route("/api/v1/shelters", get(tools::live::shelters))
        .route("/api/v1/mutual-aid", get(tools::live::nearby_aid).post(tools::live::create_aid))
        .route("/api/v1/mutual-aid/:id/coordinate", post(tools::live::coordinate_aid))
        .route("/api/v1/carpool/nearby", get(tools::live::nearby_carpools))
        .route("/api/v1/carpool/:id/book", post(tools::live::book_carpool))
        .route("/health", get(health_check))
        .route("/", get(root_info))

        // ── EPIC 6: Auth & User (T49–T54) ────────────────────────────
        .route("/api/v1/auth/register", post(tools::platform::register))
        .route("/api/v1/auth/google", post(tools::google_auth::google_auth))
        .route("/api/v1/auth/google/link", post(tools::google_auth::link_google))
        .route("/api/v1/auth/password", post(tools::platform::change_password))
        .route("/api/v1/auth/login",    post(tools::platform::login))
        .route("/api/v1/user/profile",  get(tools::platform::get_profile))
        .route("/api/v1/user/profile",  put(tools::platform::update_profile))
        .route("/api/v1/user/delete",   delete(tools::platform::delete_account))
        .route("/api/v1/user/follow/:target_id",   post(tools::platform::follow_user))
        .route("/api/v1/user/unfollow/:target_id", delete(tools::platform::unfollow_user))

        // ── EPIC 2: Carbon Footprint (T09–T18) ───────────────────────
        .route("/api/v1/carbon/calculate",   post(tools::footprint::carbon_calc))
        .route("/api/v1/carbon/log",         post(tools::footprint::log_carbon_trip))
        .route("/api/v1/carbon/history",     get(tools::footprint::carbon_history))
        .route("/api/v1/carbon/budget",      post(tools::footprint::set_carbon_budget))
        .route("/api/v1/carbon/food",        post(tools::footprint::food_carbon))
        .route("/api/v1/carbon/compare",     get(tools::footprint::carbon_comparison))

        // ── EPIC 4: Civic & AQI (T29–T38) ────────────────────────────
        .route("/api/v1/aqi",                get(tools::civic::get_aqi))
        .route("/api/v1/aqi/route",          post(tools::civic::score_route_aqi))
        .route("/api/v1/green-zones",        get(tools::civic::find_green_zones))
        .route("/api/v1/reports",            get(tools::civic::get_pollution_reports).post(tools::civic::submit_pollution_report))
        .route("/api/v1/civic/email",        post(tools::civic::send_civic_email))
        .route("/api/v1/rti/draft",          post(tools::civic::draft_rti))
        .route("/api/v1/sos",                post(tools::civic::create_sos))
        .route("/api/v1/sos/nearby",         get(tools::civic::get_nearby_sos))

        // ── EPIC 5: Gamification (T39–T48) ────────────────────────────
        .route("/api/v1/points",             get(tools::gamification::get_points_balance))
        .route("/api/v1/achievements",       get(tools::gamification::list_achievements))
        .route("/api/v1/achievements/check", post(tools::gamification::check_achievements))
        .route("/api/v1/leaderboard",        get(tools::gamification::get_leaderboard))
        .route("/api/v1/streak",             get(tools::gamification::get_streak))
        .route("/api/v1/squads",             post(tools::gamification::create_squad))
        .route("/api/v1/impact",             post(tools::gamification::translate_impact))
        .route("/api/v1/feed",               get(tools::gamification::get_feed))
        .route("/api/v1/feed",               post(tools::gamification::create_post))
        .route("/api/v1/campaigns",          post(tools::gamification::create_campaign))

        // ── EPIC 3: Marketplace (T19–T28) ─────────────────────────────
        .route("/api/v1/marketplace",          get(tools::marketplace::get_marketplace))
        .route("/api/v1/marketplace",          post(tools::marketplace::list_carbon_credits))
        .route("/api/v1/marketplace/borrow/:listing_id", post(tools::marketplace::request_borrow))
        .route("/api/v1/gigs",                 get(tools::marketplace::get_gigs))
        .route("/api/v1/gigs",                 post(tools::marketplace::post_gig))
        .route("/api/v1/carpool",              get(tools::marketplace::get_carpools))
        .route("/api/v1/carpool",              post(tools::marketplace::post_carpool))

        // ── EPIC 1: GCI Brain Proxy (T01–T08) ─────────────────────────
        .route("/api/v1/ai/chat",              post(tools::gci_proxy::climate_gpt))
        .route("/api/v1/ai/factcheck",         post(tools::gci_proxy::detect_misinformation))
        .route("/api/v1/ai/nudge",             post(tools::gci_proxy::get_nudge))
        .route("/api/v1/ai/spillover",         post(tools::gci_proxy::analyze_spillover))
        .route("/api/v1/ai/disaster-risk",     post(tools::gci_proxy::predict_disaster_risk))
        .route("/api/v1/ai/eco-persona",       post(tools::gci_proxy::generate_eco_persona))
        .route("/api/v1/ai/morning-brief",     get(tools::gci_proxy::get_morning_brief))
        .route("/api/v1/ai/anxiety",           post(tools::gci_proxy::anxiety_companion))

        // ── EPIC 6: Learning (T57) ────────────────────────────────────
        .route("/api/v1/learn/cards",          get(tools::platform::get_daily_cards))
        .route("/api/v1/learn/cards/:card_id/complete", post(tools::platform::complete_card))

        // ── Internal Tool Dispatcher (called by GCI Brain Python proxy) ──
        .route("/internal/tools/:tool_name",   post(tools::internal::dispatch_internal_tool))

        // ── NEW: EPIC 2 Expansion — Telemetry (T10,T14,T15,T16,T17) ──────
        .route("/api/v1/transport/detect",     post(tools::footprint::detect_transport_mode))
        .route("/api/v1/lifestyle/infer",      post(tools::footprint::infer_lifestyle))
        .route("/api/v1/health/correlation",   get(tools::footprint::correlate_health_planet))
        .route("/api/v1/supply-chain/trace",   post(tools::footprint::trace_supply_chain))
        .route("/api/v1/carbon/weekly-report", get(tools::footprint::weekly_carbon_report))

        // ── NEW: EPIC 3 Expansion — Marketplace (T19b,T20,T24,T25,T26,T27,T28) ─
        .route("/api/v1/marketplace/trade",        post(tools::marketplace::execute_trade))
        .route("/api/v1/scan/product",             post(tools::marketplace::scan_product))
        .route("/api/v1/products/alternatives",    post(tools::marketplace::recommend_alternatives))
        .route("/api/v1/marketplace/verify-seller", post(tools::marketplace::verify_seller))
        .route("/api/v1/offsets/suggest",          post(tools::marketplace::suggest_offsets))
        .route("/api/v1/marketplace/impact",       get(tools::marketplace::marketplace_impact))
        .route("/api/v1/marketplace/circular-stats", get(tools::marketplace::circular_economy_stats))

        // ── NEW: EPIC 4 Expansion — Civic (T30,T32,T35,T38) ──────────────
        .route("/api/v1/aqi/heatmap",              get(tools::civic::generate_aqi_heatmap))
        .route("/api/v1/pollution/sources",        get(tools::civic::map_pollution_sources))
        .route("/api/v1/civic/projects",           get(tools::civic::get_municipal_projects))
        .route("/api/v1/civic/vote",               post(tools::civic::vote_for_project))
        .route("/api/v1/health/aqi-impact",        post(tools::civic::explain_health_impact))

        // ── NEW: EPIC 5 Expansion — Gamification (T45) ───────────────────
        .route("/api/v1/challenges",               get(tools::gamification::generate_daily_challenges))
        .route("/api/v1/challenges/:challenge_id/complete", post(tools::gamification::complete_challenge))

        // ── NEW: EPIC 6 Expansion — Platform (T51,T52,T55,T56,T58) ───────
        .route("/api/v1/user/behavior",            get(tools::platform::analyze_behavior))
        .route("/api/v1/analytics/anomaly",        post(tools::platform::explain_anomaly))
        .route("/api/v1/notifications/send",       post(tools::platform::send_notification))
        .route("/api/v1/nudge/schedule",           post(tools::platform::schedule_nudge))
        .route("/api/v1/nudge/schedules",          get(tools::platform::get_nudge_schedules))
        .route("/api/v1/admin/override",           post(tools::platform::admin_override))

        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await?;

    info!("🚀 Grevidea Gateway live at http://0.0.0.0:{port}");
    info!("📱 Android endpoints: http://0.0.0.0:{port}/api/v1/*");
    info!("💚 Health: http://0.0.0.0:{port}/health");

    axum::serve(listener, app).await?;
    Ok(())
}

async fn health_check(axum::extract::State(state): axum::extract::State<AppState>) -> Json<serde_json::Value> {
    let connected = tokio::time::timeout(std::time::Duration::from_millis(500), sqlx::query("SELECT 1").execute(&state.db)).await.is_ok_and(|r|r.is_ok());
    let brain = tokio::time::timeout(std::time::Duration::from_millis(1000), state.brain.status())
        .await.ok().and_then(Result::ok);
    let ready = brain.as_ref().is_some_and(|v| v["ready"] == true);
    Json(json!({
        "brain_connected": ready,
        "ai_configured": brain.is_some_and(|v| v["ai_configured"] == true),
        "status": if connected && ready {"healthy"} else {"degraded"},
        "database_connected": connected,
        "service": "grevidea-gateway",
        "version": "0.1.0",
        "timestamp": chrono::Utc::now().to_rfc3339(),
    }))
}

async fn root_info() -> Json<serde_json::Value> {
    Json(json!({
        "name": "Grevidea API Gateway",
        "description": "Tools for sustainable living, powered by GCI Brain",
        "docs": "/api/v1",
        "health": "/health",
        "android_sdk": "Use Authorization: Bearer <token> header for all /api/v1/* endpoints",
        "features": {
            "gci_brain":      "AI chat, fact-check, nudges, disaster risk, eco persona",
            "carbon":         "Calculate, log, budget, food, history, comparison",
            "civic":          "AQI, pollution reports, RTI, disaster SOS, green zones",
            "gamification":   "Points, achievements, streaks, squads, leaderboard",
            "marketplace":    "Carbon credits, borrow/lend, carpool, gig economy",
            "social":         "Feed, posts, follow, crowdfunding",
            "learning":       "Daily climate cards, micro-learning",
        }
    }))
}
