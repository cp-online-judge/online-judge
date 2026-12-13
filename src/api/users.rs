//! src/api/users.rs — handler cho /api/users

use axum::extract::State;
use axum::Json;

use crate::api::dto::UserPublic;
use crate::api::error::ApiError;
use crate::api::AppState;
use crate::db;

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<UserPublic>>, ApiError> {
    let users = db::list_users(&state.pool).await?;
    Ok(Json(users.into_iter().map(UserPublic::from).collect()))
}