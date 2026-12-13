//! src/api/problems.rs — handler cho /api/problems

use axum::extract::{Path, State};
use axum::Json;

use crate::api::dto::{ProblemDetail, ProblemSummary};
use crate::api::error::ApiError;
use crate::api::AppState;
use crate::db;

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<ProblemSummary>>, ApiError> {
    let problems = db::list_problems(&state.pool).await?;
    Ok(Json(problems.into_iter().map(ProblemSummary::from).collect()))
}

pub async fn get_by_slug(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<ProblemDetail>, ApiError> {
    let problem = db::find_problem_by_slug(&state.pool, &slug)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("problem '{slug}' không tồn tại")))?;
    Ok(Json(ProblemDetail::from(problem)))
}