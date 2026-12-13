// src/config/security.rs
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptchaProvider {
    None,
    Recaptcha,
    Turnstile,
    Hcaptcha,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ActionPolicy {
    /// Danh sách các phương thức captcha sẽ thử theo thứ tự.
    /// Ví dụ: ["recaptcha", "turnstile"] nghĩa là thử reCAPTCHA trước,
    /// nếu thất bại (hết quota, lỗi mạng) thì thử Turnstile.
    /// Mảng rỗng hoặc ["none"] nghĩa là không yêu cầu captcha.
    #[serde(default)]
    pub captcha_chain: Vec<CaptchaProvider>,

    /// Có yêu cầu xác thực email không (chỉ áp dụng cho register).
    #[serde(default)]
    pub require_email_verification: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SecurityConfig {
    /// Chính sách mặc định nếu action không được khai báo.
    pub default_policy: ActionPolicy,

    /// Chính sách cho từng action cụ thể.
    /// Key là tên action, ví dụ: "register", "login", "submit".
    pub actions: HashMap<String, ActionPolicy>,

    // --- Cấu hình cho từng provider ---
    pub recaptcha_secret: Option<String>,
    pub turnstile_secret: Option<String>,
    pub hcaptcha_secret: Option<String>,
}

impl SecurityConfig {
    pub fn policy_for(&self, action: &str) -> &ActionPolicy {
        self.actions.get(action).unwrap_or(&self.default_policy)
    }

    pub fn captcha_chain_for(&self, action: &str) -> &[CaptchaProvider] {
        let policy = self.policy_for(action);
        if policy.captcha_chain.is_empty() {
            &[CaptchaProvider::None]
        } else {
            &policy.captcha_chain
        }
    }
}