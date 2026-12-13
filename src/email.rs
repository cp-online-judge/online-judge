//! src/email.rs — Email router với multi-provider fallback + quota check.
//!
//! Backend hỗ trợ:
//!   - SMTP (Brevo, SMTP2GO) — quota check qua API trước khi gửi
//!   - Resend HTTP API — quota lấy từ response header sau khi gửi

use std::env;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::RwLock;

// ============================================================
// Quota cache
// ============================================================

#[derive(Debug, Clone)]
struct QuotaInfo {
    remaining: Option<u64>,
    fetched_at: Instant,
}

impl QuotaInfo {
    fn is_fresh(&self) -> bool {
        self.fetched_at.elapsed() < Duration::from_secs(300) // 5 phút
    }
}

// ============================================================
// Quota checker (cho SMTP providers)
// ============================================================

enum QuotaChecker {
    Brevo {
        api_key: String,
        client: Client,
        cache: Arc<RwLock<Option<QuotaInfo>>>,
    },
    Smtp2Go {
        api_key: String,
        client: Client,
        cache: Arc<RwLock<Option<QuotaInfo>>>,
    },
}

impl QuotaChecker {
    async fn check(&self) -> Option<u64> {
        match self {
            Self::Brevo { cache, .. } => {
                if let Some(info) = cache.read().await.as_ref().filter(|i| i.is_fresh()) {
                    return info.remaining;
                }
                let remaining = self.fetch_brevo().await;
                *cache.write().await = Some(QuotaInfo {
                    remaining,
                    fetched_at: Instant::now(),
                });
                remaining
            }
            Self::Smtp2Go { cache, .. } => {
                if let Some(info) = cache.read().await.as_ref().filter(|i| i.is_fresh()) {
                    return info.remaining;
                }
                let remaining = self.fetch_smtp2go().await;
                *cache.write().await = Some(QuotaInfo {
                    remaining,
                    fetched_at: Instant::now(),
                });
                remaining
            }
        }
    }

    async fn fetch_brevo(&self) -> Option<u64> {
        let Self::Brevo {
            api_key, client, ..
        } = self
        else {
            return None;
        };

        #[derive(Deserialize)]
        struct PlanItem {
            #[serde(rename = "creditsType")]
            credits_type: String,
            credits: f64,
        }
        #[derive(Deserialize)]
        struct Account {
            plan: Vec<PlanItem>,
        }

        let resp = client
            .get("https://api.brevo.com/v3/account")
            .header("api-key", api_key)
            .header("accept", "application/json")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json::<Account>()
            .await
            .ok()?;

        resp.plan
            .into_iter()
            .find(|p| p.credits_type == "sendLimit")
            .map(|p| p.credits as u64)
    }

    async fn fetch_smtp2go(&self) -> Option<u64> {
        let Self::Smtp2Go {
            api_key, client, ..
        } = self
        else {
            return None;
        };

        #[derive(Deserialize)]
        struct Data {
            cycle_remaining: u64,
        }
        #[derive(Deserialize)]
        struct Resp {
            data: Data,
        }

        let resp = client
            .post("https://api.smtp2go.com/v3/stats/email_cycle")
            .header("X-Smtp2go-Api-Key", api_key)
            .header("Content-Type", "application/json")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json::<Resp>()
            .await
            .ok()?;

        Some(resp.data.cycle_remaining)
    }
}

// ============================================================
// Backend
// ============================================================

enum EmailBackend {
    Smtp(AsyncSmtpTransport<Tokio1Executor>),
    ResendApi { client: Client, api_key: String },
}

struct EmailProvider {
    name: String,
    backend: EmailBackend,
    quota: Option<QuotaChecker>,
}

/// Quota trả về từ Resend API sau khi gửi thành công.
#[derive(Debug, Default)]
struct ResendUsage {
    daily_used: Option<u64>,
    monthly_used: Option<u64>,
}

