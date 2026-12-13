use std::env;

#[derive(Debug, Clone)]
pub struct DbConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub database: String,
    pub url_override: Option<String>,
}

impl DbConfig {
    pub fn from_env() -> Result<Self, String> {
        let url_override = env::var("DATABASE_URL").ok().filter(|s| !s.trim().is_empty());
        let password = env::var("POSTGRES_PASSWORD")
            .map_err(|_| "thiếu POSTGRES_PASSWORD".to_string())?;
        Ok(Self {
            host: env::var("DATABASE_HOST").unwrap_or_else(|_| "localhost".into()),
            port: env::var("DATABASE_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(5432),
            user: env::var("POSTGRES_USER").unwrap_or_else(|_| "oj".into()),
            password,
            database: env::var("POSTGRES_DB").unwrap_or_else(|_| "oj".into()),
            url_override,
        })
    }

    pub fn sanitized_summary(&self) -> String {
        if let Some(url) = &self.url_override {
            return format!("{url} (từ DATABASE_URL)");
        }
        format!("postgres://{}:***@{}:{}/{}", self.user, self.host, self.port, self.database)
    }
}
// ============================================================
// Security config
// ============================================================

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptchaProvider {
    None,
    Recaptcha,
    Turnstile,
    Hcaptcha,
}

impl CaptchaProvider {
    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "none" | "" => Some(Self::None),
            "recaptcha" => Some(Self::Recaptcha),
            "turnstile" | "cloudflare" => Some(Self::Turnstile),
            "hcaptcha" | "h-captcha" => Some(Self::Hcaptcha),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActionPolicy {
    pub captcha_chain: Vec<CaptchaProvider>,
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

#[derive(Debug, Clone)]
pub struct SecurityConfig {
    pub default_policy: ActionPolicy,
    pub actions: HashMap<String, ActionPolicy>,

    // ----- Secrets -----
    pub recaptcha_secret: Option<String>,
    pub recaptcha_site_key: Option<String>,

    pub turnstile_secret: Option<String>,
    pub turnstile_site_key: Option<String>,

    pub hcaptcha_secret: Option<String>,
    pub hcaptcha_site_key: Option<String>,
}

impl SecurityConfig {
    /// Đọc từ env với format:
    ///
    ///   SECURITY_DEFAULT_CAPTCHA=recaptcha,turnstile
    ///   SECURITY_REGISTER_CAPTCHA=recaptcha,turnstile
    ///   SECURITY_REGISTER_EMAIL_VERIFY=true
    ///   SECURITY_LOGIN_CAPTCHA=turnstile
    ///   SECURITY_SUBMIT_CAPTCHA=none
    pub fn from_env() -> Self {
        let parse_chain = |v: &str| -> Vec<CaptchaProvider> {
            v.split(',')
                .filter_map(|s| CaptchaProvider::from_str_loose(s.trim()))
                .collect()
        };

        let get_chain = |key: &str| -> Option<Vec<CaptchaProvider>> {
            std::env::var(key).ok().map(|v| parse_chain(&v))
        };

        let get_bool = |key: &str| -> Option<bool> {
            std::env::var(key)
                .ok()
                .and_then(|v| match v.to_lowercase().as_str() {
                    "1" | "true" | "yes" => Some(true),
                    "0" | "false" | "no" => Some(false),
                    _ => None,
                })
        };

        let default_policy = ActionPolicy {
            captcha_chain: get_chain("SECURITY_DEFAULT_CAPTCHA")
                .unwrap_or_else(|| vec![CaptchaProvider::None]),
            require_email_verification: get_bool("SECURITY_DEFAULT_EMAIL_VERIFY")
                .unwrap_or(false),
        };

        let mut actions = HashMap::new();
        for action in &["register", "login", "submit"] {
            let key = format!("SECURITY_{}_CAPTCHA", action.to_uppercase());
            let verify_key = format!("SECURITY_{}_EMAIL_VERIFY", action.to_uppercase());

            let chain = get_chain(&key);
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

        let get_opt = |key: &str| std::env::var(key).ok().filter(|s| !s.is_empty());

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

    pub fn policy_for(&self, action: &str) -> &ActionPolicy {
        self.actions.get(action).unwrap_or(&self.default_policy)
    }

    pub fn captcha_chain_for(&self, action: &str) -> &[CaptchaProvider] {
        let p = self.policy_for(action);
        if p.captcha_chain.is_empty() {
            &[CaptchaProvider::None]
        } else {
            &p.captcha_chain
        }
    }
}