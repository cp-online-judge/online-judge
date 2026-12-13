//! src/api/dto.rs — Data Transfer Objects.
//! Tách khỏi models để không leak password_hash / source_code trong list.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::models::{Problem, Submission, User};

// -------- Problem --------

#[derive(Serialize)]
pub struct ProblemSummary {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub time_limit_ms: i32,
    pub memory_limit_kb: i32,
}

impl From<Problem> for ProblemSummary {
    fn from(p: Problem) -> Self {
        Self {
            id: p.id,
            slug: p.slug,
            title: p.title,
            time_limit_ms: p.time_limit_ms,
            memory_limit_kb: p.memory_limit_kb,
        }
    }
}

#[derive(Serialize)]
pub struct ProblemDetail {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub statement: String,
    pub time_limit_ms: i32,
    pub memory_limit_kb: i32,
    pub output_limit_kb: i32,
    pub comparator: String,
}

impl From<Problem> for ProblemDetail {
    fn from(p: Problem) -> Self {
        Self {
            id: p.id,
            slug: p.slug,
            title: p.title,
            statement: p.statement,
            time_limit_ms: p.time_limit_ms,
            memory_limit_kb: p.memory_limit_kb,
            output_limit_kb: p.output_limit_kb,
            comparator: p.comparator,
        }
    }
}

// -------- Submission --------

#[derive(Serialize)]
pub struct SubmissionSummary {
    pub id: i64,
    pub user_id: i64,
    pub problem_id: i64,
    pub language: String,
    pub verdict: Option<String>,
    pub score: i32,
    pub time_sec: Option<f64>,
    pub memory_kb: Option<i64>,
    pub judged_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<Submission> for SubmissionSummary {
    fn from(s: Submission) -> Self {
        Self {
            id: s.id,
            user_id: s.user_id,
            problem_id: s.problem_id,
            language: s.language,
            verdict: s.verdict,
            score: s.score,
            time_sec: s.time_sec,
            memory_kb: s.memory_kb,
            judged_at: s.judged_at,
            created_at: s.created_at,
        }
    }
}

#[derive(Serialize)]
pub struct SubmissionDetail {
    pub id: i64,
    pub user_id: i64,
    pub problem_id: i64,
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

impl From<Submission> for SubmissionDetail {
    fn from(s: Submission) -> Self {
        Self {
            id: s.id,
            user_id: s.user_id,
            problem_id: s.problem_id,
            language: s.language,
            source_code: s.source_code,
            verdict: s.verdict,
            score: s.score,
            time_sec: s.time_sec,
            memory_kb: s.memory_kb,
            message: s.message,
            judged_at: s.judged_at,
            created_at: s.created_at,
        }
    }
}

// -------- User --------

#[derive(Serialize)]
pub struct UserPublic {
    pub id: i64,
    pub username: String,
    pub email: String,
    pub role: String,
    pub created_at: DateTime<Utc>,
}

impl From<User> for UserPublic {
    fn from(u: User) -> Self {
        Self {
            id: u.id,
            username: u.username,
            email: u.email,
            role: u.role,
            created_at: u.created_at,
        }
    }
}