impl EmailProvider {
    async fn has_quota(&self) -> bool {
        let Some(q) = &self.quota else {
            return true;
        };
        match q.check().await {
            Some(0) => {
                tracing::warn!("[{}] hết quota — bỏ qua provider này", self.name);
                false
            }
            Some(n) => {
                tracing::info!("[{}] còn {} email khả dụng", self.name, n);
                true
            }
            None => {
                tracing::info!("[{}] không check được quota — vẫn thử gửi", self.name);
                true
            }
        }
    }

    async fn send(
        &self,
        from: &str,
        to: &str,
        subject: &str,
        body: &str,
    ) -> Result<Option<ResendUsage>, Box<dyn std::error::Error + Send + Sync>> {
        match &self.backend {
            EmailBackend::Smtp(mailer) => {
                let email = Message::builder()
                    .from(from.parse()?)
                    .to(to.parse()?)
                    .subject(subject)
                    .header(ContentType::TEXT_PLAIN)
                    .body(body.to_string())?;
                mailer.send(email).await?;
                Ok(None)
            }
            EmailBackend::ResendApi { client, api_key } => {
                let resp = client
                    .post("https://api.resend.com/emails")
                    .bearer_auth(api_key)
                    .header("Content-Type", "application/json")
                    .timeout(Duration::from_secs(10))
                    .json(&json!({
                        "from": from,
                        "to": [to],
                        "subject": subject,
                        "text": body,
                    }))
                    .send()
                    .await?;

                let status = resp.status();
                if !status.is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("Resend API {status}: {text}").into());
                }

                let daily_used = resp
                    .headers()
                    .get("x-resend-daily-quota")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                let monthly_used = resp
                    .headers()
                    .get("x-resend-monthly-quota")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());

                Ok(Some(ResendUsage {
                    daily_used,
                    monthly_used,
                }))
            }
        }
    }
}

// ============================================================
// Router
// ============================================================

pub struct EmailRouter {
    providers: Vec<EmailProvider>,
    enabled: bool,
    from: String,
}

impl EmailRouter {
    pub fn from_env() -> Self {
        let from = env::var("EMAIL_FROM")
            .unwrap_or_else(|_| "CP OJ <no-reply@localhost>".into());

        let enabled = env::var("EMAIL_STATUS")
            .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);

        let mut providers = Vec::new();

        if enabled {
            let client = Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .expect("reqwest client");

            // ----- 1. Brevo (SMTP + quota API) -----
            if env_bool("BREVO_SMTP_STATUS", true) {
                if let Some((name, mailer)) = build_smtp(
                    "Brevo",
                    "BREVO_SMTP_HOST",
                    "BREVO_SMTP_PORT",
                    "BREVO_SMTP_USERNAME",
                    "BREVO_SMTP_KEY",
                    587,
                ) {
                    let quota = env::var("BREVO_API_KEY")
                        .ok()
                        .filter(|s| !s.is_empty())
                        .map(|api_key| QuotaChecker::Brevo {
                            api_key,
                            client: client.clone(),
                            cache: Arc::new(RwLock::new(None)),
                        });

                    providers.push(EmailProvider {
                        name,
                        backend: EmailBackend::Smtp(mailer),
                        quota,
                    });
                }
            }

            // ----- 2. Resend (HTTP API — có quota trong header) -----
            if env_bool("RESEND_SMTP_STATUS", true) {
                if let Some(api_key) = env::var("RESEND_API_KEY")
                    .ok()
                    .filter(|s| !s.is_empty())
                {
                    providers.push(EmailProvider {
                        name: "Resend".into(),
                        backend: EmailBackend::ResendApi {
                            client: client.clone(),
                            api_key,
                        },
                        quota: None, // quota lấy từ header sau khi gửi
                    });
                }
            }

            // ----- 3. SMTP2GO (SMTP + quota API) -----
            if env_bool("SMTP2GO_SMTP_STATUS", false) {
                if let Some((name, mailer)) = build_smtp(
                    "SMTP2GO",
                    "SMTP2GO_SMTP_HOST",
                    "SMTP2GO_SMTP_PORT",
                    "SMTP2GO_SMTP_USERNAME",
                    "SMTP2GO_SMTP_PASSWORD",
                    2525,
                ) {
                    let quota = env::var("SMTP2GO_API_KEY")
                        .ok()
                        .filter(|s| !s.is_empty())
                        .map(|api_key| QuotaChecker::Smtp2Go {
                            api_key,
                            client: client.clone(),
                            cache: Arc::new(RwLock::new(None)),
                        });

                    providers.push(EmailProvider {
                        name,
                        backend: EmailBackend::Smtp(mailer),
                        quota,
                    });
                }
            }
        }

