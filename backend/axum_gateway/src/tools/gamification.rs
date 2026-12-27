/// EPIC 5: Behavioral Gamification & Community (Tools T39–T48)
/// Pure deterministic rule engine — no LLM needed for points/badges/streaks.

use crate::{auth::AuthUser, error::{AppError, AppResult}, models::*, AppState};
use axum::{extract::{Query, State}, Json};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

fn points_to_tier(points: i64) -> &'static str {
    match points {
        0..=499     => "Seedling",
        500..=1999  => "Sapling",
        2000..=9999 => "Tree",
        10000..=49999 => "Forest",
        _           => "Ecosystem",
    }
}

// ── T39/T40 — Green Points Balance ───────────────────────────────────────────

pub async fn get_points_balance(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<ApiResponse<GreenPointsBalance>>> {
    let user_id = Uuid::parse_str(&auth.0.sub)
        .map_err(|_| AppError::Auth("Invalid user ID".into()))?;

    let total: i64 = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT COALESCE(SUM(delta), 0) FROM green_points_ledger WHERE user_id = $1"
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await?
    .unwrap_or(0);

    let lifetime: i64 = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT COALESCE(SUM(delta), 0) FROM green_points_ledger WHERE user_id = $1 AND delta > 0"
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await?
    .unwrap_or(0);

    let rank: i64 = sqlx::query_scalar::<_, Option<i64>>(
        r#"SELECT COUNT(*) + 1 FROM (
               SELECT user_id, SUM(delta) as total
               FROM green_points_ledger GROUP BY user_id
               HAVING SUM(delta) > $1
           ) subq"#
    )
    .bind(total)
    .fetch_one(&state.db)
    .await?
    .unwrap_or(1);

    Ok(Json(ApiResponse::ok(GreenPointsBalance {
        user_id,
        total_points: total.max(0),
        lifetime_points: lifetime,
        tier: points_to_tier(lifetime).to_string(),
        rank,
    })))
}

// ── T41 — Achievement Engine ──────────────────────────────────────────────────

const ACHIEVEMENTS: &[(&str, &str, &str, &str)] = &[
    ("first_trip",     "First Step",        "Log your first eco-friendly trip",        "travel"),
    ("green_100",      "Century",           "Earn 100 Green Points",                    "points"),
    ("streak_7",       "Week Warrior",      "Maintain a 7-day eco-streak",              "streak"),
    ("reporter",       "Civic Guardian",    "Submit your first pollution report",        "civic"),
    ("squad_founder",  "Squad Leader",      "Create your first Eco Squad",              "social"),
    ("carbon_zero",    "Carbon Neutral Day","Achieve zero transport carbon for a day",  "carbon"),
    ("tree_100",       "Forest Starter",    "Save 100kg CO₂ total",                    "carbon"),
    ("food_7days",     "Plant-Powered",     "Log sustainable meals for 7 days",         "food"),
    ("marketplace_1",  "Circular Pioneer",  "Make your first borrow/trade",             "market"),
    ("sos_helper",     "Community Hero",    "Respond to a disaster SOS",               "civic"),
];

pub async fn check_achievements(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<ApiResponse<Vec<Achievement>>>> {
    let user_id = Uuid::parse_str(&auth.0.sub)
        .map_err(|_| AppError::Auth("Invalid user ID".into()))?;

    let total_points: i64 = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT COALESCE(SUM(delta), 0) FROM green_points_ledger WHERE user_id = $1"
    ).bind(user_id).fetch_one(&state.db).await?.unwrap_or(0);

    let trip_count: i64 = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT COUNT(*) FROM carbon_logs WHERE user_id = $1"
    ).bind(user_id).fetch_one(&state.db).await?.unwrap_or(0);

    let report_count: i64 = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT COUNT(*) FROM pollution_reports WHERE user_id = $1"
    ).bind(user_id).fetch_one(&state.db).await?.unwrap_or(0);

    let total_saved: f64 = sqlx::query_scalar::<_, Option<f64>>(
        "SELECT COALESCE(SUM(co2_saved_kg), 0.0) FROM carbon_logs WHERE user_id = $1"
    ).bind(user_id).fetch_one(&state.db).await?.unwrap_or(0.0);

    let mut newly_unlocked = Vec::new();

    let should_unlock = |key: &str| -> bool {
        match key {
            "first_trip"   => trip_count >= 1,
            "green_100"    => total_points >= 100,
            "reporter"     => report_count >= 1,
            "tree_100"     => total_saved >= 100.0,
            _              => false,
        }
    };

    for (key, name, desc, _cat) in ACHIEVEMENTS {
        if should_unlock(key) {
            let result = sqlx::query_as::<_, Achievement>(
                r#"INSERT INTO achievements (user_id, badge_key, badge_name, description)
                   VALUES ($1, $2, $3, $4)
                   ON CONFLICT (user_id, badge_key) DO NOTHING
                   RETURNING id, user_id, badge_key, badge_name, description, unlocked_at"#
            )
            .bind(user_id)
            .bind(key)
            .bind(name)
            .bind(desc)
            .fetch_optional(&state.db).await?;

            if let Some(a) = result { newly_unlocked.push(a); }
        }
    }

    state.brain.log_event("achievements_checked", Some(&auth.0.sub), json!({
        "newly_unlocked": newly_unlocked.len(),
    })).await;

    Ok(Json(ApiResponse::ok(newly_unlocked)))
}

