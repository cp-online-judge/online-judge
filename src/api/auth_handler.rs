//! src/api/auth_handler.rs — register, login, me.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::dto::UserPublic;
use crate::api::error::ApiError;
use crate::api::AppState;
use crate::auth::{encode_token, hash_password, verify_password, AuthUser};
use crate::db;

// ============================================================
// Register
// ============================================================

#[derive(Deserialize)]
pub struct RegisterBody {
    pub username: String,
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct RegisterResponse {
    pub id: i64,
    pub username: String,
    pub email: String,
}

pub async fn register(
    State(state): State<AppState>,
    Json(body): Json<RegisterBody>,
) -> Result<(StatusCode, Json<RegisterResponse>), ApiError> {
    // Validate cơ bản
    if body.username.trim().len() < 3 {
        return Err(ApiError::BadRequest("username phải ≥3 ký tự".into()));
    }
    if !body.username.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err(ApiError::BadRequest(
            "username chỉ chứa a-z, 0-9, _".into(),
        ));
    }
    if !body.email.contains('@') {
        return Err(ApiError::BadRequest("email không hợp lệ".into()));
    }
    if body.password.len() < 6 {
        return Err(ApiError::BadRequest("password phải ≥6 ký tự".into()));
    }

    // Check trùng
    if db::find_user_by_username(&state.pool, &body.username)
        .await?
        .is_some()
    {
        return Err(ApiError::BadRequest("username đã tồn tại".into()));
    }

    // Hash + insert
    let pw_hash = hash_password(&body.password);
    let user_id = db::create_user(
        &state.pool,
        &body.username,
        &body.email,
        &pw_hash,
        "user",
    )
    .await?;

    tracing::info!("register: user {} ({})", body.username, user_id);

    Ok((
        StatusCode::CREATED,
        Json(RegisterResponse {
            id: user_id,
            username: body.username,
            email: body.email,
        }),
    ))
}

// ============================================================
// Login
// ============================================================

#[derive(Deserialize)]
pub struct LoginBody {
    pub username: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub user: UserPublic,
}

pub async fn login(
    State(state): State<AppState>,
    Json(body): Json<LoginBody>,
) -> Result<Json<LoginResponse>, ApiError> {
    let user = db::find_user_by_username(&state.pool, &body.username)
        .await?
        .ok_or_else(|| ApiError::BadRequest("username hoặc password sai".into()))?;

    if !verify_password(&body.password, &user.password_hash) {
        return Err(ApiError::BadRequest("username hoặc password sai".into()));
    }

    let token = encode_token(
        &state.jwt_secret,
        user.id,
        &user.username,
        &user.role,
        state.jwt_expiry_days,
    )
    .map_err(|e| ApiError::Internal(format!("encode JWT: {e}")))?;

    tracing::info!("login: user {} ({})", user.username, user.id);

    Ok(Json(LoginResponse {
        token,
        user: UserPublic::from(user),
    }))
}

// ============================================================
// Me
// ============================================================

pub async fn me(auth: AuthUser) -> Json<UserPublic> {
    // Chỉ trả thông tin trong JWT — không query DB (nhanh, stateless)
    Json(UserPublic {
        id: auth.id,
        username: auth.username,
        email: "(từ JWT)".into(),
        role: auth.role,
        created_at: chrono::Utc::now(),
    })
}