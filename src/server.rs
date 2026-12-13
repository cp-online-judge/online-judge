//! src/server.rs

use std::net::SocketAddr;
use std::sync::Arc;

use crate::api::{router, AppState};
use crate::config::DbConfig;
use crate::db;

pub async fn run(bind: &str) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = DbConfig::from_env()?;
    tracing::info!("DB : {}", cfg.sanitized_summary());

    // JWT secret
    let jwt_secret = std::env::var("JWT_SECRET")
        .map_err(|_| "thiếu env JWT_SECRET")?;
    if jwt_secret.len() < 32 {
        return Err("JWT_SECRET phải ≥32 ký tự".into());
    }
    let jwt_expiry_days: i64 = std::env::var("JWT_EXPIRY_DAYS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(7);

    let pool = db::connect(&cfg).await?;
    tracing::info!("✅ Đã kết nối Postgres");

    let state = AppState {
        pool: Arc::new(pool),
        jwt_secret: Arc::new(jwt_secret),
        jwt_expiry_days,
    };
    let app = router(state);

    let addr: SocketAddr = bind.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("🚀 HTTP server: http://{addr}");
    tracing::info!("   Thử: curl http://{addr}/api/health");
    tracing::info!("   Auth: POST /api/auth/register, /api/auth/login");

    axum::serve(listener, app).await?;
    Ok(())
}