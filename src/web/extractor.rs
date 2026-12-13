//! Auth extractors for HTML pages.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};

use crate::api::AppState;
use crate::auth::decode_token;

/// Authenticated user resolved from the `token` cookie.
#[derive(Debug, Clone)]
pub struct WebAuth {
    pub id: i64,
    pub username: String,
    pub role: String,
}

/// Minimal user data used by page navigation templates.
#[derive(Debug, Clone)]
pub struct UserLite {
    pub id: i64,
    pub username: String,
    pub role: String,
}

fn read_cookie(parts: &Parts, name: &str) -> Option<String> {
    let cookies = parts.headers.get("cookie")?.to_str().ok()?;
    let prefix = format!("{name}=");
    for kv in cookies.split(';') {
        let kv = kv.trim();
        if let Some(value) = kv.strip_prefix(&prefix) {
            return Some(value.to_string());
        }
    }
    None
}

fn resolve_user(parts: &Parts, state: &AppState) -> Option<(i64, String, String)> {
    let token = read_cookie(parts, "token")?;
    let claims = decode_token(&state.jwt_secret, &token).ok()?;
    if !matches!(claims.role.as_str(), "user" | "author" | "admin") {
        return None;
    }
    Some((claims.sub, claims.username, claims.role))
}

impl FromRequestParts<AppState> for WebAuth {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        match resolve_user(parts, state) {
            Some((id, username, role)) => Ok(WebAuth { id, username, role }),
            None => Err(Redirect::to("/login").into_response()),
        }
    }
}

/// Optional authentication for public pages.
#[derive(Debug, Clone)]
pub struct WebAuthOptional(pub Option<WebAuth>);

impl WebAuthOptional {
    pub fn as_user_lite(&self) -> Option<UserLite> {
        self.0.as_ref().map(|user| UserLite {
            id: user.id,
            username: user.username.clone(),
            role: user.role.clone(),
        })
    }
}

impl FromRequestParts<AppState> for WebAuthOptional {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(WebAuthOptional(resolve_user(parts, state).map(
            |(id, username, role)| WebAuth { id, username, role },
        )))
    }
}
