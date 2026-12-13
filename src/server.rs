//! src/server.rs — chạy axum HTTP server.

use std::net::SocketAddr;
use std::sync::Arc;

use crate::api::{router, AppState};
use crate::captcha::CaptchaVerifier;
use crate::config::{DbConfig, SecurityConfig};
use crate::db;
use crate::email::EmailService;

pub async fn run(bind: &str) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = DbConfig::from_env()?;
    tracing::info!("DB : {}", cfg.sanitized_summary());

    // JWT
    let jwt_secret = std::env::var("JWT_SECRET")
        .map_err(|_| "thiếu env JWT_SECRET")?;
    if jwt_secret.len() < 32 {
        return Err("JWT_SECRET phải ≥32 ký tự".into());
    }
    let jwt_expiry_days: i64 = std::env::var("JWT_EXPIRY_DAYS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(7);

    // DB
    let pool = db::connect(&cfg).await?;
    tracing::info!("✅ Đã kết nối Postgres");

    // Security / Captcha / Email
    let security = SecurityConfig::from_env();
    tracing::info!(
        "security: default_captcha={:?}, register_policy={:?}",
        security.default_policy.captcha_chain,
        security.policy_for("register").captcha_chain
    );

    let captcha = CaptchaVerifier::new(security.clone());
    let email = EmailService::from_env();

    let state = AppState {
        pool: Arc::new(pool),
        jwt_secret: Arc::new(jwt_secret),
        jwt_expiry_days,
        security: Arc::new(security),
        captcha: Arc::new(captcha),
        email: Arc::new(email),
    };
    let app = router(state);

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