use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("未登录或会话已过期")]
    Unauthorized,
    #[error("用户名或密码错误")]
    InvalidCredentials,
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{detail}")]
    BadRequest { code: &'static str, detail: String },
    #[error("{detail}")]
    Validation {
        code: &'static str,
        detail: String,
        errors: Option<Value>,
    },
    #[error("资源已被修改，请刷新后重试")]
    Conflict { current: Option<Value> },
    #[error("请求过于频繁，请稍后重试")]
    TooManyRequests { retry_after: u64 },
    #[error("服务器内部错误")]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    pub fn validation(code: &'static str, detail: impl Into<String>) -> Self {
        Self::Validation {
            code,
            detail: detail.into(),
            errors: None,
        }
    }

    pub fn validation_with_field(
        code: &'static str,
        detail: impl Into<String>,
        field: &str,
        message: impl Into<String>,
    ) -> Self {
        Self::Validation {
            code,
            detail: detail.into(),
            errors: Some(json!({ field: message.into() })),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, title, detail, errors, current, retry_after) = match self {
            AppError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "未登录或会话已过期",
                "unauthorized".to_string(),
                None,
                None,
                None,
            ),
            AppError::InvalidCredentials => (
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                "用户名或密码错误",
                "invalid_credentials".to_string(),
                None,
                None,
                None,
            ),
            AppError::Forbidden(detail) => (
                StatusCode::FORBIDDEN,
                "forbidden",
                "禁止访问",
                detail,
                None,
                None,
                None,
            ),
            AppError::NotFound(detail) => (
                StatusCode::NOT_FOUND,
                "not_found",
                "资源不存在",
                detail,
                None,
                None,
                None,
            ),
            AppError::BadRequest { code, detail } => (
                StatusCode::BAD_REQUEST,
                code,
                "请求不合法",
                detail,
                None,
                None,
                None,
            ),
            AppError::Validation {
                code,
                detail,
                errors,
            } => (
                StatusCode::UNPROCESSABLE_ENTITY,
                code,
                "参数校验失败",
                detail,
                errors,
                None,
                None,
            ),
            AppError::Conflict { current } => (
                StatusCode::CONFLICT,
                "version_conflict",
                "版本冲突",
                "记录已被其他操作修改，请使用最新数据重试".to_string(),
                None,
                current,
                None,
            ),
            AppError::TooManyRequests { retry_after } => (
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "请求过于频繁",
                "登录尝试过于频繁，请稍后再试".to_string(),
                None,
                None,
                Some(retry_after),
            ),
            AppError::Internal(err) => {
                tracing::error!(error = ?err, "internal server error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "服务器内部错误",
                    "internal_error".to_string(),
                    None,
                    None,
                    None,
                )
            }
        };

        let mut body = json!({
            "type": "about:blank",
            "title": title,
            "status": status.as_u16(),
            "code": code,
            "detail": detail,
        });
        if let Some(errors) = errors {
            body["errors"] = errors;
        }
        if let Some(current) = current {
            body["current"] = current;
        }

        let mut response = (status, Json(body)).into_response();
        if let Some(retry_after) = retry_after {
            response.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_str(&retry_after.to_string())
                    .unwrap_or_else(|_| axum::http::HeaderValue::from_static("60")),
            );
        }
        response
    }
}
