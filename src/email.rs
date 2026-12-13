//! src/email.rs — gửi email qua SMTP (lettre).

use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

pub struct EmailService {
    mailer: Option<AsyncSmtpTransport<Tokio1Executor>>,
    from: String,
}

impl EmailService {
    pub fn from_env() -> Self {
        let from = std::env::var("EMAIL_FROM")
            .unwrap_or_else(|_| "CP OJ <no-reply@localhost>".into());

        let host = std::env::var("SMTP_HOST").ok();
        let user = std::env::var("SMTP_USERNAME").ok();
        let pass = std::env::var("SMTP_PASSWORD").ok();
        let port: u16 = std::env::var("SMTP_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(587);

        let mailer = match (host, user, pass) {
            (Some(h), Some(u), Some(p)) => {
                let creds = Credentials::new(u, p);
                // Không dùng `?` vì hàm trả về Self, không phải Result
                match AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&h) {
                    Ok(builder) => Some(builder.port(port).credentials(creds).build()),
                    Err(e) => {
                        tracing::error!("SMTP config error: {e}");
                        None
                    }
                }
            }
            _ => {
                tracing::warn!("SMTP chưa cấu hình — email sẽ bị bỏ qua");
                None
            }
        };

        Self { mailer, from }
    }

    pub async fn send_verification(
        &self,
        to: &str,
        username: &str,
        link: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(mailer) = &self.mailer else {
            tracing::warn!("email bị bỏ qua (chưa cấu hình SMTP): verify {to}");
            return Ok(());
        };

        let body = format!(
            "Xin chào {username},\n\n\
             Cảm ơn bạn đã đăng ký. Vui lòng xác thực email bằng link sau:\n\n\
             {link}\n\n\
             Link có hiệu lực trong 24 giờ.\n"
        );

        let email = Message::builder()
            .from(self.from.parse()?)
            .to(to.parse()?)
            .subject("Xác thực email — CP Online Judge")
            .header(ContentType::TEXT_PLAIN)
            .body(body)?;

        mailer.send(email).await?;
        Ok(())
    }
}