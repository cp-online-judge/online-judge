//! src/web/auth.rs — handler các trang HTML: register, login, logout,
//! verify email, resend verification.

use std::net::SocketAddr;

use askama::Template;
use axum::extract::{ConnectInfo, Form, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::Deserialize;
use crate::api::AppState;
use crate::auth::{decode_token, encode_token, hash_password, verify_password};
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
    pub hcaptcha_site_key: String,
    pub error: Option<String>,
    pub registered: bool,
}

#[derive(Template)]
#[template(path = "verify_email_pending.html")]
pub struct VerifyPendingTemplate {
    pub email: String,
}

#[derive(Template)]
#[template(path = "verify_email_result.html")]
pub struct VerifyResultTemplate {
    pub success: bool,
    pub title: String,
    pub message: String,
    pub show_login_link: bool,
    pub show_resend: bool,
    pub resend_email: String,
}

#[derive(Template)]
#[template(path = "resend_pending.html")]
pub struct ResendPendingTemplate {
    pub email: String,
}

// ============================================================
// Forms / Queries
// ============================================================

#[derive(Debug, Deserialize)]
pub struct RegisterForm {
    pub username: String,
    pub email: String,
    pub password: String,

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

#[derive(Debug, Deserialize)]
pub struct VerifyEmailQuery {
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ResendForm {
    pub email: String,
}

// ============================================================
// Helpers
// ============================================================

fn chain_to_strings(
    chain: &[crate::config::CaptchaProvider],
) -> Vec<String> {
    chain
        .iter()
        .map(|p| format!("{p:?}").to_lowercase())
        .collect()
}

fn pick_captcha_token<'a>(
    cf: Option<&'a str>,
    gr: Option<&'a str>,
    hc: Option<&'a str>,
) -> Option<&'a str> {
    cf.or(gr).or(hc)
}

fn verify_result(
    success: bool,
    title: &str,
    message: &str,
    email: &str,
    show_resend: bool,
) -> Html<String> {
    let tmpl = VerifyResultTemplate {
        success,
        title: title.to_string(),
        message: message.to_string(),
        show_login_link: success,
        show_resend,
        resend_email: email.to_string(),
    };
    Html(tmpl.render().unwrap_or_default())
}

fn register_error_page(state: &AppState, msg: &str) -> Response {
    let tmpl = RegisterTemplate {
        captcha_chain: chain_to_strings(state.security.captcha_chain_for("register")),
        turnstile_site_key: state
            .security
            .turnstile_site_key
            .clone()
            .unwrap_or_default(),
        recaptcha_site_key: state
            .security
            .recaptcha_site_key
            .clone()
            .unwrap_or_default(),
        hcaptcha_site_key: state
            .security
            .hcaptcha_site_key
            .clone()
            .unwrap_or_default(),
        error: Some(msg.to_string()),
    };
    (StatusCode::BAD_REQUEST, Html(tmpl.render().unwrap_or_default())).into_response()
}

