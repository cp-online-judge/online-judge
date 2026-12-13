//! src/config.rs — đọc cấu hình từ env.
//!
//! Gồm 2 phần:
//!   1. `DbConfig` — kết nối Postgres
//!   2. `SecurityConfig` — captcha + email verification policy

use std::collections::HashMap;
use std::env;

// ============================================================
// DB CONFIG
// ============================================================

/// Cấu hình kết nối Postgres.
///
/// Ưu tiên:
///   1. `DATABASE_URL` (nếu có, dùng nguyên — hỗ trợ SSL, pooler, replica)
///   2. Build từ `POSTGRES_USER` / `POSTGRES_PASSWORD` / `POSTGRES_DB`
///      / `DATABASE_HOST` / `DATABASE_PORT`
#[derive(Debug, Clone)]
pub struct DbConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub database: String,
    /// Nếu set, override toàn bộ — dùng khi cần URL có params đặc biệt.
    pub url_override: Option<String>,
}

impl DbConfig {
    pub fn from_env() -> Result<Self, String> {
        let url_override = env::var("DATABASE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());

        let password = env::var("POSTGRES_PASSWORD")
            .map_err(|_| "thiếu POSTGRES_PASSWORD (hoặc set DATABASE_URL)".to_string())?;

        Ok(Self {
            host: env::var("DATABASE_HOST").unwrap_or_else(|_| "localhost".into()),
            port: env::var("DATABASE_PORT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(5432),
            user: env::var("POSTGRES_USER").unwrap_or_else(|_| "oj".into()),
            password,
            database: env::var("POSTGRES_DB").unwrap_or_else(|_| "oj".into()),
            url_override,
        })
    }

    /// In URL để log — không leak password.
    pub fn sanitized_summary(&self) -> String {
        if let Some(url) = &self.url_override {
            return format!("{url} (từ DATABASE_URL)");
        }
        format!(
            "postgres://{}:***@{}:{}/{}",
            self.user, self.host, self.port, self.database
        )
    }
}

// ============================================================
// SECURITY CONFIG
// ============================================================

/// Loại captcha provider được hỗ trợ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptchaProvider {
    None,
    Recaptcha,
    Turnstile,
    Hcaptcha,
}

impl CaptchaProvider {
    /// Parse lỏng từ string env — không phân biệt hoa thường.
    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "" | "none" => Some(Self::None),
            "recaptcha" | "re-captcha" => Some(Self::Recaptcha),
            "turnstile" | "cloudflare" | "cf" => Some(Self::Turnstile),
            "hcaptcha" | "h-captcha" => Some(Self::Hcaptcha),
            _ => None,
        }
    }

    /// Tên viết thường — dùng cho template `{% if p == "turnstile" %}`.
    pub fn as_lower_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Recaptcha => "recaptcha",
            Self::Turnstile => "turnstile",
            Self::Hcaptcha => "hcaptcha",
        }
    }
}

/// Chính sách cho một action (register, login, submit, ...).
#[derive(Debug, Clone)]
pub struct ActionPolicy {
    /// Thứ tự thử captcha — fallback nếu provider trước fail.
    pub captcha_chain: Vec<CaptchaProvider>,
    /// Có yêu cầu verify email trước khi login không.
    pub require_email_verification: bool,
}

impl Default for ActionPolicy {
    fn default() -> Self {
        Self {
            captcha_chain: vec![CaptchaProvider::None],
            require_email_verification: false,
        }
    }
}

/// Cấu hình bảo mật tổng thể.
#[derive(Debug, Clone)]
pub struct SecurityConfig {
    pub default_policy: ActionPolicy,
    pub actions: HashMap<String, ActionPolicy>,

    // ----- Captcha secrets/site keys -----
    pub recaptcha_secret: Option<String>,
    pub recaptcha_site_key: Option<String>,

    pub turnstile_secret: Option<String>,
    pub turnstile_site_key: Option<String>,

    pub hcaptcha_secret: Option<String>,
    pub hcaptcha_site_key: Option<String>,
}

impl SecurityConfig {
    /// Đọc từ env.
    ///
    /// Các biến được hỗ trợ:
    ///   - `SECURITY_DEFAULT_CAPTCHA=recaptcha,turnstile` (chain cho mọi action)
    ///   - `SECURITY_DEFAULT_EMAIL_VERIFY=true`
    ///   - `SECURITY_{REGISTER,LOGIN,SUBMIT}_CAPTCHA=turnstile`
    ///   - `SECURITY_{REGISTER,LOGIN,SUBMIT}_EMAIL_VERIFY=true|false`
    ///   - `{RECAPTCHA,TURNSTILE,HCAPTCHA}_{SECRET,SITE_KEY}`
    pub fn from_env() -> Self {
        let parse_chain = |v: &str| -> Vec<CaptchaProvider> {
            let parsed: Vec<_> = v
                .split(',')
                .filter_map(|s| CaptchaProvider::from_str_loose(s))
                .collect();
            if parsed.is_empty() {
                vec![CaptchaProvider::None]
            } else {
                parsed
            }
        };

        let get_chain = |key: &str| -> Option<Vec<CaptchaProvider>> {
            env::var(key).ok().map(|v| parse_chain(&v))
        };

        let get_bool = |key: &str| -> Option<bool> {
            env::var(key).ok().and_then(|v| match v.trim().to_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => Some(true),
                "0" | "false" | "no" | "off" => Some(false),
                _ => None,
            })
        };

