//! src/auth/extractor.rs — Axum extractor để yêu cầu auth.
//!
//! Dùng: thêm `auth: AuthUser` vào handler signature → route tự yêu cầu JWT.
//! Nếu thiếu/sai token, axum trả 401 tự động.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::StatusCode;

use crate::api::AppState;
use crate::auth::jwt::decode_token;

pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub role: String,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = (StatusCode, String);

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // 1. Thử Authorization header
        let token_from_header = parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "));

        // 2. Fallback: cookie "token=..."
        let token_from_cookie = parts
            .headers
            .get("cookie")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.split(';')
                    .map(str::trim)
                    .find_map(|kv| kv.strip_prefix("token="))
            });

        let token = token_from_header
            .or(token_from_cookie)
            .ok_or((
                StatusCode::UNAUTHORIZED,
                "thiếu Authorization header hoặc cookie token".to_string(),
            ))?;

        let claims = decode_token(&state.jwt_secret, token).map_err(|e| {
            (StatusCode::UNAUTHORIZED, format!("token không hợp lệ: {e}"))
        })?;
        if !matches!(claims.role.as_str(), "user" | "author" | "admin") {
            return Err((
                StatusCode::UNAUTHORIZED,
                "token scope không hợp lệ".into(),
            ));
        }
        Ok(AuthUser {
            id: claims.sub,
            username: claims.username,
            role: claims.role,
        })
    }
}