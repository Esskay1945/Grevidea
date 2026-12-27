//! Only send normalized inputs to GCI. Never forward a user's JWT or let a
//! planning response choose a different operation or change write parameters.
use crate::{auth::AuthUser, error::{AppError, AppResult}, AppState};
use serde::Deserialize;
use serde_json::{json,Value};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag="action", rename_all="lowercase")]
enum Decision {
    Delegate { tool: String },
    Result { tool: String, data: Value },
}
fn invalid() -> AppError { AppError::BadRequest("Invalid feature parameters".into()) }

fn coordinates(text: &str, size:usize) -> AppResult<Vec<f64>> {
    let v = text.split(',').map(|s|s.trim().parse::<f64>().map_err(|_|invalid()))
        .collect::<AppResult<Vec<_>>>()?;
    if v.len()!=size {return Err(invalid())}
    for pair in v.chunks_exact(2) {
        super::live::validate_coordinates(pair[0],pair[1])?;
    }
    Ok(v)
}

pub fn normalize(name:&str, payload:&mut Value)->AppResult<()> {
    let fields=payload.as_object_mut().ok_or_else(invalid)?;
    if fields.len()>24 || fields.keys().any(|k| matches!(k.as_str(),"user_id"|"role"|"password"|"access_token"|"token")){
        return Err(invalid())
    }
    if name=="route_aqi_scorer" {
        if let Some(s)=fields.get("waypoints").and_then(Value::as_str) {
            let points=s.split(';').map(|v|coordinates(v,2)).collect::<AppResult<Vec<_>>>()?;
            if !(2..=10).contains(&points.len()){return Err(invalid())}
            fields.insert("waypoints".into(),json!(points));
        }
    }
    if name=="aqi_heatmap_generator" {
        if let Some(s)=fields.get("bbox").and_then(Value::as_str) {
            let bounds=coordinates(s,4)?;
            fields.insert("bbox".into(),json!(bounds));
        }
    }
    Ok(())
}

pub async fn decide(state:&AppState,auth:&AuthUser, name:&str, inputs:&Value) -> AppResult<Option<Value>> {
    let user=Uuid::parse_str(&auth.0.sub).map_err(|_|invalid())?;
    let mut history:Vec<Value>=vec![];
    let analytics=matches!(name,"spillover_analyzer"|"monthly_summary"|"eco_garden");
    if analytics {
        let days=match inputs.get("days"){Some(d)=>d.as_i64().filter(|d|(1..=366).contains(d)).ok_or_else(invalid)?,None=>30};
        history=sqlx::query_scalar(
            "SELECT jsonb_build_object('day',local_day,'category',category,'entries',count(*),'delta',sum(co2_delta_kg))
             FROM (SELECT (occurred_at AT TIME ZONE 'Asia/Kolkata')::date local_day,category,co2_delta_kg
                   FROM activity_events WHERE user_id=$1 AND occurred_at<=now()) a
             WHERE local_day>=CASE WHEN $2 THEN date_trunc('month',now() AT TIME ZONE 'Asia/Kolkata')::date
                 ELSE (now() AT TIME ZONE 'Asia/Kolkata')::date - ($3::int-1) END
             GROUP BY local_day,category ORDER BY local_day,category")
            .bind(user).bind(name=="monthly_summary").bind(days as i32).fetch_all(&state.db).await?;
    }
    let result:Decision=state.brain.call("plan",&json!({"user_id":user,"tool":name,"inputs":inputs,"history":history})).await?;
    let local=analytics||matches!(name,"travel_planner"|"household_savings"|"compost_coach"|"urban_farming"|"waste_guide"|"home_review");
    match result {
        Decision::Result{tool,data} if tool==name && local && data.is_object()=>Ok(Some(data)),
        Decision::Delegate{tool} if tool==name && !local=>Ok(None),
        _=>Err(AppError::BrainUnavailable("Unexpected decision".into()))
    }
}

pub async fn records(state:&AppState,auth:&AuthUser,name:&str,inputs:&Value)->AppResult<Value>{
    let uid=Uuid::parse_str(&auth.0.sub).map_err(|_|invalid())?;
    match name {
        "my_reports"=> {
            let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('report_id',id,'type',report_type,'status',status,'reported',created_at,'resolved',resolved_at) FROM pollution_reports WHERE user_id=$1 ORDER BY created_at DESC LIMIT 100")
                .bind(uid).fetch_all(&state.db).await?;
            Ok(json!({"reports":rows}))
        }
        "project_directory"=> {
            let city=inputs["city"].as_str().filter(|s|!s.trim().is_empty()&&s.len()<=100).ok_or_else(invalid)?;
            let rows:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(p) FROM municipal_projects p WHERE lower(city)=lower($1) AND status='open' ORDER BY created_at DESC LIMIT 100")
                .bind(city).fetch_all(&state.db).await?;
            Ok(json!({"projects":rows}))
        }
        "mission_receipts"=> {
            let missions:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'mission',title,'day',mission_day,'completed',completed,'completed_at',completed_at,'activity_id',proof_activity_id,'points_awarded',CASE WHEN completed THEN reward_points ELSE 0 END) FROM daily_challenges WHERE user_id=$1 AND mission_day IS NOT NULL ORDER BY mission_day DESC LIMIT 90")
                .bind(uid).fetch_all(&state.db).await?;
            let habits:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('day',day,'task',habit_id,'recorded_at',created_at,'receipt',receipt_id) FROM habit_claims WHERE user_id=$1 ORDER BY created_at DESC LIMIT 90")
                .bind(uid).fetch_all(&state.db).await?;
            Ok(json!({"missions":missions,"self_reported_tasks":habits,"basis":"Activity receipts verify a log, not real-world behavior"}))
        }
        _=>Err(invalid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_forms() {
        let mut data=json!({"waypoints":"19,72; 20,73"});
        normalize("route_aqi_scorer",&mut data).unwrap();
        assert_eq!(data["waypoints"],json!([[19.0,72.0],[20.0,73.0]]));
        assert!(normalize("route_aqi_scorer",&mut json!({"waypoints":"200,72;20,73"})).is_err());
        assert!(normalize("green_points",&mut json!({"user_id":"other"})).is_err());
    }
}
