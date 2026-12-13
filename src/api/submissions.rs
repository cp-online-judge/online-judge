//! src/api/submissions.rs — handler cho /api/submissions

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::dto::{SubmissionDetail, SubmissionSummary};
use crate::api::error::ApiError;
use crate::api::AppState;
use crate::auth::AuthUser;
use crate::db;

// ============================================================
// GET /api/submissions?limit=20
// ============================================================

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default = "default_limit")]
    pub limit: i64,
}

fn default_limit() -> i64 {
    20
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<SubmissionSummary>>, ApiError> {
    let limit = q.limit.clamp(1, 100);
    let subs = db::list_submissions(&state.pool, limit).await?;
    Ok(Json(
        subs.into_iter().map(SubmissionSummary::from).collect(),
    ))
}

// ============================================================
// GET /api/submissions/:id
// ============================================================

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<SubmissionDetail>, ApiError> {
    let sub = db::find_submission_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("submission {id} không tồn tại")))?;
    Ok(Json(SubmissionDetail::from(sub)))
}

// ============================================================
// POST /api/submissions
// ============================================================

#[derive(Deserialize)]
pub struct CreateBody {
    pub problem_slug: String,
    pub language: String,
    pub source_code: String,
}

#[derive(Serialize)]
pub struct CreateResponse {
    pub id: i64,
    pub verdict: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<CreateBody>,
) -> Result<(StatusCode, Json<CreateResponse>), ApiError> {
    // Validate language
    let lang = body.language.to_lowercase();
    if !matches!(
        lang.as_str(),
        "cpp" | "c++" | "cxx" | "c" | "rust" | "rs" | "python" | "py"
    ) {
        return Err(ApiError::BadRequest(format!(
            "language không hỗ trợ: '{}'",
            body.language
        )));
    }

    // Validate source
    if body.source_code.trim().is_empty() {
        return Err(ApiError::BadRequest("source_code rỗng".into()));
    }
    if body.source_code.len() > 256 * 1024 {
        return Err(ApiError::BadRequest("source_code quá dài (>256KB)".into()));
    }

    // Check problem tồn tại
    let problem = db::find_problem_by_slug(&state.pool, &body.problem_slug)
        .await?
        .ok_or_else(|| {
            ApiError::NotFound(format!("problem '{}' không tồn tại", body.problem_slug))
        })?;

    // Insert — worker sẽ tự chấm
    let sub_id = db::create_submission(
        &state.pool,
        auth.id,
        problem.id,
        &lang,
        &body.source_code,
    )
    .await?;

    tracing::info!(
        "submit: user={} problem={} lang={} → submission {}",
        auth.username,
        body.problem_slug,
        lang,
        sub_id
    );

    Ok((
        StatusCode::CREATED,
        Json(CreateResponse {
            id: sub_id,
            verdict: None,
        }),
    ))
}