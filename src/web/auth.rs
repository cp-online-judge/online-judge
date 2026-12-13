//! src/web/auth.rs — handler cho các trang HTML (form login/register).
//!
//! Khác với src/api/auth_handler.rs (JSON API cho SPA/mobile),
//! module này render template Askama và dùng form-encoded.

use std::net::SocketAddr;

use askama::Template;
use axum::extract::{ConnectInfo, Form, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::api::AppState;
use crate::auth::{encode_token, hash_password, verify_password};
use crate::db;

// ============================================================
// Templates
// ============================================================

#[derive(Template)]
#[template(path = "register.html")]
pub struct RegisterTemplate {
    pub captcha_chain: Vec<String>,
    pub turnstile_site_key: String,
    pub recaptcha_site_key: String,
    pub hcaptcha_site_key: String,  
    pub error: Option<String>,
}

#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginTemplate {
    pub captcha_chain: Vec<String>,
    pub turnstile_site_key: String,
    pub recaptcha_site_key: String,
    pub error: Option<String>,
    pub registered: bool,               // ?registered=1 sau khi register thành công
}

#[derive(Template)]
#[template(path = "verify_email_pending.html")]
pub struct VerifyPendingTemplate {
    pub email: String,
}

// ============================================================
// Form structs
// ============================================================

#[derive(Debug, Deserialize)]
pub struct RegisterForm {
    pub username: String,
    pub email: String,
    pub password: String,

    // Captcha tokens — tên field khớp với HTML widget
    #[serde(default, rename = "cf-turnstile-response")]
    pub cf_turnstile_response: Option<String>,
    #[serde(default, rename = "g-recaptcha-response")]
    pub g_recaptcha_response: Option<String>,
    #[serde(default, rename = "h-captcha-response")]
    pub h_captcha_response: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
    #[serde(default, rename = "cf-turnstile-response")]
    pub cf_turnstile_response: Option<String>,
    #[serde(default, rename = "g-recaptcha-response")]
    pub g_recaptcha_response: Option<String>,
    #[serde(default, rename = "h-captcha-response")]
    pub h_captcha_response: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginQuery {
    #[serde(default)]
    pub registered: Option<String>,
}

// ============================================================
// GET /register — render form
// ============================================================

pub async fn register_page(State(state): State<AppState>) -> Html<String> {
    let chain = state
        .security
        .captcha_chain_for("register")
        .iter()
        .map(|p| format!("{p:?}").to_lowercase())
        .collect();

    let tmpl = RegisterTemplate {
        captcha_chain: chain,
        turnstile_site_key: state.security.turnstile_site_key.clone().unwrap_or_default(),
        recaptcha_site_key: state.security.recaptcha_site_key.clone().unwrap_or_default(),
        hcaptcha_site_key: state.security.hcaptcha_site_key.clone().unwrap_or_default(),  
        error: None,
    };
    Html(tmpl.render().unwrap_or_else(|e| format!("template error: {e}")))
}

// ============================================================
// POST /register — xử lý form
// ============================================================

pub async fn register(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<RegisterForm>,
) -> Response {
    // ----- 1. Verify captcha theo chain -----
    let token = form
        .cf_turnstile_response
        .as_deref()
        .or(form.g_recaptcha_response.as_deref())
        .or(form.h_captcha_response.as_deref());

    if let Err(e) = state
        .captcha
        .verify_chain("register", token, Some(addr.ip()))
        .await
    {
        tracing::warn!("captcha fail register from {addr}: {e}");
        return render_register_error(&state, "Captcha verification failed");
    }

    // ----- 2. Validate input -----
    if form.username.trim().len() < 3 {
        return render_register_error(&state, "Username phải ≥3 ký tự");
    }
    if !form.username.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return render_register_error(&state, "Username chỉ chứa a-z, 0-9, _");
    }
    if !form.email.contains('@') {
        return render_register_error(&state, "Email không hợp lệ");
    }
    if form.password.len() < 6 {
        return render_register_error(&state, "Password phải ≥6 ký tự");
    }

    // ----- 3. Check trùng -----
    match db::find_user_by_username(&state.pool, &form.username).await {
        Ok(Some(_)) => return render_register_error(&state, "Username đã tồn tại"),
        Ok(None) => {}
        Err(e) => {
            tracing::error!("db error: {e}");
            return render_register_error(&state, "Lỗi hệ thống");
        }
    }

    // ----- 4. Hash + insert -----
    let pw_hash = hash_password(&form.password);
    let require_verify = state
        .security
        .policy_for("register")
        .require_email_verification;

    let email_verified = !require_verify;
    let user_id = match db::create_user_full(
        &state.pool,
        &form.username,
        &form.email,
        &pw_hash,
        "user",
        email_verified,
    )
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::error!("create_user: {e}");
            return render_register_error(&state, "Lỗi hệ thống");
        }
    };

    // ----- 5. Email verification (nếu policy yêu cầu) -----
    if require_verify {
        if let Err(e) = send_verification_email(&state, user_id, &form.username, &form.email).await {
            tracing::error!("send verification: {e}");
            // Không rollback user — có thể cho user "resend email"
        }
        tracing::info!("register: user {} ({}) — cần verify email", form.username, user_id);
        let tmpl = VerifyPendingTemplate { email: form.email };
        return Html(tmpl.render().unwrap_or_default()).into_response();
    }

    tracing::info!("register: user {} ({})", form.username, user_id);
    Redirect::to("/login?registered=1").into_response()
}

