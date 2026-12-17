use crate::api::ApiJson;
use crate::apps::pushup::service::{records, snapshot};
use crate::error::{AppError, AppResult};
use crate::middleware::CurrentUser;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::routing::{get, patch, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PutRecordReq {
    reps: u32,
    #[serde(default)]
    expected_version: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeleteRecordQuery {
    #[serde(default)]
    expected_version: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateSettingsReq {
    daily_goal: u32,
}

#[derive(Debug, Deserialize)]
struct StatsQuery {
    month: Option<String>,
}

async fn get_snapshot(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> AppResult<Json<snapshot::Snapshot>> {
    let snap = snapshot::get_snapshot(&state.db, &user).await?;
    Ok(Json(snap))
}

async fn put_record(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(day): Path<String>,
    ApiJson(req): ApiJson<PutRecordReq>,
) -> AppResult<Json<snapshot::Snapshot>> {
    let snap = records::put_record(&state.db, &user, &day, req.reps, req.expected_version).await?;
    Ok(Json(snap))
}

async fn delete_record(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(day): Path<String>,
    Query(query): Query<DeleteRecordQuery>,
) -> AppResult<Json<snapshot::Snapshot>> {
    let snap = records::delete_record(&state.db, &user, &day, query.expected_version).await?;
    Ok(Json(snap))
}

async fn update_settings(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ApiJson(req): ApiJson<UpdateSettingsReq>,
) -> AppResult<Json<snapshot::Snapshot>> {
    let snap = records::update_goal(&state.db, &user, req.daily_goal).await?;
    Ok(Json(snap))
}

async fn month_stats(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Query(query): Query<StatsQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let month = query
        .month
        .ok_or_else(|| AppError::validation("missing_month", "缺少 month 参数（YYYY-MM）"))?;
    let Some((year_raw, month_raw)) = month.split_once('-') else {
        return Err(AppError::validation(
            "invalid_month",
            "month 参数应为 YYYY-MM",
        ));
    };
    if year_raw.len() != 4 || month_raw.len() != 2 {
        return Err(AppError::validation(
            "invalid_month",
            "month 参数应为 YYYY-MM",
        ));
    }
    let year: i32 = year_raw
        .parse()
        .map_err(|_| AppError::validation("invalid_month", "month 参数应为 YYYY-MM"))?;
    let month_num: u32 = month_raw
        .parse()
        .map_err(|_| AppError::validation("invalid_month", "month 参数应为 YYYY-MM"))?;
    let stats = records::month_stats(&state.db, &user, year, month_num).await?;
    Ok(Json(json!(stats)))
}

async fn export(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> AppResult<Json<snapshot::Snapshot>> {
    let snap = snapshot::get_snapshot(&state.db, &user).await?;
    Ok(Json(snap))
}

/// 撑住（pushup）应用接口，统一挂载在 `/api/pushup/v1` 下。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/pushup/v1/snapshot", get(get_snapshot))
        .route(
            "/api/pushup/v1/records/{day}",
            put(put_record).delete(delete_record),
        )
        .route("/api/pushup/v1/settings", patch(update_settings))
        .route("/api/pushup/v1/stats", get(month_stats))
        .route("/api/pushup/v1/export", get(export))
}
