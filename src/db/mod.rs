//! src/db/mod.rs — Postgres pool + query helpers.
//! Dùng runtime query_as (không macro) để không cần DATABASE_URL lúc compile.

use chrono::{DateTime, Utc};
use sqlx::AssertSqlSafe;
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
                output_limit_kb, comparator, float_abs_eps, float_rel_eps,
                visibility, owner_id, created_at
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
                output_limit_kb, comparator, float_abs_eps, float_rel_eps,
                visibility, owner_id, created_at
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
        "SELECT id, user_id, problem_id, language, source_code, verdict, status, current_test, score,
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
        "SELECT id, user_id, problem_id, language, source_code, verdict, status, current_test, score,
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
                output_limit_kb, comparator, float_abs_eps, float_rel_eps,
                visibility, owner_id, created_at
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
pub struct SubmissionFilterRow {
    pub id: i64,
    pub username: String,
    pub problem_slug: String,
    pub problem_title: String,
    pub language: String,
    pub verdict: Option<String>,
    pub score: i32,
    pub time_sec: Option<f64>,
    pub memory_kb: Option<i64>,
    pub created_at: DateTime<Utc>,
}

pub async fn count_submissions_filtered(
    pool: &PgPool,
    user_filter: Option<&str>,
    problem_filter: Option<&str>,
    viewer_id: i64,
    viewer_role: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*)::bigint FROM submissions s
         JOIN users u ON u.id = s.user_id
         JOIN problems p ON p.id = s.problem_id
         WHERE ($1::text IS NULL OR u.username = $1)
           AND ($2::text IS NULL OR p.slug = $2)
           AND (s.user_id = $3 OR p.visibility = 'public'
                OR p.owner_id = $3 OR $4 = 'admin')",
    )
    .bind(user_filter)
    .bind(problem_filter)
    .bind(viewer_id)
    .bind(viewer_role)
    .fetch_one(pool)
    .await
}

pub async fn list_submissions_filtered(
    pool: &PgPool,
    user_filter: Option<&str>,
    problem_filter: Option<&str>,
    sort: &str,
    limit: i64,
    offset: i64,
    viewer_id: i64,
    viewer_role: &str,
) -> Result<Vec<SubmissionFilterRow>, sqlx::Error> {
    let order = match sort {
        "time" => "s.time_sec ASC NULLS LAST",
        "memory" => "s.memory_kb ASC NULLS LAST",
        _ => "s.id DESC",
    };
    let sql = format!(
        "SELECT s.id, u.username, p.slug AS problem_slug, p.title AS problem_title,
                s.language, s.verdict, s.score, s.time_sec, s.memory_kb, s.created_at
         FROM submissions s
         JOIN users u ON u.id = s.user_id
         JOIN problems p ON p.id = s.problem_id
         WHERE ($1::text IS NULL OR u.username = $1)
           AND ($2::text IS NULL OR p.slug = $2)
           AND (s.user_id = $3 OR p.visibility = 'public'
                OR p.owner_id = $3 OR $4 = 'admin')
         ORDER BY {order}
         LIMIT $5 OFFSET $6"
    );
    sqlx::query_as::<_, SubmissionFilterRow>(AssertSqlSafe(sql))
        .bind(user_filter)
        .bind(problem_filter)
        .bind(viewer_id)
        .bind(viewer_role)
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
    pub source_code: Option<String>,
    pub verdict: Option<String>,
    pub status: String,
    pub current_test: i32,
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
                s.language, s.source_code, s.verdict, s.status, s.current_test, s.score,
                s.time_sec, s.memory_kb, s.message, s.judged_at, s.created_at
         FROM submissions s
         JOIN problems p ON p.id = s.problem_id
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SubmissionTestResult {
    pub test_index: i32,
    pub verdict: String,
    pub time_sec: f64,
    pub memory_kb: i64,
    pub score: i32,
    pub max_score: i32,
    pub message: Option<String>,
}

pub async fn get_submission_test_results(
    pool: &PgPool,
    submission_id: i64,
) -> Result<Vec<SubmissionTestResult>, sqlx::Error> {
    sqlx::query_as::<_, SubmissionTestResult>(
        "SELECT test_index, verdict, time_sec, memory_kb, score, max_score, message
         FROM submission_test_results
         WHERE submission_id = $1
         ORDER BY test_index ASC",
    )
    .bind(submission_id)
    .fetch_all(pool)
    .await
}

// ============================================================
// Problem list views
// ============================================================

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ProblemListItem {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub visibility: String,
    pub owner_id: Option<i64>,
    pub time_limit_ms: i32,
    pub memory_limit_kb: i32,
    pub ac_count: i64,
    pub total_count: i64,
}

const PROBLEM_LIST_SELECT: &str = "
    SELECT p.id, p.slug, p.title, p.visibility, p.owner_id,
           p.time_limit_ms, p.memory_limit_kb,
           (SELECT COUNT(*) FROM submissions s
              WHERE s.problem_id = p.id AND s.verdict = 'AC')::bigint AS ac_count,
           (SELECT COUNT(*) FROM submissions s
              WHERE s.problem_id = p.id)::bigint AS total_count
    FROM problems p";

pub async fn list_public_problems(pool: &PgPool) -> Result<Vec<ProblemListItem>, sqlx::Error> {
    let sql = format!("{PROBLEM_LIST_SELECT} WHERE p.visibility = 'public' ORDER BY p.id DESC");
    sqlx::query_as::<_, ProblemListItem>(AssertSqlSafe(sql))
        .fetch_all(pool)
        .await
}

pub async fn list_problems_owned_by(
    pool: &PgPool,
    owner_id: i64,
) -> Result<Vec<ProblemListItem>, sqlx::Error> {
    let sql = format!("{PROBLEM_LIST_SELECT} WHERE p.owner_id = $1 ORDER BY p.id DESC");
    sqlx::query_as::<_, ProblemListItem>(AssertSqlSafe(sql))
        .bind(owner_id)
        .fetch_all(pool)
        .await
}

pub async fn list_all_problems(pool: &PgPool) -> Result<Vec<ProblemListItem>, sqlx::Error> {
    let sql = format!("{PROBLEM_LIST_SELECT} ORDER BY p.id DESC");
    sqlx::query_as::<_, ProblemListItem>(AssertSqlSafe(sql))
        .fetch_all(pool)
        .await
}

// ============================================================
// Permission helpers
// ============================================================

pub async fn user_has_accepted(
    pool: &PgPool,
    user_id: i64,
    problem_id: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM submissions
            WHERE user_id = $1 AND problem_id = $2 AND verdict = 'AC'
         )",
    )
    .bind(user_id)
    .bind(problem_id)
    .fetch_one(pool)
    .await
}