pub async fn list_achievements(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<ApiResponse<Vec<Achievement>>>> {
    let user_id = Uuid::parse_str(&auth.0.sub)
        .map_err(|_| AppError::Auth("Invalid user ID".into()))?;
    let achievements = sqlx::query_as::<_, Achievement>(
        "SELECT id, user_id, badge_key, badge_name, description, unlocked_at
         FROM achievements WHERE user_id = $1 ORDER BY unlocked_at DESC"
    )
    .bind(user_id)
    .fetch_all(&state.db).await?;
    Ok(Json(ApiResponse::ok(achievements)))
}

// ── T42 — Leaderboard ────────────────────────────────────────────────────────

#[derive(Serialize)]
pub struct LeaderboardEntry {
    pub rank: i64,
    pub user_id: String,
    pub display_name: String,
    pub total_points: i64,
    pub tier: String,
    pub co2_saved_kg: f64,
}

#[derive(sqlx::FromRow)]
struct LeaderboardRow {
    id: Uuid,
    display_name: String,
    total_points: Option<i64>,
    co2_saved: Option<f64>,
    rank: Option<i64>,
}

pub async fn get_leaderboard(
    State(state): State<AppState>,
    _auth: AuthUser,
    Query(p): Query<Pagination>,
) -> AppResult<Json<ApiResponse<Vec<LeaderboardEntry>>>> {
    let offset = p.offset()?;
    let rows = sqlx::query_as::<_, LeaderboardRow>(
        r#"SELECT u.id, u.display_name,
                  COALESCE(g.total_points,0)::bigint as total_points,
                  COALESCE(c.co2_saved,0.0)::float8 as co2_saved,
                  (ROW_NUMBER() OVER (ORDER BY COALESCE(g.total_points,0) DESC, u.id))::bigint as rank
           FROM users u
           LEFT JOIN (SELECT user_id,SUM(delta) as total_points FROM green_points_ledger GROUP BY user_id) g ON u.id=g.user_id
           LEFT JOIN (SELECT user_id,SUM(co2_saved_kg) as co2_saved FROM carbon_logs GROUP BY user_id) c ON u.id=c.user_id
           ORDER BY total_points DESC, u.id
           LIMIT $1 OFFSET $2"#
    )
    .bind(p.limit as i64)
    .bind(offset)
    .fetch_all(&state.db).await?;

    let entries = rows.into_iter().map(|r| LeaderboardEntry {
        rank: r.rank.unwrap_or(0),
        user_id: r.id.to_string(),
        display_name: r.display_name,
        total_points: r.total_points.unwrap_or(0),
        tier: points_to_tier(r.total_points.unwrap_or(0)).to_string(),
        co2_saved_kg: r.co2_saved.unwrap_or(0.0),
    }).collect();

    Ok(Json(ApiResponse::ok(entries)))
}

// ── T43 — Streak Tracker ─────────────────────────────────────────────────────

#[derive(Serialize)]
pub struct StreakStatus {
    pub current_days: i32,
    pub longest_days: i32,
    pub is_active_today: bool,
    pub next_milestone: i32,
    pub message: String,
}

#[derive(sqlx::FromRow)]
struct StreakRow {
    current_days: i32,
    longest_days: i32,
    last_action_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub async fn get_streak(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<ApiResponse<StreakStatus>>> {
    let user_id = Uuid::parse_str(&auth.0.sub)
        .map_err(|_| AppError::Auth("Invalid user ID".into()))?;

    let streak = sqlx::query_as::<_, StreakRow>(
        "SELECT current_days, longest_days, last_action_at FROM streaks WHERE user_id = $1"
    )
    .bind(user_id)
    .fetch_optional(&state.db).await?;

    let (current, longest, last_action) = streak
        .map(|s| (s.current_days, s.longest_days, s.last_action_at))
        .unwrap_or((0, 0, None));

    let is_active_today = last_action
        .map(|t| t.date_naive() == chrono::Utc::now().date_naive())
        .unwrap_or(false);

    let milestones = [3, 7, 14, 30, 60, 100];
    let next = milestones.iter().find(|&&m| m > current).copied().unwrap_or(365);

    let msg = if is_active_today {
        format!("🔥 {current}-day streak! Keep going, {more} days to the next milestone!", more = next - current)
    } else {
        "Log an eco-action today to maintain your streak!".to_string()
    };

    Ok(Json(ApiResponse::ok(StreakStatus {
        current_days: current,
        longest_days: longest,
        is_active_today,
        next_milestone: next,
        message: msg,
    })))
}

// ── T44 — Eco Squad Manager ──────────────────────────────────────────────────

pub async fn create_squad(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateSquadRequest>,
) -> AppResult<Json<ApiResponse<EcoSquad>>> {
    let user_id = Uuid::parse_str(&auth.0.sub)
        .map_err(|_| AppError::Auth("Invalid user ID".into()))?;

    let invite_code = format!("GRV-{:06}", rand::thread_rng().gen_range(100000..999999));

    // Step 1: Create the squad
    let squad_id: Uuid = sqlx::query_scalar(
        "INSERT INTO eco_squads (name, description, created_by, invite_code)
         VALUES ($1, $2, $3, $4) RETURNING id"
    )
    .bind(&req.name)
    .bind(&req.description)
    .bind(user_id)
    .bind(&invite_code)
    .fetch_one(&state.db).await?;

    // Step 2: Add creator as first member
    sqlx::query(
        "INSERT INTO squad_members (squad_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING"
    )
    .bind(squad_id)
    .bind(user_id)
    .execute(&state.db).await?;

    state.brain.log_event("squad_created", Some(&auth.0.sub), json!({
        "squad_id": squad_id,
        "name": req.name,
        "invite_code": invite_code,
    })).await;

    let created = sqlx::query_as::<_, EcoSquad>(
        "SELECT id, name, description, created_by, member_count, total_points, created_at
         FROM eco_squads WHERE id = $1"
    )
    .bind(squad_id)
    .fetch_one(&state.db).await?;

    Ok(Json(ApiResponse::with_message(created, &format!("Squad created! Invite code: {invite_code}"))))
}

// ── T46 — Impact Translator ───────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct ImpactRequest {
    pub co2_saved_kg: f64,
}

#[derive(Serialize)]
pub struct ImpactTranslation {
    pub co2_saved_kg: f64,
    pub tree_days: f64,
    pub car_km_equivalent: f64,
    pub phone_charges: f64,
    pub light_bulb_hours: f64,
    pub headline: String,
}

pub async fn translate_impact(
    State(_state): State<AppState>,
    _auth: AuthUser,
    Json(req): Json<ImpactRequest>,
) -> AppResult<Json<ApiResponse<ImpactTranslation>>> {
    let kg = req.co2_saved_kg;
    let tree_days = kg * 48.0;
    let car_km = kg / 0.192;
    let phone_charges = kg / 0.008;
    let bulb_hours = kg / 0.0003;

    let headline = if kg < 1.0 {
        format!("You saved {:.0}g CO₂ — equivalent to {:.0} phone charges!", kg * 1000.0, phone_charges)
    } else if kg < 10.0 {
        format!("You saved {:.1}kg CO₂ — like planting a tree for {:.0} days!", kg, tree_days)
    } else {
        format!("Amazing! {:.1}kg CO₂ saved — equivalent to not driving {:.0}km!", kg, car_km)
    };

    Ok(Json(ApiResponse::ok(ImpactTranslation {
        co2_saved_kg: kg,
        tree_days,
        car_km_equivalent: car_km,
        phone_charges,
        light_bulb_hours: bulb_hours,
        headline,
    })))
}

// ── T47 — Green Social Feed ───────────────────────────────────────────────────

pub async fn create_post(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreatePostRequest>,
) -> AppResult<Json<ApiResponse<SocialPost>>> {
    let user_id = Uuid::parse_str(&auth.0.sub)
        .map_err(|_| AppError::Auth("Invalid user ID".into()))?;

    let post = sqlx::query_as::<_, SocialPost>(
        r#"WITH p AS (
               INSERT INTO social_posts (user_id, action_type, description, co2_saved_kg, green_points)
               VALUES ($1, $2, $3, $4, $5) RETURNING *
           )
           SELECT p.id, p.user_id, u.display_name, p.action_type, p.description,
                  p.co2_saved_kg, p.green_points, p.likes, p.created_at
           FROM p JOIN users u ON p.user_id = u.id"#
    )
    .bind(user_id)
    .bind(&req.action_type)
    .bind(&req.description)
    .bind(req.co2_saved_kg)
    .bind(req.co2_saved_kg.map(|c| (c * 100.0) as i32))
    .fetch_one(&state.db).await?;

    Ok(Json(ApiResponse::ok(post)))
}

pub async fn get_feed(
    State(state): State<AppState>,
    _auth: AuthUser,
    Query(p): Query<Pagination>,
) -> AppResult<Json<ApiResponse<Vec<SocialPost>>>> {
    let offset = p.offset()?;
    let posts = sqlx::query_as::<_, SocialPost>(
        r#"SELECT sp.id, sp.user_id, u.display_name, sp.action_type, sp.description,
                  sp.co2_saved_kg, sp.green_points, sp.likes, sp.created_at
           FROM social_posts sp JOIN users u ON sp.user_id = u.id
           ORDER BY sp.created_at DESC LIMIT $1 OFFSET $2"#
    )
    .bind(p.limit as i64)
    .bind(offset)
    .fetch_all(&state.db).await?;
    Ok(Json(ApiResponse::ok(posts)))
}

// ── T48 — Crowdfunding Manager ────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct CampaignRequest {
    pub title: String,
    pub description: String,
    pub goal_points: i32,
    pub city: Option<String>,
    pub duration_days: i32,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Campaign {
    pub id: Uuid,
    pub creator_id: Uuid,
    pub title: String,
    pub description: String,
    pub goal_points: i32,
    pub raised_points: i32,
    pub city: Option<String>,
    pub status: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub ends_at: chrono::DateTime<chrono::Utc>,
}

pub async fn create_campaign(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CampaignRequest>,
) -> AppResult<Json<ApiResponse<Campaign>>> {
    let user_id = Uuid::parse_str(&auth.0.sub)
        .map_err(|_| AppError::Auth("Invalid user ID".into()))?;

    let ends_at = chrono::Utc::now() + chrono::Duration::days(req.duration_days as i64);
    let campaign = sqlx::query_as::<_, Campaign>(
        r#"INSERT INTO crowdfunding_campaigns (creator_id, title, description, goal_points, city, ends_at)
           VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id, creator_id, title, description, goal_points, raised_points, city, status, created_at, ends_at"#
    )
    .bind(user_id)
    .bind(&req.title)
    .bind(&req.description)
    .bind(req.goal_points)
    .bind(&req.city)
    .bind(ends_at)
    .fetch_one(&state.db).await?;

    Ok(Json(ApiResponse::ok(campaign)))
}

// ── T45 — Challenge Generator (Brain-Powered Quests) ──────────────────────────

#[derive(Deserialize)]
struct MissionPlan {
    day: chrono::NaiveDate,
    missions: Vec<Mission>,
}
#[derive(Deserialize)]
struct Mission {
    title: String,
    description: String,
    category: String,
    recent_entries: i32,
}

const LIST_MISSIONS: &str =
    "SELECT to_jsonb(c) || jsonb_build_object('points',reward_points,'days_left',
      GREATEST(0,ceil(extract(epoch FROM expires_at-now())/86400)::int),
      'difficulty',initcap(difficulty),'proof_type','synced_activity_log')
     FROM daily_challenges c WHERE user_id=$1 AND mission_day=$2 ORDER BY category";