fn login_error_page(state: &AppState, msg: &str) -> Response {
    let tmpl = LoginTemplate {
        captcha_chain: chain_to_strings(state.security.captcha_chain_for("login")),
        turnstile_site_key: state
            .security
            .turnstile_site_key
            .clone()
            .unwrap_or_default(),
        recaptcha_site_key: state
            .security
            .recaptcha_site_key
            .clone()
            .unwrap_or_default(),
        hcaptcha_site_key: state
            .security
            .hcaptcha_site_key
            .clone()
            .unwrap_or_default(),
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
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if !state.email.is_enabled() {
        tracing::debug!("mail tắt — bỏ qua send_verification_email cho {email}");
        return Ok(());
    }

    let token = encode_token(
        &state.jwt_secret,
        user_id,
        username,
        "email-verify",
        1, // 1 ngày
    )?;

    let base_url = std::env::var("BASE_URL")
        .unwrap_or_else(|_| "http://localhost:8080".into());
    let link = format!("{base_url}/verify-email?token={token}");

    state.email.send_verification(email, username, &link).await
}

// ============================================================
// GET /register
// ============================================================

pub async fn register_page(State(state): State<AppState>) -> Html<String> {
    let tmpl = RegisterTemplate {
        captcha_chain: chain_to_strings(state.security.captcha_chain_for("register")),
        turnstile_site_key: state
            .security
            .turnstile_site_key
            .clone()
            .unwrap_or_default(),
        recaptcha_site_key: state
            .security
            .recaptcha_site_key
            .clone()
            .unwrap_or_default(),
        hcaptcha_site_key: state
            .security
            .hcaptcha_site_key
            .clone()
            .unwrap_or_default(),
        error: None,
    };
    Html(tmpl.render().unwrap_or_default())
}

// ============================================================
// POST /register
// ============================================================

pub async fn register(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(form): Form<RegisterForm>,
) -> Response {
    // ----- 1. Captcha -----
    let token = pick_captcha_token(
        form.cf_turnstile_response.as_deref(),
        form.g_recaptcha_response.as_deref(),
        form.h_captcha_response.as_deref(),
    );
    if let Err(e) = state
        .captcha
        .verify_chain("register", token, Some(addr.ip()))
        .await
    {
        tracing::warn!("captcha fail register from {addr}: {e}");
        return register_error_page(&state, "Captcha verification failed");
    }

    // ----- 2. Validate -----
    let username = form.username.trim().to_string();
    let email = form.email.trim().to_lowercase();

    if username.len() < 3 {
        return register_error_page(&state, "Username phải ≥3 ký tự");
    }
    if !username.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return register_error_page(&state, "Username chỉ chứa a-z, 0-9, _");
    }
    if !email.contains('@') || email.len() < 5 {
        return register_error_page(&state, "Email không hợp lệ");
    }
    if form.password.len() < 6 {
        return register_error_page(&state, "Password phải ≥6 ký tự");
    }

    // ----- 3. Check trùng username + email (cho phép ghi đè user chưa verify) -----
    let pw_hash = hash_password(&form.password);
    let require_verify = state
        .security
        .policy_for("register")
        .require_email_verification;

    // --- Username ---
    match db::find_user_by_username(&state.pool, &username).await {
        Ok(Some(existing)) => {
            if existing.email_verified {
                return register_error_page(&state, "Username đã tồn tại");
            }
            // Username chưa verify + khác email → vẫn coi như đã tồn tại
            if existing.email != email {
                return register_error_page(&state, "Username đã tồn tại");
            }
            // Cùng username + cùng email + chưa verify → update password + gửi lại verify
            tracing::info!(
                "register: user {} ({}) chưa verify — update password, gửi lại verify",
                existing.username,
                existing.id
            );

            match db::update_unverified_password(&state.pool, existing.id, &pw_hash).await {
                Ok(true) => {}
                Ok(false) => {
                    return register_error_page(&state, "Lỗi hệ thống (race condition)");
                }
                Err(e) => {
                    tracing::error!("update_unverified_password: {e}");
                    return register_error_page(&state, "Lỗi hệ thống");
                }
            }

            if require_verify {
                if let Err(e) = send_verification_email(
                    &state,
                    existing.id,
                    &existing.username,
                    &existing.email,
                )
                .await
                {
                    tracing::error!("resend verify: {e}");
                }
                let tmpl = VerifyPendingTemplate {
                    email: existing.email,
                };
                return Html(tmpl.render().unwrap_or_default()).into_response();
            }

            // Mail tắt → set verified luôn
            let _ = db::set_email_verified(&state.pool, existing.id).await;
            return Redirect::to("/login?registered=1").into_response();
        }
        Ok(None) => {}
        Err(e) => {
            tracing::error!("find_user_by_username: {e}");
            return register_error_page(&state, "Lỗi hệ thống");
        }
    }

    // --- Email ---
    match db::find_user_by_email(&state.pool, &email).await {
        Ok(Some(existing)) => {
            if existing.email_verified {
                return register_error_page(&state, "Email đã được sử dụng");
            }
            // Email chưa verify + username khác → xoá user cũ, tạo user mới
            tracing::info!(
                "register: xoá user chưa verify {} ({}) để tạo mới với cùng email",
                existing.username,
                existing.id
            );
            match db::delete_unverified_user(&state.pool, existing.id).await {
                Ok(true) => {}
                Ok(false) => {
                    return register_error_page(&state, "Lỗi hệ thống (race condition)");
                }
                Err(e) => {
                    tracing::error!("delete_unverified_user: {e}");
                    return register_error_page(&state, "Lỗi hệ thống");
                }
            }
        }
        Ok(None) => {}
        Err(e) => {
            tracing::error!("find_user_by_email: {e}");
            return register_error_page(&state, "Lỗi hệ thống");
        }
    }

    // ----- 4. Insert -----
    let email_verified = !require_verify;

    let user_id = match db::create_user_full(
        &state.pool,
        &username,
        &email,
        &pw_hash,
        "user",
        email_verified,
    )
    .await
    {
        Ok(id) => id,
        Err(e) => {
            // Defense-in-depth: bắt unique_violation khi race condition
            if let Some(db_err) = e.as_database_error() {
                let code = db_err.code().map(|c| c.into_owned()).unwrap_or_default();
                if code == "23505" {
                    let constraint = db_err.constraint().unwrap_or("");
                    return register_error_page(
                        &state,
                        if constraint.contains("email") {
                            "Email đã được sử dụng"
                        } else {
                            "Username đã tồn tại"
                        },
                    );
                }
            }
            tracing::error!("create_user: {e}");
            return register_error_page(&state, "Lỗi hệ thống");
        }
    };

    // ----- 5. Email verification (nếu policy yêu cầu) -----
    if require_verify {
        if let Err(e) =
            send_verification_email(&state, user_id, &username, &email).await
        {
            // Không rollback — user có thể yêu cầu resend
            tracing::error!("send_verification_email: {e}");
        } else {
            tracing::info!(
                "register: user {username} ({user_id}) — đã gửi email verify tới {email}"
            );
        }

        let tmpl = VerifyPendingTemplate { email };
        return Html(tmpl.render().unwrap_or_default()).into_response();
    }

    tracing::info!("register: user {username} ({user_id}) — auto-verified");
    Redirect::to("/login?registered=1").into_response()
}