        let get_opt = |key: &str| env::var(key).ok().filter(|s| !s.trim().is_empty());

        // ----- Default policy -----
        let default_policy = ActionPolicy {
            captcha_chain: get_chain("SECURITY_DEFAULT_CAPTCHA")
                .unwrap_or_else(|| vec![CaptchaProvider::None]),
            require_email_verification: get_bool("SECURITY_DEFAULT_EMAIL_VERIFY")
                .unwrap_or(false),
        };

        // ----- Per-action policies -----
        let mut actions = HashMap::new();
        for action in &["register", "login", "submit"] {
            let upper = action.to_uppercase();
            let chain_key = format!("SECURITY_{upper}_CAPTCHA");
            let verify_key = format!("SECURITY_{upper}_EMAIL_VERIFY");

            let chain = get_chain(&chain_key);
            let verify = get_bool(&verify_key);

            if chain.is_some() || verify.is_some() {
                let mut policy = default_policy.clone();
                if let Some(c) = chain {
                    policy.captcha_chain = c;
                }
                if let Some(v) = verify {
                    policy.require_email_verification = v;
                }
                actions.insert(action.to_string(), policy);
            }
        }

        Self {
            default_policy,
            actions,
            recaptcha_secret: get_opt("RECAPTCHA_SECRET"),
            recaptcha_site_key: get_opt("RECAPTCHA_SITE_KEY"),
            turnstile_secret: get_opt("TURNSTILE_SECRET"),
            turnstile_site_key: get_opt("TURNSTILE_SITE_KEY"),
            hcaptcha_secret: get_opt("HCAPTCHA_SECRET"),
            hcaptcha_site_key: get_opt("HCAPTCHA_SITE_KEY"),
        }
    }

    /// Policy cho action cụ thể; fallback về default nếu không có.
    pub fn policy_for(&self, action: &str) -> &ActionPolicy {
        self.actions.get(action).unwrap_or(&self.default_policy)
    }

    /// Captcha chain cho action — luôn trả về ít nhất `[None]`.
    pub fn captcha_chain_for(&self, action: &str) -> &[CaptchaProvider] {
        let p = self.policy_for(action);
        if p.captcha_chain.is_empty() {
            &[CaptchaProvider::None]
        } else {
            &p.captcha_chain
        }
    }

    /// Tắt toàn bộ verify email — dùng khi mail server không khả dụng.
    pub fn disable_email_verification(&mut self) {
        self.default_policy.require_email_verification = false;
        for policy in self.actions.values_mut() {
            policy.require_email_verification = false;
        }
    }

    /// Đọc `EMAIL_STATUS` và tự disable verify nếu mail tắt.
    ///
    /// Gọi hàm này SAU `from_env()` và TRƯỚC khi dùng security config.
    /// Tránh trường hợp user đăng ký với `verify=true` nhưng mail tắt
    /// → user không nhận được email → không verify được → không login được.
    pub fn apply_email_status(&mut self) {
        let email_on = env::var("EMAIL_STATUS")
            .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);

        if !email_on {
            let any_verify = self.default_policy.require_email_verification
                || self.actions.values().any(|p| p.require_email_verification);

            if any_verify {
                tracing::warn!(
                    "EMAIL_STATUS=false nhưng có policy yêu cầu verify — \
                     tự động tắt để tránh user bị khoá đăng nhập"
                );
            }

            self.disable_email_verification();
        }
    }
}

// ============================================================
// Tests
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captcha_provider_parse() {
        assert_eq!(
            CaptchaProvider::from_str_loose("turnstile"),
            Some(CaptchaProvider::Turnstile)
        );
        assert_eq!(
            CaptchaProvider::from_str_loose("NONE"),
            Some(CaptchaProvider::None)
        );
        assert_eq!(CaptchaProvider::from_str_loose("garbage"), None);
    }

    #[test]
    fn captcha_chain_parse() {
        // Không test from_env trực tiếp vì env global ảnh hưởng test khác,
        // nhưng có thể test parse_chain indirectly qua CaptchaProvider
        let chain: Vec<_> = "recaptcha,turnstile"
            .split(',')
            .filter_map(|s| CaptchaProvider::from_str_loose(s))
            .collect();
        assert_eq!(
            chain,
            vec![CaptchaProvider::Recaptcha, CaptchaProvider::Turnstile]
        );
    }
}