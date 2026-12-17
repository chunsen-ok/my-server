use crate::api::ApiJson;
use crate::auth::service;
use crate::error::{AppError, AppResult};
use crate::middleware::{ClientIp, CurrentUser, extract_session_token};
use crate::state::{AppState, login_limit_keys};
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header::{self, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Deserialize)]
struct LoginReq {
    username: String,
    password: String,
}

#[derive(Debug, Deserialize)]
struct UpdateMeReq {
    timezone: Option<String>,
}

fn session_cookie(token: &str, max_age: i64, secure: bool) -> String {
    let mut cookie =
        format!("my-server_session={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}");
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

fn clear_session_cookie(secure: bool) -> String {
    let mut cookie = "my-server_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0".to_string();
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(req): ApiJson<LoginReq>,
) -> AppResult<Response> {
    let username = req.username.trim();
    if username.is_empty() || req.password.is_empty() {
        return Err(AppError::InvalidCredentials);
    }
    if username.len() > 128 || req.password.len() > 256 {
        return Err(AppError::InvalidCredentials);
    }

    let keys = login_limit_keys(username, ip);
    if let Some(retry_after) = state.limiter.check(&keys) {
        return Err(AppError::TooManyRequests { retry_after });
    }

    let user = match service::authenticate(&state.db, username, &req.password).await {
        Ok(user) => user,
        Err(err) => {
            if matches!(err, AppError::InvalidCredentials) {
                state.limiter.record_failure(&keys);
            }
            return Err(err);
        }
    };
    state.limiter.clear(&keys);

    let (token, max_age) =
        service::create_session(&state.db, user.id, state.config.security.session_ttl_days).await?;

    let cookie = session_cookie(&token, max_age, state.config.security.cookie_secure);
    let mut response = Json(json!({
        "user": {
            "id": user.id,
            "username": user.username,
            "timezone": user.timezone,
        }
    }))
    .into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie)
            .map_err(|_| AppError::Internal(anyhow::anyhow!("cookie 编码失败")))?,
    );
    Ok(response)
}

async fn logout(State(state): State<AppState>, headers: axum::http::HeaderMap) -> Response {
    if let Some(token) = extract_session_token(&headers)
        && let Err(err) = service::logout(&state.db, &token).await
    {
        tracing::warn!(error = ?err, "logout 删除会话失败");
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    let cookie = clear_session_cookie(state.config.security.cookie_secure);
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

async fn me(CurrentUser(user): CurrentUser) -> Json<serde_json::Value> {
    Json(json!({
        "id": user.id,
        "username": user.username,
        "timezone": user.timezone,
    }))
}

async fn patch_me(
    State(state): State<AppState>,
    CurrentUser(mut user): CurrentUser,
    ApiJson(req): ApiJson<UpdateMeReq>,
) -> AppResult<Json<serde_json::Value>> {
    if let Some(timezone) = req.timezone {
        service::update_timezone(&state.db, user.id, &timezone).await?;
        user.timezone = timezone;
    }
    Ok(Json(json!({
        "id": user.id,
        "username": user.username,
        "timezone": user.timezone,
    })))
}

/// 平台级认证接口：所有应用共用同一账号与会话。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/auth/me", get(me).patch(patch_me))
}
