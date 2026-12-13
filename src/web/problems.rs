//! Public problem index and problem details.

use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::api::AppState;
use crate::db;
use crate::web::extractor::{UserLite, WebAuth, WebAuthOptional};

#[derive(Deserialize)]
pub struct SubmitForm {
    pub language: String,
    pub source_code: String,
}

#[derive(Template)]
#[template(path = "index.html")]
pub struct IndexTemplate {
    pub current_user: Option<UserLite>,
    pub public_problems: Vec<ProblemItem>,
    pub my_problems: Vec<ProblemItem>,
    pub all_problems: Option<Vec<ProblemItem>>,
}

#[derive(Template)]
#[template(path = "problem.html")]
pub struct ProblemTemplate {
    pub current_user: Option<UserLite>,
    pub slug: String,
    pub title: String,
    pub statement: String,
    pub time_limit_ms: i32,
    pub memory_limit_kb: i32,
    pub visibility: String,
    pub is_owner: bool,
    pub can_view_others_submissions: bool,
    pub is_logged_in: bool,
}

pub struct ProblemItem {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub visibility: String,
    pub time_limit_ms: i32,
    pub memory_limit_kb: i32,
    pub ac_count: i64,
    pub total_count: i64,
}

fn to_item(problem: db::ProblemListItem) -> ProblemItem {
    ProblemItem {
        id: problem.id,
        slug: problem.slug,
        title: problem.title,
        visibility: problem.visibility,
        time_limit_ms: problem.time_limit_ms,
        memory_limit_kb: problem.memory_limit_kb,
        ac_count: problem.ac_count,
        total_count: problem.total_count,
    }
}

pub async fn index(
    State(state): State<AppState>,
    auth: WebAuthOptional,
) -> Result<Html<String>, Response> {
    let current_user = auth.as_user_lite();
    let public_problems = db::list_public_problems(&state.pool)
        .await
        .map_err(|error| {
            tracing::error!("list_public_problems: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
        })?
        .into_iter()
        .map(to_item)
        .collect();

    let (my_problems, all_problems) = if let Some(user) = &current_user {
        let owned = db::list_problems_owned_by(&state.pool, user.id)
            .await
            .map_err(|error| {
                tracing::error!("list_problems_owned_by: {error}");
                (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
            })?
            .into_iter()
            .map(to_item)
            .collect();

        let all = if user.role == "admin" {
            Some(
                db::list_all_problems(&state.pool)
                    .await
                    .map_err(|error| {
                        tracing::error!("list_all_problems: {error}");
                        (StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response()
                    })?
                    .into_iter()
                    .map(to_item)
                    .collect(),
            )
        } else {
            None
        };
        (owned, all)
    } else {
        (Vec::new(), None)
    };

    let template = IndexTemplate {
        current_user,
        public_problems,
        my_problems,
        all_problems,
    };
    Ok(Html(template.render().unwrap_or_default()))
}

pub async fn detail(
    State(state): State<AppState>,
    auth: WebAuthOptional,
    Path(slug): Path<String>,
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

    let viewer = auth.as_user_lite();
    let viewer_id = viewer.as_ref().map(|user| user.id);
    let viewer_role = viewer.as_ref().map(|user| user.role.as_str()).unwrap_or("");

    if !db::can_access_problem(&problem, viewer_id, viewer_role) {
        return Err((
            StatusCode::FORBIDDEN,
            Html("<h1>403 — Không có quyền xem problem này</h1>"),
        )
            .into_response());
    }

    let is_owner = viewer_id.is_some_and(|user_id| problem.owner_id == Some(user_id));
    let can_view_others_submissions = viewer_id.is_some()
        && (viewer_role == "admin" || is_owner || problem.visibility == "public");

    let template = ProblemTemplate {
        current_user: viewer.clone(),
        slug: problem.slug,
        title: problem.title,
        statement: problem.statement,
        time_limit_ms: problem.time_limit_ms,
        memory_limit_kb: problem.memory_limit_kb,
        visibility: problem.visibility,
        is_owner,
        can_view_others_submissions,
        is_logged_in: viewer.is_some(),
    };
    Ok(Html(template.render().unwrap_or_default()))
}

pub async fn submit(
    State(state): State<AppState>,
    auth: WebAuth,
    Path(slug): Path<String>,
    Form(form): Form<SubmitForm>,
) -> Result<Redirect, Response> {
    let problem = match db::find_problem_by_slug(&state.pool, &slug).await {
        Ok(Some(problem)) => problem,
        Ok(None) => {
            return Err((StatusCode::NOT_FOUND, "Problem không tồn tại").into_response());
        }
        Err(error) => {
            tracing::error!("find_problem_by_slug for submission: {error}");
            return Err((StatusCode::INTERNAL_SERVER_ERROR, "DB error").into_response());
        }
    };

    if !db::can_access_problem(&problem, Some(auth.id), &auth.role) {
        return Err((
            StatusCode::FORBIDDEN,
            "Không có quyền nộp bài cho problem này",
        )
            .into_response());
    }

    let language = form.language.to_lowercase();
    if !matches!(
        language.as_str(),
        "cpp" | "c++" | "cxx" | "c" | "rust" | "rs" | "python" | "py"
    ) {
        return Err((StatusCode::BAD_REQUEST, "Ngôn ngữ không được hỗ trợ").into_response());
    }
    if form.source_code.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Source code không được để trống").into_response());
    }
    if form.source_code.len() > 256 * 1024 {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "Source code vượt quá 256KB").into_response());
    }

    match db::create_submission(
        &state.pool,
        auth.id,
        problem.id,
        &language,
        &form.source_code,
    )
    .await
    {
        Ok(submission_id) => {
            tracing::info!(
                "web submit: user={} problem={} lang={} submission={}",
                auth.username,
                slug,
                language,
                submission_id
            );
            Ok(Redirect::to(&format!("/submission/{submission_id}")))
        }
        Err(error) => {
            tracing::error!("create submission from web: {error}");
            Err((StatusCode::INTERNAL_SERVER_ERROR, "Lỗi hệ thống").into_response())
        }
    }
}
