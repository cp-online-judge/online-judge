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
        let header = parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .ok_or((
                StatusCode::UNAUTHORIZED,
                "thiếu Authorization header".to_string(),
            ))?;

        let token = header.strip_prefix("Bearer ").ok_or((
            StatusCode::UNAUTHORIZED,
            "Authorization phải có format 'Bearer <token>'".to_string(),
        ))?;

        let claims = decode_token(&state.jwt_secret, token).map_err(|e| {
            (
                StatusCode::UNAUTHORIZED,
                format!("token không hợp lệ: {e}"),
            )
        })?;

        Ok(AuthUser {
            id: claims.sub,
            username: claims.username,
            role: claims.role,
        })
    }
}