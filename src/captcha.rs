//! src/captcha.rs — xác thực captcha theo chain (fallback).

use std::net::IpAddr;

use reqwest::Client;
use serde::Deserialize;

use crate::config::{CaptchaProvider, SecurityConfig};

#[derive(Debug)]
pub enum CaptchaError {
    AllFailed,
    NoSecret,
    Network(String),
}

impl std::fmt::Display for CaptchaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AllFailed => write!(f, "tất cả captcha provider đều thất bại"),
            Self::NoSecret => write!(f, "chưa cấu hình secret cho provider"),
            Self::Network(e) => write!(f, "network error: {e}"),
        }
    }
}

impl std::error::Error for CaptchaError {}

pub struct CaptchaVerifier {
    config: SecurityConfig,
    http: Client,
}

impl CaptchaVerifier {
    pub fn new(config: SecurityConfig) -> Self {
        Self {
            config,
            http: Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .expect("build reqwest client"),
        }
    }

    /// Thử từng provider trong chain cho đến khi có 1 cái pass.
    pub async fn verify_chain(
        &self,
        action: &str,
        token: Option<&str>,
        ip: Option<IpAddr>,
    ) -> Result<(), CaptchaError> {
        let chain = self.config.captcha_chain_for(action);

        for provider in chain {
            match provider {
                CaptchaProvider::None => return Ok(()),
                CaptchaProvider::Turnstile => {
                    let Some(secret) = &self.config.turnstile_secret else {
                        tracing::warn!("captcha: turnstile secret chưa cấu hình");
                        return Err(CaptchaError::NoSecret);
                    };
                    match self.verify_turnstile(secret, token, ip).await {
                        Ok(()) => return Ok(()),
                        Err(e) => {
                            tracing::warn!("captcha: turnstile failed: {e}");
                            continue;
                        }
                    }
                }
                CaptchaProvider::Recaptcha => {
                    if let Some(secret) = &self.config.recaptcha_secret {
                        match self.verify_recaptcha(secret, token, ip).await {
                            Ok(()) => {
                                tracing::debug!("captcha: recaptcha passed");
                                return Ok(());
                            }
                            Err(e) => {
                                tracing::warn!("captcha: recaptcha failed: {e}");
                                continue;
                            }
                        }
                    }
                }
                CaptchaProvider::Hcaptcha => {
                    if let Some(secret) = &self.config.hcaptcha_secret {
                        match self.verify_hcaptcha(secret, token, ip).await {
                            Ok(()) => {
                                tracing::debug!("captcha: hcaptcha passed");
                                return Ok(());
                            }
                            Err(e) => {
                                tracing::warn!("captcha: hcaptcha failed: {e}");
                                continue;
                            }
                        }
                    }
                }
            }
        }
        Err(CaptchaError::AllFailed)
    }

    // ---------------- Providers ----------------

    async fn verify_turnstile(
        &self,
        secret: &str,
        token: Option<&str>,
        ip: Option<IpAddr>,
    ) -> Result<(), CaptchaError> {
        let token = token.ok_or(CaptchaError::AllFailed)?;
        let mut form = vec![("secret", secret.to_string()), ("response", token.to_string())];
        if let Some(ip) = ip {
            form.push(("remoteip", ip.to_string()));
        }
        self.post_verify("https://challenges.cloudflare.com/turnstile/v0/siteverify", form)
            .await
    }

    async fn verify_recaptcha(
        &self,
        secret: &str,
        token: Option<&str>,
        ip: Option<IpAddr>,
    ) -> Result<(), CaptchaError> {
        let token = token.ok_or(CaptchaError::AllFailed)?;
        let mut form = vec![("secret", secret.to_string()), ("response", token.to_string())];
        if let Some(ip) = ip {
            form.push(("remoteip", ip.to_string()));
        }
        self.post_verify("https://www.google.com/recaptcha/api/siteverify", form)
            .await
    }

    async fn verify_hcaptcha(
        &self,
        secret: &str,
        token: Option<&str>,
        ip: Option<IpAddr>,
    ) -> Result<(), CaptchaError> {
        let token = token.ok_or(CaptchaError::AllFailed)?;
        let mut form = vec![("secret", secret.to_string()), ("response", token.to_string())];
        if let Some(ip) = ip {
            form.push(("remoteip", ip.to_string()));
        }
        self.post_verify("https://api.hcaptcha.com/siteverify", form)
            .await
    }

    /// Gọi endpoint siteverify (dùng chung cho cả 3 — cùng format JSON trả về).
    async fn post_verify(
        &self,
        url: &str,
        form: Vec<(&str, String)>,
    ) -> Result<(), CaptchaError> {
        #[derive(Deserialize)]
        struct SiteVerifyResponse {
            success: bool,
            #[serde(default, rename = "error-codes")]
            error_codes: Vec<String>,
        }

        let resp = self
            .http
            .post(url)
            .form(&form)
            .send()
            .await
            .map_err(|e| CaptchaError::Network(e.to_string()))?;

        let body: SiteVerifyResponse = resp
            .json()
            .await
            .map_err(|e| CaptchaError::Network(e.to_string()))?;

        if body.success {
            Ok(())
        } else {
            tracing::debug!("siteverify error codes: {:?}", body.error_codes);
            Err(CaptchaError::AllFailed)
        }
    }
}