// ============================================================
// GET /login
// ============================================================

pub async fn login_page(
    State(state): State<AppState>,
    Query(q): Query<LoginQuery>,
) -> Html<String> {
    let tmpl = LoginTemplate {
        captcha_chain: chain_to_strings(state.security.captcha_chain_for("login")),
        turnstile_site_key: state
            .security
            .turnstile_site_key
            .clone()
            .unwrap_or_default(),
        recaptcha_site_key: state
            .security
            .recaptcha_site_key
            .clone()
            .unwrap_or_default(),
        hcaptcha_site_key: state
            .security
            .hcaptcha_site_key
            .clone()
            .unwrap_or_default(),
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
    // ----- 1. Captcha -----
    let token = pick_captcha_token(
        form.cf_turnstile_response.as_deref(),
        form.g_recaptcha_response.as_deref(),
        form.h_captcha_response.as_deref(),
    );
    if let Err(e) = state
        .captcha
        .verify_chain("login", token, Some(addr.ip()))
        .await
    {
        tracing::warn!("captcha fail login from {addr}: {e}");
        return login_error_page(&state, "Captcha verification failed");
    }

    // ----- 2. Tìm user -----
    let user = match db::find_user_by_username(&state.pool, form.username.trim()).await {
        Ok(Some(u)) => u,
        Ok(None) => {
            return login_error_page(&state, "Username hoặc password sai")
        }
        Err(e) => {
            tracing::error!("find_user_by_username: {e}");
            return login_error_page(&state, "Lỗi hệ thống");
        }
    };

    // ----- 3. Verify password -----
    if !verify_password(&form.password, &user.password_hash) {
        return login_error_page(&state, "Username hoặc password sai");
    }

    // ----- 4. Email verified (nếu policy yêu cầu) -----
    if state.security.policy_for("login").require_email_verification
        && !user.email_verified
    {
        return login_error_page(
            &state,
            "Email chưa được xác thực. Kiểm tra hộp thư hoặc vào /resend-verification.",
        );
    }

    // ----- 5. Generate JWT -----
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
            return login_error_page(&state, "Lỗi hệ thống");
        }
    };

    let cookie = format!(
        "token={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        state.jwt_expiry_days * 86400
    );

    tracing::info!("login: user {} ({})", user.username, user.id);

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
// GET /verify-email?token=...
// ============================================================

