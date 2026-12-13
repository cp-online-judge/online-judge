//! src/models.rs — structs khớp với schema DB.
//! sqlx::FromRow tự map SELECT ... AS columns theo tên field.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub email: String,
    pub password_hash: String,
    pub role: String,
    pub email_verified: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct Problem {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub statement: String,
    pub time_limit_ms: i32,
    pub memory_limit_kb: i32,
    pub output_limit_kb: i32,
    pub comparator: String,
    pub float_abs_eps: f64,
    pub float_rel_eps: f64,
    pub visibility: String,
    pub owner_id: Option<i64>,
    pub created_at: DateTime<Utc>,
}


#[derive(Debug, Clone, FromRow)]
pub struct TestCase {
    #[allow(dead_code)] // DB có, worker không cần
    pub id: i64,
    #[allow(dead_code)]
    pub problem_id: i64,
    pub ordinal: i32,
    pub input: String,
    pub expected_output: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct Submission {
    pub id: i64,
    pub user_id: i64,
    pub problem_id: i64,
    pub language: String,
    pub source_code: String,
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