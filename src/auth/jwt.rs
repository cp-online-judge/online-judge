//! src/auth/jwt.rs — mã hoá/giải mã JWT.

use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: i64,
    pub username: String,
    pub role: String,
    pub iat: i64,
    pub exp: i64,
}

pub fn encode_token(
    secret: &str,
    user_id: i64,
    username: &str,
    role: &str,
    expiry_days: i64,
) -> Result<String, jsonwebtoken::errors::Error> {
    let now = Utc::now();
    let claims = Claims {
        sub: user_id,
        username: username.to_string(),
        role: role.to_string(),
        iat: now.timestamp(),
        exp: (now + Duration::days(expiry_days)).timestamp(),
    };

    // jsonwebtoken 12: from_secret trả về Result
    let key = EncodingKey::from_secret(secret.as_bytes())?;
    encode(&Header::default(), &claims, &key)
}

pub fn decode_token(secret: &str, token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
    let mut validation = Validation::default();
    validation.validate_exp = true;

    // jsonwebtoken 12: from_secret trả về Result
    let key = DecodingKey::from_secret(secret.as_bytes())?;
    let data = decode::<Claims>(token, &key, &validation)?;
    Ok(data.claims)
}