pub async fn verify_email(
    State(state): State<AppState>,
    Query(q): Query<VerifyEmailQuery>,
) -> Html<String> {
    // ----- 1. Thiếu token -----
    let Some(token) = q.token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return verify_result(
            false,
            "Thiếu token",
            "Link xác thực không hợp lệ.",
            "",
            false,
        );
    };

    // ----- 2. Decode -----
    let claims = match decode_token(&state.jwt_secret, token) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("verify_email: decode fail: {e}");
            return verify_result(
                false,
                "Token không hợp lệ",
                "Link đã hết hạn hoặc bị chỉnh sửa. Vui lòng yêu cầu gửi lại email.",
                "",
                true,
            );
        }
    };

    // ----- 3. Scope check -----
    if claims.role != "email-verify" {
        return verify_result(
            false,
            "Token sai loại",
            "Đây không phải token xác thực email.",
            "",
            false,
        );
    }

    // ----- 4. Tìm user -----
    let user = match db::find_user_by_id(&state.pool, claims.sub).await {
        Ok(Some(u)) => u,
        Ok(None) => {
            return verify_result(
                false,
                "Tài khoản không tồn tại",
                "User có thể đã bị xoá.",
                "",
                false,
            );
        }
        Err(e) => {
            tracing::error!("verify_email: find_user_by_id: {e}");
            return verify_result(
                false,
                "Lỗi hệ thống",
                "Không thể xác thực. Vui lòng thử lại sau.",
                "",
                false,
            );
        }
    };

    // ----- 5. Đã verify rồi -----
    if user.email_verified {
        return verify_result(
            true,
            "Email đã xác thực",
            "Tài khoản đã được xác thực trước đó. Bạn có thể đăng nhập.",
            &user.email,
            false,
        );
    }

    // ----- 6. Update -----
    match db::set_email_verified(&state.pool, user.id).await {
        Ok(_) => {
            tracing::info!(
                "verify_email: user {} ({}) verified",
                user.username,
                user.id
            );
            verify_result(
                true,
                "Xác thực thành công",
                "Email đã được xác thực. Bạn có thể đăng nhập.",
                &user.email,
                false,
            )
        }
        Err(e) => {
            tracing::error!("verify_email: set_email_verified: {e}");
            verify_result(
                false,
                "Lỗi hệ thống",
                "Không thể cập nhật trạng thái. Vui lòng thử lại sau.",
                &user.email,
                true,
            )
        }
    }
}

// ============================================================
// GET + POST /resend-verification
// ============================================================

pub async fn resend_page() -> Html<String> {
    let tmpl = ResendPendingTemplate {
        email: String::new(),
    };
    Html(tmpl.render().unwrap_or_default())
}

pub async fn resend_verification(
    State(state): State<AppState>,
    Form(form): Form<ResendForm>,
) -> Html<String> {
    let email = form.email.trim().to_lowercase();

    // Chỉ gửi nếu user tồn tại + chưa verify.
    // Im lặng nếu không tìm thấy — tránh user enumeration.
    if !email.is_empty() {
        match db::find_user_by_email(&state.pool, &email).await {
            Ok(Some(user)) if !user.email_verified => {
                if let Err(e) =
                    send_verification_email(&state, user.id, &user.username, &user.email)
                        .await
                {
                    tracing::error!("resend_verification: {e}");
                } else {
                    tracing::info!("resend_verification: sent to {}", user.email);
                }
            }
            Ok(_) => {}
            Err(e) => tracing::error!("resend_verification: db: {e}"),
        }
    }

    let tmpl = ResendPendingTemplate { email };
    Html(tmpl.render().unwrap_or_default())
}