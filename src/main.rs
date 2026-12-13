mod api;
mod auth;
mod captcha;   
mod cleanup;
mod config;
mod db;
mod email;     
mod hardware_detection;
mod judge;
mod models;
mod sandbox;
mod server;
mod web;       
mod worker;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn,tower_http=info".into()),
        )
        .init();

    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| "all".to_string());

    match cmd.as_str() {
        "hw" => hardware_detection::run(),
        "status" => hardware_detection::run_status(),
        "judge" => judge::smoke_test()?,
        "db" => db_smoke_test().await?,
        "serve" => {
            let bind = std::env::var("BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());

            let ttl: i64 = std::env::var("UNVERIFIED_TTL_MINUTES")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(30);

            tokio::spawn(async move {
                if let Err(e) = cleanup::run(ttl).await {
                    tracing::error!("cleanup task exit: {e}");
                }
            });

            server::run(&bind).await?;
        }
        "worker" => {
            // 👇 đọc N từ CLI arg, không phải env
            let n: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);
            if n == 0 || n > 64 {
                eprintln!("❌ Số worker phải trong khoảng 1..=64 (nhận: {n})");
                std::process::exit(1);
            }
            worker::run(n).await?;
        }
        "all" => {
            hardware_detection::run();
            judge::smoke_test()?;
            db_smoke_test().await?;
        }
        other => {
            eprintln!("❌ Command không nhận diện: '{other}'");
            eprintln!();
            eprintln!("Usage: cpoj <command> [args]");
            eprintln!();
            eprintln!("Commands:");
            eprintln!("  hw                  Hardware detection");
            eprintln!("  status              Live hardware status (refresh every 0.5s)");
            eprintln!("  judge               Judge smoke test (cần sudo)");
            eprintln!("  db                  DB smoke test");
            eprintln!("  serve               HTTP server :8080 (env BIND)");
            eprintln!("  worker [N]          Chạy N worker (cần sudo, default N=1)");
            eprintln!("  all                 hardware + judge + db");
            eprintln!();
            eprintln!("Ví dụ:");
            eprintln!("  sudo ./target/release/cpoj worker 4");
            eprintln!("  ./target/release/cpoj serve");
            std::process::exit(1);
        }
    }
    Ok(())
}

// giữ nguyên db_smoke_test() phía dưới (đã fix SELECT 1::bigint)
async fn db_smoke_test() -> Result<(), Box<dyn std::error::Error>> {
    println!("\n========== DB SMOKE TEST ==========");

    let cfg = match crate::config::DbConfig::from_env() {
        Ok(c) => c,
        Err(e) => {
            println!("⚠ Bỏ qua DB test: {e}");
            return Ok(());
        }
    };
    println!("   DB  : {}", cfg.sanitized_summary());

    let pool = db::connect(&cfg).await?;
    println!("✅ Kết nối Postgres OK");

    let n: i64 = sqlx::query_scalar("SELECT 1::bigint").fetch_one(&pool).await?;
    println!("   SELECT 1 = {n}");

    let users = db::list_users(&pool).await?;
    println!("   Users: {}", users.len());
    for u in &users {
        println!("     [{}] {} ({}) role={}", u.id, u.username, u.email, u.role);
    }

    let problems = db::list_problems(&pool).await?;
    println!("   Problems: {}", problems.len());
    for p in &problems {
        println!(
            "     [{}] {} — time={}ms mem={}KB cmp={}",
            p.id, p.slug, p.time_limit_ms, p.memory_limit_kb, p.comparator
        );
    }

    if let Some(p) = problems.first() {
        let tests = db::list_test_cases(&pool, p.id).await?;
        println!("   Test cases của '{}': {}", p.slug, tests.len());
        for t in &tests {
            println!(
                "     #{} input={:?} expected={:?}",
                t.ordinal,
                t.input.lines().next().unwrap_or(""),
                t.expected_output.lines().next().unwrap_or("")
            );
        }
    }

    if let (Some(user), Some(problem)) = (users.first(), problems.first()) {
        let sub_id =
            db::create_submission(&pool, user.id, problem.id, "cpp", "// smoke test").await?;
        println!("   ✅ Tạo submission id={sub_id}");

        let subs = db::list_submissions(&pool, 5).await?;
        for s in &subs {
            println!(
                "     submission[{}] user={} problem={} verdict={:?}",
                s.id, s.user_id, s.problem_id, s.verdict
            );
        }
    }

    println!("✅ DB smoke test done");
    Ok(())
}