//! src/web/mod.rs

pub mod auth;
pub mod extractor;
pub mod submissions;

use axum::routing::get;
use axum::Router;

use crate::api::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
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
}