//! src/worker.rs — background worker với graceful shutdown.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sqlx::{PgPool, Row};
use sysinfo::System;
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::config::DbConfig;
use crate::db;
use crate::judge::{self, Comparator, JudgeOutcome, JudgeVerdict, Language, Problem, TestCase};

// ============================================================
// Entry point — graceful shutdown + force exit on 2nd Ctrl+C
// ============================================================

pub async fn run(workers: usize) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = DbConfig::from_env()?;
    tracing::info!("DB : {}", cfg.sanitized_summary());

    let pool = db::connect(&cfg).await?;
    tracing::info!("✅ Đã kết nối Postgres");
    tracing::info!("🚀 Worker pool: {workers} workers");
    tracing::info!("   Ctrl+C để dừng clean, Ctrl+C lần 2 để force exit");

    let shutdown = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(Notify::new());

    let mut set = JoinSet::new();
    for i in 0..workers {
        let pool = pool.clone();
        let shutdown = shutdown.clone();
        let notify = notify.clone();
        set.spawn(worker_loop(i as u32, pool, shutdown, notify));
    }

    // ---- Đợi Ctrl+C lần 1 ----
    tokio::signal::ctrl_c().await?;
    tracing::info!("⏹  Ctrl+C — đợi worker hoàn thành job hiện tại...");
    shutdown.store(true, Ordering::SeqCst);
    notify.notify_waiters(); // đánh thức mọi worker đang sleep

    // ---- Đợi workers dừng HOẶC Ctrl+C lần 2 → force ----
    loop {
        tokio::select! {
            res = set.join_next() => {
                match res {
                    Some(Ok(())) => {}
                    Some(Err(e)) => tracing::error!("worker panic: {e}"),
                    None => break, // tất cả worker đã dừng
                }
            }
            _ = tokio::signal::ctrl_c() => {
                tracing::warn!("⚠ Force exit (còn {} worker)", set.len());
                std::process::exit(130);
            }
        }
    }

    tracing::info!("✅ Đã dừng clean");
    Ok(())
}

// ============================================================
// Worker loop — check shutdown mỗi iteration
// ============================================================

async fn worker_loop(
    worker_id: u32,
    pool: PgPool,
    shutdown: Arc<AtomicBool>,
    notify: Arc<Notify>,
) {
    let box_id = worker_id;

    // Cleanup box rác từ lần crash trước
    let mut cleanup_cmd = std::process::Command::new("isolate");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cleanup_cmd.process_group(0);
    }
    let _ = cleanup_cmd
        .args(["--cleanup", "--wait"])
        .arg(format!("--box-id={box_id}"))
        .output();

    tracing::info!("worker[{worker_id}] sẵn sàng (box={box_id})");

    loop {
        if shutdown.load(Ordering::SeqCst) {
            tracing::info!("worker[{worker_id}] dừng");
            return;
        }

        let memory_check_shutdown = Arc::clone(&shutdown);
        match tokio::task::spawn_blocking(move || {
            wait_for_memory(1024, &memory_check_shutdown)
        })
        .await
        {
            Ok(true) => {}
            Ok(false) => {
                tracing::info!("worker[{worker_id}] dừng khi chờ RAM");
                return;
            }
            Err(error) => {
                tracing::error!("worker[{worker_id}] lỗi khi kiểm tra RAM: {error}");
                continue;
            }
        }

        match claim_and_judge(&pool, box_id, worker_id).await {
            Ok(true) => {
                let mut system = System::new();
                system.refresh_memory();
                if system.available_memory() < 1024 * 1024 * 1024 {
                    tracing::info!("worker[{worker_id}] RAM thấp sau khi chấm, nghỉ 1s");
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                        _ = notify.notified() => {}
                    }
                }
            }
            Ok(false) => {
                // Hết việc — chờ 500ms HOẶC bị notify wake-up
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                    _ = notify.notified() => {}
                }
            }
            Err(e) => {
                tracing::error!("worker[{worker_id}] lỗi: {e}");
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    _ = notify.notified() => {}
                }
            }
        }
    }
}

fn wait_for_memory(min_available_mb: u64, shutdown: &AtomicBool) -> bool {
    let mut system = System::new();
    loop {
        if shutdown.load(Ordering::SeqCst) {
            return false;
        }

        system.refresh_memory();
        let available_mb = system.available_memory() / (1024 * 1024);
        if available_mb >= min_available_mb {
            return true;
        }

        tracing::warn!(
            "Chỉ còn {} MB RAM (cần {} MB). Tạm dừng chấm...",
            available_mb,
            min_available_mb
        );
        std::thread::sleep(Duration::from_millis(500));
    }
}