        if !enabled {
            tracing::info!("📧 Email router: TẮT (EMAIL_STATUS=false)");
        } else if providers.is_empty() {
            tracing::warn!(
                "📧 Email router: BẬT nhưng không có provider nào được cấu hình đúng"
            );
        } else {
            let names: Vec<&str> = providers.iter().map(|p| p.name.as_str()).collect();
            tracing::info!("📧 Email router: BẬT, providers={:?}", names);
        }

        Self {
            providers,
            enabled,
            from,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub async fn send_verification(
        &self,
        to: &str,
        username: &str,
        link: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if !self.enabled {
            tracing::debug!("email tắt — bỏ qua gửi tới {to}");
            return Ok(());
        }

        let body = format!(
            "Xin chào {username},\n\n\
             Cảm ơn bạn đã đăng ký. Vui lòng xác thực email bằng link sau:\n\n\
             {link}\n\n\
             Link có hiệu lực trong 24 giờ.\n"
        );

        let subject = "Xác thực email — CP Online Judge";
        let mut last_err: Option<Box<dyn std::error::Error + Send + Sync>> = None;

        for provider in &self.providers {
            if !provider.has_quota().await {
                continue;
            }

            match provider.send(&self.from, to, subject, &body).await {
                Ok(usage) => {
                    tracing::info!(
                        "[{}] gửi email xác thực tới {to} thành công",
                        provider.name
                    );

                    // Log quota Resend nếu có
                    if let Some(u) = usage {
                        let daily_limit = 100u64;
                        let monthly_limit = 3000u64;
                        if let Some(used) = u.daily_used {
                            tracing::info!(
                                "[Resend] daily: {}/{} (còn {})",
                                used, daily_limit, daily_limit.saturating_sub(used)
                            );
                        }
                        if let Some(used) = u.monthly_used {
                            tracing::info!(
                                "[Resend] monthly: {}/{} (còn {})",
                                used, monthly_limit, monthly_limit.saturating_sub(used)
                            );
                        }
                    }

                    return Ok(());
                }
                Err(e) => {
                    tracing::warn!(
                        "[{}] gửi thất bại: {e} — thử provider tiếp theo",
                        provider.name
                    );
                    last_err = Some(e);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| "không có provider email khả dụng".into()))
    }
}

// ============================================================
// Helpers
// ============================================================

fn env_bool(key: &str, default: bool) -> bool {
    env::var(key)
        .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(default)
}

fn build_smtp(
    name: &str,
    host_key: &str,
    port_key: &str,
    user_key: &str,
    pass_key: &str,
    default_port: u16,
) -> Option<(String, AsyncSmtpTransport<Tokio1Executor>)> {
    let host = env::var(host_key).ok().filter(|s| !s.is_empty());
    let user = env::var(user_key).ok().filter(|s| !s.is_empty());
    let pass = env::var(pass_key).ok().filter(|s| !s.is_empty());

    if host.is_none() {
        tracing::debug!("[{name}] thiếu {host_key}");
    }
    if user.is_none() {
        tracing::debug!("[{name}] thiếu {user_key}");
    }
    if pass.is_none() {
        tracing::debug!("[{name}] thiếu {pass_key}");
    }

    let host = host?;
    let user = user?;
    let pass = pass?;

    let port: u16 = env::var(port_key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default_port);

    let builder = if port == 465 {
        AsyncSmtpTransport::<Tokio1Executor>::relay(&host).ok()?
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host).ok()?
    };

    let mailer = builder
        .port(port)
        .credentials(Credentials::new(user, pass))
        .build();

    tracing::debug!("[{name}] SMTP đã cấu hình: {host}:{port}");

    Some((name.to_string(), mailer))
}