// ============================================================
// GET /login
// ============================================================

pub async fn login_page(
    State(state): State<AppState>,
    Query(q): Query<LoginQuery>,
) -> Html<String> {
    let chain = state
        .security
        .captcha_chain_for("login")
        .iter()
        .map(|p| format!("{p:?}").to_lowercase())
        .collect();

    let tmpl = LoginTemplate {
        captcha_chain: chain,
        turnstile_site_key: state.security.turnstile_site_key.clone().unwrap_or_default(),
        recaptcha_site_key: state.security.recaptcha_site_key.clone().unwrap_or_default(),
        error: None,
        registered: q.registered.is_some(),
    };
    Html(tmpl.render().unwrap_or_default())
}

// ============================================================
// POST /login
// ============================================================

pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<LoginForm>,
) -> Response {
    // Verify captcha theo chain
    let token = form
        .cf_turnstile_response
        .as_deref()
        .or(form.g_recaptcha_response.as_deref())
        .or(form.h_captcha_response.as_deref());

    if let Err(e) = state
        .captcha
        .verify_chain("login", token, Some(addr.ip()))
        .await
    {
        tracing::warn!("captcha fail login from {addr}: {e}");
        return render_login_error(&state, "Captcha verification failed");
    }

    let user = match db::find_user_by_username(&state.pool, &form.username).await {
        Ok(Some(u)) => u,
        Ok(None) => return render_login_error(&state, "Username hoặc password sai"),
        Err(e) => {
            tracing::error!("db error: {e}");
            return render_login_error(&state, "Lỗi hệ thống");
        }
    };

    if !verify_password(&form.password, &user.password_hash) {
        return render_login_error(&state, "Username hoặc password sai");
    }

    // Nếu require_email_verification → check
    if state.security.policy_for("login").require_email_verification && !user.email_verified
    {
        return render_login_error(&state, "Email chưa được xác thực. Kiểm tra hộp thư.");
    }

    let token = match encode_token(
        &state.jwt_secret,
        user.id,
        &user.username,
        &user.role,
        state.jwt_expiry_days,
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("encode JWT: {e}");
            return render_login_error(&state, "Lỗi hệ thống");
        }
    };

    // Set JWT vào HttpOnly cookie (an toàn hơn localStorage)
    let cookie = format!(
        "token={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        state.jwt_expiry_days * 86400
    );

    (
        StatusCode::SEE_OTHER,
        [(axum::http::header::SET_COOKIE, cookie)],
        [(axum::http::header::LOCATION, "/")],
    )
        .into_response()
}

// ============================================================
// GET /logout
// ============================================================

pub async fn logout() -> Response {
    let cookie = "token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0";
    (
        StatusCode::SEE_OTHER,
        [(axum::http::header::SET_COOKIE, cookie)],
        [(axum::http::header::LOCATION, "/login")],
    )
        .into_response()
}

// ============================================================
// Helpers
// ============================================================

fn render_register_error(state: &AppState, msg: &str) -> Response {
    let chain = state
        .security
        .captcha_chain_for("register")
        .iter()
        .map(|p| format!("{p:?}").to_lowercase())
        .collect();

    let tmpl = RegisterTemplate {
        captcha_chain: chain,
        turnstile_site_key: state.security.turnstile_site_key.clone().unwrap_or_default(),
        recaptcha_site_key: state.security.recaptcha_site_key.clone().unwrap_or_default(),
        hcaptcha_site_key: state.security.hcaptcha_site_key.clone().unwrap_or_default(),  
        error: Some(msg.to_string()),
    };
    (StatusCode::BAD_REQUEST, Html(tmpl.render().unwrap_or_default())).into_response()
}

fn render_login_error(state: &AppState, msg: &str) -> Response {
    let chain = state
        .security
        .captcha_chain_for("login")
        .iter()
        .map(|p| format!("{p:?}").to_lowercase())
        .collect();

    let tmpl = LoginTemplate {
        captcha_chain: chain,
        turnstile_site_key: state.security.turnstile_site_key.clone().unwrap_or_default(),
        recaptcha_site_key: state.security.recaptcha_site_key.clone().unwrap_or_default(),
        error: Some(msg.to_string()),
        registered: false,
    };
    (StatusCode::BAD_REQUEST, Html(tmpl.render().unwrap_or_default())).into_response()
}

async fn send_verification_email(
    state: &AppState,
    user_id: i64,
    username: &str,
    email: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    // Tạo token xác thực — JWT có scope "email-verify", hạn 24h
    let token = encode_token(
        &state.jwt_secret,
        user_id,
        username,
        "email-verify",     // dùng role field để phân biệt scope
        1,                  // 1 ngày
    )?;

    let base_url = std::env::var("BASE_URL").unwrap_or_else(|_| "http://localhost:8080".into());
    let link = format!("{base_url}/verify-email?token={token}");

    state.email.send_verification(email, username, &link).await?;
    Ok(())
}