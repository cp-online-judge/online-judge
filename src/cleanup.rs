//! src/cleanup.rs — background task xoá user chưa verify sau TTL.

use std::time::Duration;

use crate::config::DbConfig;
use crate::db;

pub async fn run(ttl_minutes: i64) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = DbConfig::from_env()?;
    let pool = db::connect(&cfg).await?;

    tracing::info!(
        "🧹 Cleanup task: xoá user chưa verify sau {} phút (chạy mỗi 60s)",
        ttl_minutes
    );

    let mut tick = tokio::time::interval(Duration::from_secs(60));
    // Bỏ tick đầu tiên (chạy ngay khi khởi động)
    tick.tick().await;

    loop {
        tick.tick().await;

        match db::cleanup_unverified_users(&pool, ttl_minutes).await {
            Ok(users) => {
                for (id, username, email) in &users {
                    tracing::info!(
                        "🧹 xoá user chưa verify: {} ({}) email={}",
                        username,
                        id,
                        email
                    );
                }
                if !users.is_empty() {
                    tracing::info!("🧹 đã xoá {} user chưa verify", users.len());
                }
            }
            Err(e) => {
                tracing::error!("cleanup task: {e}");
            }
        }
    }
}