//! src/db/mod.rs — Postgres pool + query helpers.
//! Dùng runtime query_as (không macro) để không cần DATABASE_URL lúc compile.

use chrono::{DateTime, Utc};
use sqlx::Row;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};

use crate::config::DbConfig;
use crate::models::{Problem, Submission, TestCase, User};

// ============================================================
// Connect
// ============================================================

pub async fn connect(cfg: &DbConfig) -> Result<PgPool, sqlx::Error> {
    let opts: PgConnectOptions = if let Some(url) = &cfg.url_override {
        url.parse()?
    } else {
        PgConnectOptions::new()
            .host(&cfg.host)
            .port(cfg.port)
            .username(&cfg.user)
            .password(&cfg.password)
            .database(&cfg.database)
    };

    PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                // Ép mọi connection mới dùng UTC
                sqlx::query("SET TIME ZONE 'UTC'").execute(conn).await?;
                Ok(())
            })
        })
        .connect_with(opts)
        .await
}

// ============================================================
// Users
// ============================================================

pub async fn list_users(pool: &PgPool) -> Result<Vec<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        "SELECT id, username, email, password_hash, role, email_verified, created_at
         FROM users ORDER BY id",
    )
    .fetch_all(pool)
    .await
}

pub async fn find_user_by_username(
    pool: &PgPool,
    username: &str,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        "SELECT id, username, email, password_hash, role, email_verified, created_at
         FROM users WHERE username = $1",
    )
    .bind(username)
    .fetch_optional(pool)
    .await
}

// ============================================================
// Problems
// ============================================================

pub async fn list_problems(pool: &PgPool) -> Result<Vec<Problem>, sqlx::Error> {
    sqlx::query_as::<_, Problem>(
        "SELECT id, slug, title, statement, time_limit_ms, memory_limit_kb,
                output_limit_kb, comparator, float_abs_eps, float_rel_eps, created_at
         FROM problems ORDER BY id",
    )
    .fetch_all(pool)
    .await
}

pub async fn find_problem_by_slug(
    pool: &PgPool,
    slug: &str,
) -> Result<Option<Problem>, sqlx::Error> {
    sqlx::query_as::<_, Problem>(
        "SELECT id, slug, title, statement, time_limit_ms, memory_limit_kb,
                output_limit_kb, comparator, float_abs_eps, float_rel_eps, created_at
         FROM problems WHERE slug = $1",
    )
    .bind(slug)
    .fetch_optional(pool)
    .await
}

pub async fn list_test_cases(
    pool: &PgPool,
    problem_id: i64,
) -> Result<Vec<TestCase>, sqlx::Error> {
    sqlx::query_as::<_, TestCase>(
        "SELECT id, problem_id, ordinal, input, expected_output
         FROM test_cases WHERE problem_id = $1 ORDER BY ordinal",
    )
    .bind(problem_id)
    .fetch_all(pool)
    .await
}

// ============================================================
// Submissions
// ============================================================

