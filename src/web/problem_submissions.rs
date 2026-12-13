//! Submission list for a problem, with all/mine visibility controls.

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;

use crate::api::AppState;
use crate::db;
use crate::web::extractor::WebAuth;

const PER_PAGE: i64 = 20;

#[derive(Template)]
#[template(path = "problem_submissions.html")]
pub struct ProblemSubmissionsTemplate {
    pub current_user: crate::web::extractor::UserLite,
    pub slug: String,
    pub title: String,
    pub filter: String,
    pub show_all_tab: bool,
    pub items: Vec<Row>,
    pub total: i64,
    pub page: i64,
    pub total_pages: i64,
    pub has_prev: bool,
    pub has_next: bool,
}

pub struct Row {
    pub id: i64,
    pub username: String,
    pub is_self: bool,
    pub language: String,
    pub verdict_display: String,
    pub verdict_class: String,
    pub time_display: String,
    pub memory_display: String,
    pub created_at_str: String,
}

#[derive(Debug, Deserialize)]
pub struct QueryParams {
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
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

pub async fn list(
    State(state): State<AppState>,
    auth: WebAuth,
    Path(slug): Path<String>,
    Query(query): Query<QueryParams>,
) -> Result<Html<String>, Response> {
    let problem = match db::find_problem_by_slug(&state.pool, &slug).await {
        Ok(Some(problem)) => problem,
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                Html("<h1>404 — Không tìm thấy problem</h1>"),
            )
                .into_response());
        }
        Err(error) => {
            tracing::error!("find_problem_by_slug: {error}");
            return Err((StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response());
        }
    };

    if !db::can_access_problem(&problem, Some(auth.id), &auth.role) {
        return Err((
            StatusCode::FORBIDDEN,
            Html("<h1>403 — Không có quyền xem problem này</h1>"),
        )
            .into_response());
    }

    let can_view_others = auth.role == "admin"
        || problem.owner_id == Some(auth.id)
        || problem.visibility == "public";

    let filter = query
        .filter
        .as_deref()
        .filter(|value| *value == "all" || *value == "mine")
        .unwrap_or(if can_view_others { "all" } else { "mine" });
    let effective_filter = if filter == "all" && !can_view_others {
        "mine"
    } else {
        filter
    };
    let only_user = (effective_filter == "mine").then_some(auth.id);

    let page = query
        .page
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let total = db::count_problem_submissions(&state.pool, problem.id, only_user)
        .await
        .map_err(|error| {
            tracing::error!("count_problem_submissions: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
        })?;
    let total_pages = ((total + PER_PAGE - 1) / PER_PAGE).max(1);
    let page = page.min(total_pages);
    let offset = (page - 1) * PER_PAGE;

    let rows = db::list_problem_submissions(
        &state.pool,
        problem.id,
        only_user,
        PER_PAGE,
        offset,
    )
    .await
    .map_err(|error| {
        tracing::error!("list_problem_submissions: {error}");
        (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
    })?;

    let items = rows
        .into_iter()
        .map(|row| Row {
            id: row.id,
            username: row.username,
            is_self: row.user_id == auth.id,
            language: row.language,
            verdict_display: row.verdict.clone().unwrap_or_else(|| "Pending".into()),
            verdict_class: verdict_class(row.verdict.as_deref()),
            time_display: row
                .time_sec
                .map(|time| format!("{time:.3}s"))
                .unwrap_or_else(|| "—".into()),
            memory_display: row
                .memory_kb
                .map(|memory| format!("{memory}KB"))
                .unwrap_or_else(|| "—".into()),
            created_at_str: row.created_at.format("%Y-%m-%d %H:%M:%S").to_string(),
        })
        .collect();

    let template = ProblemSubmissionsTemplate {
        current_user: crate::web::extractor::UserLite {
            id: auth.id,
            username: auth.username,
            role: auth.role,
        },
        slug: problem.slug,
        title: problem.title,
        filter: effective_filter.to_string(),
        show_all_tab: can_view_others,
        items,
        total,
        page,
        total_pages,
        has_prev: page > 1,
        has_next: page < total_pages,
    };

    Ok(Html(template.render().unwrap_or_default()))
}
