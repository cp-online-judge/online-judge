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
    pub prev_url: String,
    pub next_url: String,
    pub current_user_filter: Option<String>,
    pub current_problem_filter: Option<String>,
    pub current_sort: String,
}

#[derive(Serialize)]
pub struct SubmissionRow {
    pub id: i64,
    pub username: String,
    pub problem_slug: String,
    pub problem_title: String,
    pub language: String,
    pub verdict_display: String,
    pub verdict_class: String,
    pub score: i32,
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
    pub max_score: i32,
    pub message: Option<String>,
    pub source_code: Option<String>,
    pub is_full_view: bool,
    pub status: String,
    pub current_test: i32,
    pub final_verdict: String,
    pub test_results: Vec<TestCaseView>,
    pub created_at_str: String,
    pub judged_at_str: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TestCaseView {
    pub index: i32,
    pub verdict: String,
    pub verdict_class: String,
    pub time_sec: f64,
    pub memory_kb: i64,
    pub score: i32,
    pub max_score: i32,
    pub message: Option<String>,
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

fn encode_query_component(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            b' ' => encoded.push('+'),
            _ => {
                encoded.push('%');
                encoded.push(char::from(HEX[usize::from(byte >> 4)]));
                encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    encoded
}

fn pagination_url(
    target_page: i64,
    user_filter: Option<&str>,
    problem_filter: Option<&str>,
    sort: &str,
) -> String {
    let mut params = Vec::new();
    if let Some(user) = user_filter {
        params.push(format!("user={}", encode_query_component(user)));
    }
    if let Some(problem) = problem_filter {
        params.push(format!("problem={}", encode_query_component(problem)));
    }
    if sort != "newest" {
        params.push(format!("sort={sort}"));
    }
    if target_page > 1 {
        params.push(format!("page={target_page}"));
    }

    if params.is_empty() {
        "/submissions".to_string()
    } else {
        format!("/submissions?{}", params.join("&"))
    }
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub problem: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    auth: WebAuth,
    Query(query): Query<ListQuery>,
) -> Result<Html<String>, Response> {
    let page = query
        .page
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);

    let user_filter = query.user.as_deref().filter(|value| !value.is_empty());
    let problem_filter = query.problem.as_deref().filter(|value| !value.is_empty());
    let sort = match query.sort.as_deref() {
        Some("time") => "time",
        Some("memory") => "memory",
        _ => "newest",
    };

    let total = db::count_submissions_filtered(
        &state.pool,
        user_filter,
        problem_filter,
        auth.id,
        &auth.role,
    )
        .await
        .map_err(|error| {
            tracing::error!("count_submissions_filtered: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
        })?;

    let total_pages = ((total + PER_PAGE - 1) / PER_PAGE).max(1);
    let page = page.min(total_pages);
    let offset = (page - 1) * PER_PAGE;

    let rows = db::list_submissions_filtered(
        &state.pool,
        user_filter,
        problem_filter,
        sort,
        PER_PAGE,
        offset,
        auth.id,
        &auth.role,
    )
        .await
        .map_err(|error| {
            tracing::error!("list_submissions_filtered: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
        })?;

    let items = rows
        .into_iter()
        .map(|row| SubmissionRow {
            id: row.id,
            username: row.username,
            problem_slug: row.problem_slug,
            problem_title: row.problem_title,
            language: row.language,
            verdict_display: verdict_display(row.verdict.as_deref()),
            verdict_class: verdict_class(row.verdict.as_deref()),
            score: row.score,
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
        prev_url: pagination_url(page - 1, user_filter, problem_filter, sort),
        next_url: pagination_url(page + 1, user_filter, problem_filter, sort),
        current_user_filter: user_filter.map(str::to_string),
        current_problem_filter: problem_filter.map(str::to_string),
        current_sort: sort.to_string(),
    };

    Ok(Html(template.render().unwrap_or_default()))
}

pub async fn detail(
    State(state): State<AppState>,
    auth: WebAuth,
    Path(id): Path<i64>,
) -> Result<Html<String>, Response> {
    let mut submission = match db::find_submission_full(&state.pool, id).await {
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

    let problem = match db::find_problem_by_id(&state.pool, submission.problem_id).await {
        Ok(Some(problem)) => problem,
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Html("<h1>404 — Problem không tồn tại</h1>"),
            )
                .into_response());
        }
        Err(error) => {
            tracing::error!("find_problem_by_id: {error}");
            return Err((StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response());
        }
    };

    let access = db::submission_access(
        &state.pool,
        auth.id,
        &auth.role,
        submission.user_id,
        &problem,
    )
    .await
    .map_err(|error| {
        tracing::error!("submission_access: {error}");
        (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
    })?;

    if access == db::SubmissionAccess::Denied {
        return Err((
            StatusCode::FORBIDDEN,
            Html("<h1>403 — Không có quyền xem bài nộp này</h1>"),
        )
            .into_response());
    }

    let is_full_view = matches!(access, db::SubmissionAccess::Full);
    if !is_full_view {
        submission.source_code = None;
        submission.message = None;
    }

    let test_results = if is_full_view {
        db::get_submission_test_results(&state.pool, submission.id)
            .await
            .map_err(|error| {
                tracing::error!("get_submission_test_results: {error}");
                (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
            })?
            .into_iter()
            .map(|result| TestCaseView {
                index: result.test_index,
                verdict_class: match result.verdict.as_str() {
                    "AC" => "ac",
                    "WA" => "wa",
                    "TLE" => "tle",
                    "MLE" => "mle",
                    "OLE" => "ole",
                    "RTE" => "rte",
                    "IR" => "ir",
                    "CE" => "ce",
                    _ => "unknown",
                }
                .to_string(),
                verdict: result.verdict,
                time_sec: result.time_sec,
                memory_kb: result.memory_kb,
                score: result.score,
                max_score: result.max_score,
                message: result.message,
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let (v_display, v_class) = if let Some(verdict) = &submission.verdict {
        (
            verdict_display(Some(verdict)),
            verdict_class(Some(verdict)),
        )
    } else {
        let display = match submission.status.as_str() {
            "compiling" => "Compiling",
            "running" => "Running",
            _ => "In Queue",
        };
        (display.to_string(), "pending".to_string())
    };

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
        verdict_display: v_display,
        verdict_class: v_class,
        has_verdict: submission.verdict.is_some(),
        time_display: fmt_time(submission.time_sec),
        memory_display: fmt_mem(submission.memory_kb),
        score: submission.score,
        max_score: 100,
        message: submission.message,
        source_code: submission.source_code,
        is_full_view,
        status: submission.status,
        current_test: submission.current_test,
        final_verdict: verdict_display(submission.verdict.as_deref()),
        test_results,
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
    pub status: String,
    pub current_test: i32,
    pub time_sec: Option<f64>,
    pub memory_kb: Option<i64>,
    pub score: i32,
    pub tests: Vec<TestCaseView>,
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

    let problem = db::find_problem_by_id(&state.pool, submission.problem_id)
        .await
        .map_err(|error| {
            tracing::error!("find_problem_by_id: {error}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)?;

    let access = db::submission_access(
        &state.pool,
        auth.id,
        &auth.role,
        submission.user_id,
        &problem,
    )
        .await
        .map_err(|error| {
            tracing::error!("submission_access: {error}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    if access == db::SubmissionAccess::Denied {
        return Err(StatusCode::FORBIDDEN);
    }

    let tests = if access == db::SubmissionAccess::Full {
        db::get_submission_test_results(&state.pool, submission.id)
            .await
            .map_err(|error| {
                tracing::error!("get_submission_test_results: {error}");
                StatusCode::INTERNAL_SERVER_ERROR
            })?
            .into_iter()
            .map(|result| TestCaseView {
                index: result.test_index,
                verdict_class: verdict_class(Some(&result.verdict)),
                verdict: result.verdict,
                time_sec: result.time_sec,
                memory_kb: result.memory_kb,
                score: result.score,
                max_score: result.max_score,
                message: result.message,
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(StatusResponse {
        verdict: submission.verdict,
        status: submission.status,
        current_test: submission.current_test,
        time_sec: submission.time_sec,
        memory_kb: submission.memory_kb,
        score: submission.score,
        tests,
    }))
}
