pub mod auth_handler;
pub mod dto;
pub mod error;
pub mod problems;
pub mod submissions;
pub mod users;

use std::sync::Arc;

use axum::routing::{get, post};
use axum::Router;
use sqlx::PgPool;
use tower_http::trace::TraceLayer;

use crate::captcha::CaptchaVerifier;
use crate::config::SecurityConfig;
use crate::email::EmailService;

#[derive(Clone)]
pub struct AppState {
    pub pool: Arc<PgPool>,
    pub jwt_secret: Arc<String>,
    pub jwt_expiry_days: i64,
    pub security: Arc<SecurityConfig>,
    pub captcha: Arc<CaptchaVerifier>,
    pub email: Arc<EmailService>,
}

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/register", post(auth_handler::register))
        .route("/api/auth/login", post(auth_handler::login))
        .route("/api/me", get(auth_handler::me))
        .route("/api/problems", get(problems::list))
        .route("/api/problems/{slug}", get(problems::get_by_slug))
        .route(
            "/api/submissions",
            get(submissions::list).post(submissions::create),
        )
        .route("/api/submissions/{id}", get(submissions::get))
        .route("/api/users", get(users::list));

    api.merge(crate::web::router())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health() -> &'static str {
    "ok"
}