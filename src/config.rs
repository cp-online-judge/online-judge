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