pub async fn generate_daily_challenges(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<ApiResponse<Vec<serde_json::Value>>>> {
    let user = Uuid::parse_str(&auth.0.sub).map_err(|_|AppError::Auth("Invalid account".into()))?;
    let day:chrono::NaiveDate=sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Kolkata')::date")
        .fetch_one(&state.db).await?;
    let existing=sqlx::query_scalar(LIST_MISSIONS).bind(user).bind(day).fetch_all(&state.db).await?;
    if !existing.is_empty(){return Ok(Json(ApiResponse::ok(existing)))}
    // Never wait on HTTP while holding a row lock.
    let counts:serde_json::Value=sqlx::query_scalar(
        "SELECT COALESCE(jsonb_object_agg(category,n),'{}'::jsonb) FROM
        (SELECT category,count(*) n FROM activity_events WHERE user_id=$1 AND
         category IN ('Transport','Energy','Food','Waste') AND
         occurred_at BETWEEN now()-interval '30 days' AND now() GROUP BY category) x")
        .bind(user).fetch_one(&state.db).await?;
    let plan:MissionPlan=state.brain.call("missions",&json!({"user_id":user,"day":day,"counts":counts})).await?;
    let mut seen=std::collections::HashSet::new();
    if plan.day!=day || plan.missions.len()!=3 || plan.missions.iter().any(|m|
        !matches!(m.category.as_str(),"Energy"|"Food"|"Transport"|"Waste") ||
        !seen.insert(m.category.clone()) || m.title.is_empty() || m.title.len()>120 ||
        m.description.len()>500 || m.recent_entries<0) {
        return Err(AppError::BrainUnavailable("Invalid mission plan".into()))
    }
    let mut tx=state.db.begin().await?;
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE").bind(user).fetch_one(&mut *tx).await?;
    let prior:Vec<serde_json::Value>=sqlx::query_scalar(LIST_MISSIONS).bind(user).bind(day).fetch_all(&mut *tx).await?;
    if !prior.is_empty() {
        tx.commit().await?;
        return Ok(Json(ApiResponse::ok(prior)))
    }
    for m in plan.missions {
        let id:Uuid=sqlx::query_scalar(
            "INSERT INTO daily_challenges(user_id,mission_day,title,description,category,reward_points,difficulty,expires_at,recent_entries)
             VALUES($1,$2,$3,$4,$5,10,'easy',(($2::date+1)::timestamp AT TIME ZONE 'Asia/Kolkata'),$6) RETURNING id")
            .bind(user).bind(day).bind(m.title).bind(m.description).bind(m.category).bind(m.recent_entries)
            .fetch_one(&mut *tx).await?;
        sqlx::query("SELECT reconcile_mission($1,$2)").bind(user).bind(id).execute(&mut *tx).await?;
    }
    let rows=sqlx::query_scalar(LIST_MISSIONS).bind(user).bind(day).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(rows)))
}

pub async fn complete_challenge(
    State(state): State<AppState>, auth:AuthUser,
    axum::extract::Path(id):axum::extract::Path<Uuid>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    let user=Uuid::parse_str(&auth.0.sub).map_err(|_|AppError::Auth("Invalid account".into()))?;
    let mut tx=state.db.begin().await?;
    let earned:i32=sqlx::query_scalar("SELECT reconcile_mission($1,$2)")
        .bind(user).bind(id).fetch_one(&mut *tx).await?;
    let proof:Option<Uuid>=sqlx::query_scalar("SELECT proof_activity_id FROM daily_challenges WHERE id=$1 AND user_id=$2 AND mission_day IS NOT NULL")
        .bind(id).bind(user).fetch_optional(&mut *tx).await?
        .ok_or_else(||AppError::NotFound("Mission not found".into()))?;
    let proof=proof.ok_or_else(||AppError::BadRequest("No matching activity for an active mission".into()))?;
    tx.commit().await?;
    Ok(Json(ApiResponse::ok(json!({"completed":true,"mission_id":id,"proof_activity_id":proof,"points_earned":earned}))))
}

/// Actual ledger history rather than a sample point balance.
pub async fn get_points_ledger(State(state):State<AppState>, auth:AuthUser) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    let user=Uuid::parse_str(&auth.0.sub).map_err(|_|AppError::Auth("Invalid user".into()))?;
    let rows:Vec<serde_json::Value>=sqlx::query_scalar("SELECT to_jsonb(g) FROM green_points_ledger g WHERE user_id=$1 ORDER BY created_at DESC LIMIT 100").bind(user).fetch_all(&state.db).await?;
    Ok(Json(ApiResponse::ok(json!(rows))))
}
