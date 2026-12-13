//! Web pages for a user's submission history and submission details.

use askama::Template;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::api::AppState;
use crate::db;
use crate::web::extractor::{UserLite, WebAuth};

const PER_PAGE: i64 = 20;

#[derive(Template)]
#[template(path = "submissions.html")]
pub struct SubmissionsTemplate {
    pub current_user: UserLite,
    pub items: Vec<SubmissionRow>,
    pub total: i64,
    pub page: i64,
    pub total_pages: i64,
    pub has_prev: bool,
    pub has_next: bool,
}

#[derive(Serialize)]
pub struct SubmissionRow {
    pub id: i64,
    pub problem_slug: String,
    pub problem_title: String,
    pub language: String,
    pub verdict_display: String,
    pub verdict_class: String,
    pub time_display: String,
    pub memory_display: String,
    pub created_at_str: String,
}

#[derive(Template)]
#[template(path = "submission_detail.html")]
pub struct SubmissionDetailTemplate {
    pub current_user: UserLite,
    pub id: i64,
    pub problem_slug: String,
    pub problem_title: String,
    pub language: String,
    pub verdict_display: String,
    pub verdict_class: String,
    pub has_verdict: bool,
    pub time_display: String,
    pub memory_display: String,
    pub score: i32,
    pub message: Option<String>,
    pub source_code: String,
    pub created_at_str: String,
    pub judged_at_str: Option<String>,
}

fn verdict_class(verdict: Option<&str>) -> String {
    match verdict {
        None => "pending".into(),
        Some("AC") => "ac".into(),
        Some("WA") => "wa".into(),
        Some("TLE") => "tle".into(),
        Some("MLE") => "mle".into(),
        Some("OLE") => "ole".into(),
        Some("RTE") => "rte".into(),
        Some("IR") => "ir".into(),
        Some("CE") => "ce".into(),
        Some("IE") => "ie".into(),
        Some(_) => "unknown".into(),
    }
}

fn verdict_display(verdict: Option<&str>) -> String {
    verdict
        .map(str::to_string)
        .unwrap_or_else(|| "Pending".into())
}

fn fmt_time(time: Option<f64>) -> String {
    time.map(|value| format!("{value:.3}s"))
        .unwrap_or_else(|| "—".into())
}

fn fmt_mem(memory: Option<i64>) -> String {
    memory
        .map(|value| format!("{value}KB"))
        .unwrap_or_else(|| "—".into())
}

#[derive(Debug, Deserialize)]
pub struct PaginationQuery {
    #[serde(default)]
    pub page: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    auth: WebAuth,
    Query(query): Query<PaginationQuery>,
) -> Result<Html<String>, Response> {
    let page = query
        .page
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);

    let total = db::count_user_submissions(&state.pool, auth.id)
        .await
        .map_err(|error| {
            tracing::error!("count_user_submissions: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
        })?;

    let total_pages = ((total + PER_PAGE - 1) / PER_PAGE).max(1);
    let page = page.min(total_pages);
    let offset = (page - 1) * PER_PAGE;

    let rows = db::list_user_submissions(&state.pool, auth.id, PER_PAGE, offset)
        .await
        .map_err(|error| {
            tracing::error!("list_user_submissions: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
        })?;

    let items = rows
        .into_iter()
        .map(|row| SubmissionRow {
            id: row.id,
            problem_slug: row.problem_slug,
            problem_title: row.problem_title,
            language: row.language,
            verdict_display: verdict_display(row.verdict.as_deref()),
            verdict_class: verdict_class(row.verdict.as_deref()),
            time_display: fmt_time(row.time_sec),
            memory_display: fmt_mem(row.memory_kb),
            created_at_str: row.created_at.format("%Y-%m-%d %H:%M:%S").to_string(),
        })
        .collect();

    let template = SubmissionsTemplate {
        current_user: UserLite {
            id: auth.id,
            username: auth.username,
            role: auth.role,
        },
        items,
        total,
        page,
        total_pages,
        has_prev: page > 1,
        has_next: page < total_pages,
    };

    Ok(Html(template.render().unwrap_or_default()))
}

pub async fn detail(
    State(state): State<AppState>,
    auth: WebAuth,
    Path(id): Path<i64>,
) -> Result<Html<String>, Response> {
    let submission = match db::find_submission_full(&state.pool, id).await {
        Ok(Some(submission)) => submission,
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Html("<h1>404 — Không tìm thấy bài nộp</h1>"),
            )
                .into_response());
        }
        Err(error) => {
            tracing::error!("find_submission_full: {error}");
            return Err((StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response());
        }
    };

    if submission.user_id != auth.id && auth.role != "admin" {
        return Err((
            StatusCode::FORBIDDEN,
            Html("<h1>403 — Không có quyền xem bài nộp này</h1>"),
        )
            .into_response());
    }

    let template = SubmissionDetailTemplate {
        current_user: UserLite {
            id: auth.id,
            username: auth.username,
            role: auth.role,
        },
        id: submission.id,
        problem_slug: submission.problem_slug,
        problem_title: submission.problem_title,
        language: submission.language,
        verdict_display: verdict_display(submission.verdict.as_deref()),
        verdict_class: verdict_class(submission.verdict.as_deref()),
        has_verdict: submission.verdict.is_some(),
        time_display: fmt_time(submission.time_sec),
        memory_display: fmt_mem(submission.memory_kb),
        score: submission.score,
        message: submission.message,
        source_code: submission.source_code,
        created_at_str: submission
            .created_at
            .format("%Y-%m-%d %H:%M:%S")
            .to_string(),
        judged_at_str: submission
            .judged_at
            .map(|date| date.format("%Y-%m-%d %H:%M:%S").to_string()),
    };

    Ok(Html(template.render().unwrap_or_default()))
}

#[derive(Serialize)]
pub struct StatusResponse {
    pub verdict: Option<String>,
    pub time_sec: Option<f64>,
    pub memory_kb: Option<i64>,
    pub score: i32,
}

pub async fn status(
    State(state): State<AppState>,
    auth: WebAuth,
    Path(id): Path<i64>,
) -> Result<Json<StatusResponse>, StatusCode> {
    let submission = db::find_submission_by_id(&state.pool, id)
        .await
        .map_err(|error| {
            tracing::error!("find_submission_by_id: {error}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)?;

    if submission.user_id != auth.id && auth.role != "admin" {
        return Err(StatusCode::FORBIDDEN);
    }

    Ok(Json(StatusResponse {
        verdict: submission.verdict,
        time_sec: submission.time_sec,
        memory_kb: submission.memory_kb,
        score: submission.score,
    }))
}
