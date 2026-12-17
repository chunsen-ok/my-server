use crate::apps;
use crate::auth;
use crate::error::AppError;
use crate::middleware::{origin_check, security_headers};
use crate::state::AppState;
use axum::extract::{DefaultBodyLimit, FromRequest, Request};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::time::Duration;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

/// 把 axum 的 JSON 提取错误转换为统一 problem+json 错误。
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(value)) => Ok(ApiJson(value)),
            Err(rejection) => {
                let status = rejection.status();
                let body = rejection.body_text();
                if status == StatusCode::PAYLOAD_TOO_LARGE {
                    Err(AppError::BadRequest {
                        code: "payload_too_large",
                        detail: "请求体过大".into(),
                    })
                } else {
                    Err(AppError::BadRequest {
                        code: "invalid_json",
                        detail: format!("请求体解析失败: {body}"),
                    })
                }
            }
        }
    }
}

async fn healthz() -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

pub fn build_router(state: AppState) -> Router {
    let static_dir = state.config.server.static_dir.clone();
    let index_file = static_dir.join("index.html");
    let static_service = ServeDir::new(&static_dir).fallback(ServeFile::new(index_file));

    let api = Router::new()
        .route("/healthz", get(healthz))
        .merge(auth::api::router())
        .merge(apps::pushup::api::router())
        .layer(DefaultBodyLimit::max(state.config.server.body_limit_bytes))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(state.config.server.request_timeout_secs),
        ));

    Router::new()
        .merge(api)
        .fallback_service(static_service)
        .layer(axum::middleware::from_fn(origin_check))
        .layer(axum::middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::pushup::domain::rules;
    use crate::auth::service as auth_service;
    use crate::config::{AppConfig, DatabaseConfig, SecurityConfig, ServerConfig};
    use axum::body::Body;
    use axum::http::header::HeaderValue;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;
    use zeroize::Zeroizing;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = format!(
            "my-server-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    async fn test_state(name: &str) -> AppState {
        let dir = temp_dir(name);
        let cfg = AppConfig {
            server: ServerConfig {
                static_dir: PathBuf::from("web"),
                ..Default::default()
            },
            database: DatabaseConfig {
                path: dir.join("data/my-server.db"),
                key_file: Some(dir.join("data/db.key")),
                backup_dir: dir.join("data/backups"),
                ..Default::default()
            },
            security: SecurityConfig {
                cookie_secure: false,
                ..Default::default()
            },
            app: Default::default(),
        };
        let db = crate::db::Db::open(
            &cfg.database,
            Zeroizing::new("unit-test-db-key-0123456789".into()),
        )
        .await
        .expect("open db");
        auth_service::create_user(&db, "alice", "test-password-123", "Asia/Shanghai")
            .await
            .expect("create user");
        AppState::new(db, cfg)
    }

    async fn body_json(resp: axum::response::Response) -> serde_json::Value {
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    }

    fn post_json(uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", "localhost")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    fn req(
        method: &str,
        uri: &str,
        cookie: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "localhost");
        if let Some(cookie) = cookie {
            builder = builder.header("cookie", cookie);
        }
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        builder
            .body(
                body.map(|v| Body::from(v.to_string()))
                    .unwrap_or_else(Body::empty),
            )
            .unwrap()
    }

    async fn login(app: &Router) -> String {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/v1/auth/login",
                json!({"username": "alice", "password": "test-password-123"}),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let set_cookie = resp
            .headers()
            .get(axum::http::header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        set_cookie.split(';').next().unwrap().trim().to_string()
    }

    #[tokio::test]
    async fn api_full_flow() {
        let state = test_state("flow").await;
        let app = build_router(state);
        let today = rules::day_key(rules::today_in_tz("Asia/Shanghai"));

        // 未登录
        let resp = app
            .clone()
            .oneshot(req("GET", "/api/pushup/v1/snapshot", None, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // 错误密码
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/v1/auth/login",
                json!({"username": "alice", "password": "wrong-password"}),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        let cookie = login(&app).await;

        // 快照
        let resp = app
            .clone()
            .oneshot(req("GET", "/api/pushup/v1/snapshot", Some(&cookie), None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let snapshot = body_json(resp).await;
        assert_eq!(snapshot["settings"]["dailyGoal"], 30);
        assert_eq!(snapshot["today"], today);

        // 打卡
        let uri = format!("/api/pushup/v1/records/{today}");
        let resp = app
            .clone()
            .oneshot(req(
                "PUT",
                &uri,
                Some(&cookie),
                Some(json!({"reps": 30, "expectedVersion": null})),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let snapshot = body_json(resp).await;
        assert_eq!(snapshot["records"][&today]["reps"], 30);
        assert_eq!(snapshot["derived"]["currentStreak"], 1);

        // 版本冲突
        let resp = app
            .clone()
            .oneshot(req(
                "PUT",
                &uri,
                Some(&cookie),
                Some(json!({"reps": 40, "expectedVersion": null})),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let conflict = body_json(resp).await;
        assert_eq!(conflict["code"], "version_conflict");
        assert_eq!(conflict["current"]["version"], 1);

        // 正确版本更新
        let resp = app
            .clone()
            .oneshot(req(
                "PUT",
                &uri,
                Some(&cookie),
                Some(json!({"reps": 40, "expectedVersion": 1})),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // 非法 reps
        let resp = app
            .clone()
            .oneshot(req(
                "PUT",
                &uri,
                Some(&cookie),
                Some(json!({"reps": 3, "expectedVersion": 2})),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // 未来日期
        let future = rules::day_key(rules::today_in_tz("Asia/Shanghai") + chrono::Days::new(1));
        let resp = app
            .clone()
            .oneshot(req(
                "PUT",
                &format!("/api/pushup/v1/records/{future}"),
                Some(&cookie),
                Some(json!({"reps": 30})),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // 修改目标
        let resp = app
            .clone()
            .oneshot(req(
                "PATCH",
                "/api/pushup/v1/settings",
                Some(&cookie),
                Some(json!({"dailyGoal": 50})),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let snapshot = body_json(resp).await;
        assert_eq!(snapshot["settings"]["dailyGoal"], 50);

        // 删除（正确版本）
        let resp = app
            .clone()
            .oneshot(req(
                "DELETE",
                &format!("{uri}?expectedVersion=2"),
                Some(&cookie),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let snapshot = body_json(resp).await;
        assert!(snapshot["records"].as_object().unwrap().is_empty());

        // 跨站请求
        let mut cross = req("PUT", &uri, Some(&cookie), Some(json!({"reps": 30})));
        cross
            .headers_mut()
            .insert("origin", HeaderValue::from_static("http://evil.example"));
        let resp = app.clone().oneshot(cross).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        // 退出登录
        let resp = app
            .clone()
            .oneshot(req("POST", "/api/v1/auth/logout", Some(&cookie), None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        let resp = app
            .clone()
            .oneshot(req("GET", "/api/pushup/v1/snapshot", Some(&cookie), None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn api_user_isolation_and_stats() {
        let state = test_state("isolation").await;
        auth_service::create_user(&state.db, "bob", "other-password-123", "Asia/Shanghai")
            .await
            .unwrap();
        let app = build_router(state);

        let alice_cookie = login(&app).await;
        let today = rules::day_key(rules::today_in_tz("Asia/Shanghai"));

        // Alice 打卡
        let resp = app
            .clone()
            .oneshot(req(
                "PUT",
                &format!("/api/pushup/v1/records/{today}"),
                Some(&alice_cookie),
                Some(json!({"reps": 30, "expectedVersion": null})),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Bob 登录
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/v1/auth/login",
                json!({"username": "bob", "password": "other-password-123"}),
            ))
            .await
            .unwrap();
        let bob_cookie = resp
            .headers()
            .get(axum::http::header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Bob 看不到 Alice 的记录
        let resp = app
            .clone()
            .oneshot(req(
                "GET",
                "/api/pushup/v1/snapshot",
                Some(&bob_cookie),
                None,
            ))
            .await
            .unwrap();
        let snapshot = body_json(resp).await;
        assert!(snapshot["records"].as_object().unwrap().is_empty());
        assert_eq!(snapshot["derived"]["currentStreak"], 0);

        // 月份统计
        let month = &today[..7];
        let resp = app
            .clone()
            .oneshot(req(
                "GET",
                &format!("/api/pushup/v1/stats?month={month}"),
                Some(&alice_cookie),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let stats = body_json(resp).await;
        assert_eq!(stats["doneDays"], 1);
        assert_eq!(stats["reps"], 30);
    }
}