/// Whether a viewer can access a problem statement.
pub fn can_access_problem(problem: &Problem, viewer_id: Option<i64>, viewer_role: &str) -> bool {
    if problem.visibility == "public" {
        return true;
    }
    let Some(user_id) = viewer_id else {
        return false;
    };
    viewer_role == "admin" || problem.owner_id == Some(user_id)
}

// ============================================================
// Problem submissions
// ============================================================

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ProblemSubmissionRow {
    pub id: i64,
    pub user_id: i64,
    pub username: String,
    pub language: String,
    pub verdict: Option<String>,
    pub time_sec: Option<f64>,
    pub memory_kb: Option<i64>,
    pub created_at: DateTime<Utc>,
}

pub async fn count_problem_submissions(
    pool: &PgPool,
    problem_id: i64,
    only_user: Option<i64>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*)::bigint FROM submissions
         WHERE problem_id = $1
           AND ($2::bigint IS NULL OR user_id = $2)",
    )
    .bind(problem_id)
    .bind(only_user)
    .fetch_one(pool)
    .await
}

pub async fn list_problem_submissions(
    pool: &PgPool,
    problem_id: i64,
    only_user: Option<i64>,
    limit: i64,
    offset: i64,
) -> Result<Vec<ProblemSubmissionRow>, sqlx::Error> {
    sqlx::query_as::<_, ProblemSubmissionRow>(
        "SELECT s.id, s.user_id, u.username,
                s.language, s.verdict, s.time_sec, s.memory_kb, s.created_at
         FROM submissions s
         JOIN users u ON u.id = s.user_id
         WHERE s.problem_id = $1
           AND ($2::bigint IS NULL OR s.user_id = $2)
         ORDER BY s.id DESC
         LIMIT $3 OFFSET $4",
    )
    .bind(problem_id)
    .bind(only_user)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

// ============================================================
// Submission access levels
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmissionAccess {
    /// Full access to source code, message, verdict, and timing.
    Full,
    /// Access to verdict, timing, memory, and score only.
    SummaryOnly,
    /// No access.
    Denied,
}

pub async fn submission_access(
    pool: &PgPool,
    viewer_id: i64,
    viewer_role: &str,
    sub_owner_id: i64,
    problem: &Problem,
) -> Result<SubmissionAccess, sqlx::Error> {
    if sub_owner_id == viewer_id || viewer_role == "admin" {
        return Ok(SubmissionAccess::Full);
    }
    if problem.owner_id == Some(viewer_id) {
        return Ok(SubmissionAccess::Full);
    }
    if problem.visibility == "public" {
        let has_ac = user_has_accepted(pool, viewer_id, problem.id).await?;
        return Ok(if has_ac {
            SubmissionAccess::Full
        } else {
            SubmissionAccess::SummaryOnly
        });
    }
    Ok(SubmissionAccess::Denied)
}