// ============================================================
// Claim + judge 1 job
// ============================================================

async fn claim_and_judge(
    pool: &PgPool,
    box_id: u32,
    worker_id: u32,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    // ---- Claim 1 job qua SKIP LOCKED ----
    let row = sqlx::query(
        "UPDATE submissions
         SET judging_at = now(), status = 'compiling', current_test = 0
         WHERE id = (
             SELECT id FROM submissions
             WHERE verdict IS NULL
               AND (judging_at IS NULL OR judging_at < now() - interval '5 minutes')
             ORDER BY id
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING id, problem_id, language, source_code",
    )
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(false); // không có việc
    };

    let submission_id: i64 = row.get("id");
    let problem_id: i64 = row.get("problem_id");
    let language_str: String = row.get("language");
    let source_code: String = row.get("source_code");

    tracing::info!("worker[{worker_id}] → submission {submission_id}");

    sqlx::query("DELETE FROM submission_test_results WHERE submission_id = $1")
        .bind(submission_id)
        .execute(pool)
        .await?;

    // ---- Load problem + test cases ----
    let problem_row = match db::find_problem_by_id(pool, problem_id).await? {
        Some(p) => p,
        None => {
            return finalize(
                pool,
                submission_id,
                &JudgeOutcome {
                    verdict: JudgeVerdict::InternalError(format!(
                        "problem {problem_id} không tồn tại"
                    )),
                    max_time_sec: 0.0,
                    max_memory_kb: 0,
                    score: 0,
                    max_score: 100,
                },
                worker_id,
            )
            .await;
        }
    };
    let test_rows = db::list_test_cases(pool, problem_id).await?;

    // ---- Build judge::Problem ----
    let judge_problem = to_judge_problem(&problem_row, test_rows);

    // ---- Parse language ----
    let lang = match parse_language(&language_str) {
        Ok(l) => l,
        Err(e) => {
            return finalize(
                pool,
                submission_id,
                &JudgeOutcome {
                    verdict: JudgeVerdict::InternalError(e),
                    max_time_sec: 0.0,
                    max_memory_kb: 0,
                    score: 0,
                    max_score: 100,
                },
                worker_id,
            )
            .await;
        }
    };

    // ---- Chấm trên blocking thread ----
    // judge::judge() là sync (dùng Command, fs) — không chạy trên tokio runtime
    let (progress_tx, mut progress_rx) = tokio::sync::mpsc::unbounded_channel();
    let progress_pool = pool.clone();
    let progress_task = tokio::spawn(async move {
        while let Some(progress) = progress_rx.recv().await {
            match progress {
                judge::JudgeProgress::Compiling => {
                    sqlx::query(
                        "UPDATE submissions
                         SET status = 'compiling', current_test = 0
                         WHERE id = $1",
                    )
                    .bind(submission_id)
                    .execute(&progress_pool)
                    .await
                    .map_err(|error| {
                        tracing::error!(
                            "could not update compiling status for submission {submission_id}: {error}"
                        );
                        error
                    })?;
                }
                judge::JudgeProgress::Running(index) => {
                    let current_test = match i32::try_from(index) {
                        Ok(index) => index,
                        Err(error) => {
                            tracing::error!(
                                "test index out of range for submission {submission_id}: {error}"
                            );
                            continue;
                        }
                    };
                    sqlx::query(
                        "UPDATE submissions
                         SET status = 'running', current_test = $1
                         WHERE id = $2",
                    )
                    .bind(current_test)
                    .bind(submission_id)
                    .execute(&progress_pool)
                    .await
                    .map_err(|error| {
                        tracing::error!(
                            "could not update running status for submission {submission_id}: {error}"
                        );
                        error
                    })?;
                }
                judge::JudgeProgress::TestFinished(test) => {
                    let test_index = match i32::try_from(test.index) {
                        Ok(index) => index,
                        Err(error) => {
                            tracing::error!(
                                "test index out of range for submission {submission_id}: {error}"
                            );
                            continue;
                        }
                    };
                    let memory_kb = match i64::try_from(test.memory_kb) {
                        Ok(memory_kb) => memory_kb,
                        Err(error) => {
                            tracing::error!(
                                "test memory out of range for submission {submission_id}: {error}"
                            );
                            continue;
                        }
                    };
                    let verdict = if test.score == test.max_score {
                        "AC"
                    } else {
                        test.verdict.as_str()
                    };

                    sqlx::query(
                        "INSERT INTO submission_test_results
                         (submission_id, test_index, verdict, time_sec, memory_kb, score, max_score, message)
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                    )
                    .bind(submission_id)
                    .bind(test_index)
                    .bind(verdict)
                    .bind(test.time_sec)
                    .bind(memory_kb)
                    .bind(test.score)
                    .bind(test.max_score)
                    .bind(&test.message)
                    .execute(&progress_pool)
                    .await
                    .map_err(|error| {
                        tracing::error!(
                            "could not save test {test_index} for submission {submission_id}: {error}"
                        );
                        error
                    })?;
                }
            }
        }
        Ok::<(), sqlx::Error>(())
    });

    let judge_result = tokio::task::spawn_blocking(move || {
        judge::judge(&source_code, lang, &judge_problem, box_id, progress_tx)
    })
    .await;
    progress_task.await??;
    let outcome = judge_result?;

    finalize(pool, submission_id, &outcome, worker_id).await
}

