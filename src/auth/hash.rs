//! src/auth/hash.rs — hash password bằng SHA256 hex.
//!
//! ⚠️ Lưu ý: SHA256 thuần (không salt) chỉ OK cho DEV.
//! Production nên dùng argon2 hoặc bcrypt.

use sha2::{Digest, Sha256};

/// Hash password → hex lowercase (64 ký tự).
pub fn hash_password(password: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(password.as_bytes());
    hex::encode(hasher.finalize())
}

/// Verify password với hash đã lưu. So sánh constant-time.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let computed = hash_password(password);
    if computed.len() != stored_hash.len() {
        return false;
    }
    // constant-time compare — tránh timing attack
    let mut diff = 0u8;
    for (a, b) in computed.bytes().zip(stored_hash.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}