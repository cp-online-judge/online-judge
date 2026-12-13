//! src/api/mod.rs — router + shared state.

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

#[derive(Clone)]
pub struct AppState {
    pub pool: Arc<PgPool>,
    pub jwt_secret: Arc<String>,
    pub jwt_expiry_days: i64,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        // Auth
        .route("/api/auth/register", post(auth_handler::register))
        .route("/api/auth/login", post(auth_handler::login))
        .route("/api/me", get(auth_handler::me))
        // Problems
        .route("/api/problems", get(problems::list))
        .route("/api/problems/{slug}", get(problems::get_by_slug))
        // Submissions
        .route(
            "/api/submissions",
            get(submissions::list).post(submissions::create),
        )
        .route("/api/submissions/{id}", get(submissions::get))
        // Users
        .route("/api/users", get(users::list))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health() -> &'static str {
    "ok"
}