// ============================================================
// Ghi kết quả vào DB
// ============================================================

async fn finalize(
    pool: &PgPool,
    submission_id: i64,
    outcome: &JudgeOutcome,
    worker_id: u32,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let verdict_str = outcome.verdict.as_str();
    let message = verdict_message(&outcome.verdict);

    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE submissions
         SET verdict = $1, message = $2, score = $3, status = 'done',
             time_sec = $4, memory_kb = $5, judged_at = now()
         WHERE id = $6",
    )
    .bind(verdict_str)
    .bind(message)
    .bind(outcome.score)
    .bind(outcome.max_time_sec)
    .bind(outcome.max_memory_kb as i64)
    .bind(submission_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    tracing::info!(
        "worker[{worker_id}] ✓ submission {submission_id} → {} ({:.3}s {}KB, {}/{})",
        verdict_str,
        outcome.max_time_sec,
        outcome.max_memory_kb,
        outcome.score,
        outcome.max_score
    );
    Ok(true)
}

// ============================================================
// Helpers
// ============================================================

fn parse_language(s: &str) -> Result<Language, String> {
    match s.to_lowercase().as_str() {
        "cpp" | "c++" | "cxx" => Ok(Language::Cpp),
        "c" => Ok(Language::C),
        "rust" | "rs" => Ok(Language::Rust),
        "python" | "py" | "python3" => Ok(Language::Python),
        _ => Err(format!("ngôn ngữ không hỗ trợ: '{s}'")),
    }
}

fn to_judge_problem(p: &crate::models::Problem, tests: Vec<crate::models::TestCase>) -> Problem {
    let comparator = match p.comparator.as_str() {
        "token" => Comparator::Token,
        "float" => Comparator::Float {
            abs_eps: p.float_abs_eps,
            rel_eps: p.float_rel_eps,
        },
        _ => Comparator::Exact,
    };

    Problem {
        name: p.title.clone(),
        time_limit_sec: p.time_limit_ms as f64 / 1000.0,
        memory_limit_kb: p.memory_limit_kb as u64,
        output_limit_kb: p.output_limit_kb as u64,
        comparator,
        tests: tests
            .into_iter()
            .map(|t| TestCase {
                input: t.input,
                expected_output: t.expected_output,
            })
            .collect(),
    }
}

fn verdict_message(v: &JudgeVerdict) -> Option<String> {
    use JudgeVerdict::*;
    match v {
        Accepted => None,
        WrongAnswer {
            test,
            expected_preview,
            actual_preview,
        } => Some(format!(
            "WA test {test}: expected={expected_preview:?} actual={actual_preview:?}"
        )),
        TimeLimitExceeded {
            test,
            time_sec,
            wall_sec,
        } => Some(format!(
            "TLE test {test}: time={time_sec:.3}s wall={wall_sec:.3}s"
        )),
        MemoryLimitExceeded { test, memory_kb } => {
            Some(format!("MLE test {test}: mem={memory_kb}KB"))
        }
        OutputLimitExceeded { test, output_kb } => {
            Some(format!("OLE test {test}: output={output_kb}KB"))
        }
        RuntimeError {
            test,
            exit_code,
            signal,
            stderr_preview,
        } => {
            let first = stderr_preview.lines().next().unwrap_or("");
            Some(format!(
                "RTE test {test}: exit={exit_code:?} signal={signal:?} stderr={first:?}"
            ))
        }
        InvalidReturn { test, exit_code } => {
            Some(format!("IR test {test}: exit={exit_code:?}"))
        }
        CompilationError(m) => {
            let first = m.lines().next().unwrap_or("");
            Some(format!("CE: {first}"))
        }
        InternalError(m) => Some(format!("IE: {m}")),
    }
}