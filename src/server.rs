//! src/server.rs — chạy axum HTTP server.

use std::net::SocketAddr;
use std::sync::Arc;

use crate::api::{router, AppState};
use crate::captcha::CaptchaVerifier;
use crate::config::{DbConfig, SecurityConfig};
use crate::db;
use crate::email::EmailRouter;

pub async fn run(bind: &str) -> Result<(), Box<dyn std::error::Error>> {
    // ---------- DB ----------
    let cfg = DbConfig::from_env()?;
    tracing::info!("DB : {}", cfg.sanitized_summary());

    // ---------- JWT ----------
    let jwt_secret = std::env::var("JWT_SECRET")
        .map_err(|_| "thiếu env JWT_SECRET")?;
    if jwt_secret.len() < 32 {
        return Err("JWT_SECRET phải ≥32 ký tự".into());
    }
    let jwt_expiry_days: i64 = std::env::var("JWT_EXPIRY_DAYS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(7);

    // ---------- Postgres pool ----------
    let pool = db::connect(&cfg).await?;
    tracing::info!("✅ Đã kết nối Postgres");

    // ---------- Security config ----------
    let mut security = SecurityConfig::from_env();

    // ---------- Email router ----------
    let email = EmailRouter::from_env();

    // Nếu mail tắt mà policy vẫn yêu cầu verify → tự tắt để tránh user bị khoá.
    // (Hàm này cũng log warning khi phát hiện conflict.)
    security.apply_email_status();

    // ---------- Log trạng thái ----------
    let register_policy = security.policy_for("register");
    let login_policy = security.policy_for("login");
    tracing::info!(
        "security: default_captcha={:?}, register_captcha={:?}, \
         register_verify={}, login_verify={}, mail={}",
        security.default_policy.captcha_chain,
        register_policy.captcha_chain,
        register_policy.require_email_verification,
        login_policy.require_email_verification,
        if email.is_enabled() { "ON" } else { "OFF" }
    );

    // ---------- Captcha verifier ----------
    let captcha = CaptchaVerifier::new(security.clone());

    // ---------- AppState ----------
    let state = AppState {
        pool: Arc::new(pool),
        jwt_secret: Arc::new(jwt_secret),
        jwt_expiry_days,
        security: Arc::new(security),
        captcha: Arc::new(captcha),
        email: Arc::new(email),
    };

    let app = router(state);

    // ---------- Bind & serve ----------
    let addr: SocketAddr = bind.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("🚀 HTTP server: http://{addr}");
    tracing::info!("   curl http://{addr}/api/health");
    tracing::info!("   Browser: http://{addr}/register");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;

    Ok(())
}