pub async fn create_submission(
    pool: &PgPool,
    user_id: i64,
    problem_id: i64,
    language: &str,
    source_code: &str,
) -> Result<i64, sqlx::Error> {
    let row = sqlx::query(
        "INSERT INTO submissions (user_id, problem_id, language, source_code)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(user_id)
    .bind(problem_id)
    .bind(language)
    .bind(source_code)
    .fetch_one(pool)
    .await?;
    Ok(row.get::<i64, _>("id"))
}

pub async fn list_submissions(
    pool: &PgPool,
    limit: i64,
) -> Result<Vec<Submission>, sqlx::Error> {
    sqlx::query_as::<_, Submission>(
        "SELECT id, user_id, problem_id, language, source_code, verdict, score,
                time_sec, memory_kb, message, judged_at, created_at
         FROM submissions ORDER BY id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
}
pub async fn find_submission_by_id(
    pool: &PgPool,
    id: i64,
) -> Result<Option<Submission>, sqlx::Error> {
    sqlx::query_as::<_, Submission>(
        "SELECT id, user_id, problem_id, language, source_code, verdict, score,
                time_sec, memory_kb, message, judged_at, created_at
         FROM submissions WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}
pub async fn find_problem_by_id(
    pool: &PgPool,
    id: i64,
) -> Result<Option<Problem>, sqlx::Error> {
    sqlx::query_as::<_, Problem>(
        "SELECT id, slug, title, statement, time_limit_ms, memory_limit_kb,
                output_limit_kb, comparator, float_abs_eps, float_rel_eps, created_at
         FROM problems WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}
pub async fn create_user(
    pool: &PgPool,
    username: &str,
    email: &str,
    password_hash: &str,
    role: &str,
) -> Result<i64, sqlx::Error> {
    let row = sqlx::query(
        "INSERT INTO users (username, email, password_hash, role)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(username)
    .bind(email)
    .bind(password_hash)
    .bind(role)
    .fetch_one(pool)
    .await?;
    Ok(row.get::<i64, _>("id"))
}

pub async fn create_user_full(
    pool: &PgPool,
    username: &str,
    email: &str,
    password_hash: &str,
    role: &str,
    email_verified: bool,
) -> Result<i64, sqlx::Error> {
    let row = sqlx::query(
        "INSERT INTO users (username, email, password_hash, role, email_verified)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(username)
    .bind(email)
    .bind(password_hash)
    .bind(role)
    .bind(email_verified)
    .fetch_one(pool)
    .await?;
    Ok(row.get::<i64, _>("id"))
}

pub async fn find_user_by_id(
    pool: &PgPool,
    id: i64,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        "SELECT id, username, email, password_hash, role, email_verified, created_at
         FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn find_user_by_email(
    pool: &PgPool,
    email: &str,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        "SELECT id, username, email, password_hash, role, email_verified, created_at
         FROM users WHERE email = $1",
    )
    .bind(email)
    .fetch_optional(pool)
    .await
}

pub async fn set_email_verified(
    pool: &PgPool,
    user_id: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE users SET email_verified = true
         WHERE id = $1 AND email_verified = false",
    )
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Cập nhật password cho user CHƯA verify.
/// Trả false nếu user đã verify (không cho ghi đè).
pub async fn update_unverified_password(
    pool: &PgPool,
    user_id: i64,
    new_password_hash: &str,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE users SET password_hash = $1, email_verified = false
         WHERE id = $2 AND email_verified = false",
    )
    .bind(new_password_hash)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Xoá user CHƯA verify. Trả false nếu đã verify.
pub async fn delete_unverified_user(
    pool: &PgPool,
    user_id: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM users WHERE id = $1 AND email_verified = false",
    )
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}
/// Xoá user chưa verify quá TTL. Trả về danh sách user đã xoá.
pub async fn cleanup_unverified_users(
    pool: &PgPool,
    ttl_minutes: i64,
) -> Result<Vec<(i64, String, String)>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (i64, String, String)>(
        "DELETE FROM users
         WHERE email_verified = false
           AND created_at < now() - ($1::int * interval '1 minute')
         RETURNING id, username, email",
    )
    .bind(ttl_minutes as i32)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ============================================================
// Web submissions (có join problem + pagination)
// ============================================================

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SubmissionListRow {
    pub id: i64,
    pub problem_slug: String,
    pub problem_title: String,
    pub language: String,
    pub verdict: Option<String>,
    pub time_sec: Option<f64>,
    pub memory_kb: Option<i64>,
    pub created_at: DateTime<Utc>,
}

pub async fn count_user_submissions(pool: &PgPool, user_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*)::bigint FROM submissions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
}

pub async fn list_user_submissions(
    pool: &PgPool,
    user_id: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<SubmissionListRow>, sqlx::Error> {
    sqlx::query_as::<_, SubmissionListRow>(
        "SELECT s.id,
                p.slug  AS problem_slug,
                p.title AS problem_title,
                s.language, s.verdict, s.time_sec, s.memory_kb, s.created_at
         FROM submissions s
         JOIN problems p ON p.id = s.problem_id
         WHERE s.user_id = $1
         ORDER BY s.id DESC
         LIMIT $2 OFFSET $3",
    )
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SubmissionFull {
    pub id: i64,
    pub user_id: i64,
    pub problem_id: i64,
    pub problem_slug: String,
    pub problem_title: String,
    pub language: String,
    pub source_code: String,
    pub verdict: Option<String>,
    pub score: i32,
    pub time_sec: Option<f64>,
    pub memory_kb: Option<i64>,
    pub message: Option<String>,
    pub judged_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

pub async fn find_submission_full(
    pool: &PgPool,
    id: i64,
) -> Result<Option<SubmissionFull>, sqlx::Error> {
    sqlx::query_as::<_, SubmissionFull>(
        "SELECT s.id, s.user_id, s.problem_id,
                p.slug  AS problem_slug,
                p.title AS problem_title,
                s.language, s.source_code, s.verdict, s.score,
                s.time_sec, s.memory_kb, s.message, s.judged_at, s.created_at
         FROM submissions s
         JOIN problems p ON p.id = s.problem_id
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}