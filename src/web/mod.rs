//! src/web/mod.rs

pub mod auth;
pub mod extractor;
pub mod problem_submissions;
pub mod problems;
pub mod submissions;

use axum::Router;
use axum::routing::{get, post};

use crate::api::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(problems::index))
        .route("/problems", get(problems::index))
        .route("/problems/{slug}", get(problems::detail))
        .route(
            "/problems/{slug}/submissions",
            get(problem_submissions::list),
        )
        .route("/problem/{slug}", get(problems::detail))
        .route("/problem/{slug}/submit", post(problems::submit))
        .route(
            "/problem/{slug}/submissions",
            get(problem_submissions::list),
        )
        .route("/register", get(auth::register_page).post(auth::register))
        .route("/login", get(auth::login_page).post(auth::login))
        .route("/logout", get(auth::logout))
        .route("/verify-email", get(auth::verify_email))
        .route(
            "/resend-verification",
            get(auth::resend_page).post(auth::resend_verification),
        )
        .route("/submissions", get(submissions::list))
        .route("/submissions/{id}", get(submissions::detail))
        .route("/submissions/{id}/status", get(submissions::status))
        .route("/submission/{id}", get(submissions::detail))
        .route("/submission/{id}/status", get(submissions::status))
}
