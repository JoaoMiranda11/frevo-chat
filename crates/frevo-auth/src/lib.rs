use std::time::{SystemTime, UNIX_EPOCH};

use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
pub mod config;

pub const COOKIE_NAME: &str = "frevo_session";
pub const SESSION_TTL_SECS: i64 = 7 * 24 * 60 * 60;

pub const HDR_USER_ID: &str = "x-frevo-user-id";
pub const HDR_HANDLE: &str = "x-frevo-handle";
pub const HDR_DISPLAY_NAME: &str = "x-frevo-display-name";
pub const HDR_AVATAR_URL: &str = "x-frevo-avatar-url";
pub const HDR_IS_OWNER: &str = "x-frevo-is-owner";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Claims {
    pub uid: String,
    pub handle: String,
    pub name: String,
    #[serde(default)]
    pub avatar_url: String,
    pub sub: String,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Debug)]
pub struct AuthError;

pub fn issue_token(
    secret: &[u8],
    uid: &str,
    handle: &str,
    name: &str,
    avatar_url: &str,
    ttl_secs: i64,
) -> Result<String, AuthError> {
    if secret.is_empty() || ttl_secs <= 0 {
        return Err(AuthError);
    }
    let now = now_unix();
    let claims = Claims {
        uid: uid.to_string(),
        handle: handle.to_string(),
        name: name.to_string(),
        avatar_url: avatar_url.to_string(),
        sub: uid.to_string(),
        iat: now,
        exp: now + ttl_secs,
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret),
    )
    .map_err(|_| AuthError)
}

pub fn verify_token(secret: &[u8], raw: &str) -> Result<Claims, AuthError> {
    if secret.is_empty() || raw.is_empty() {
        return Err(AuthError);
    }
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;
    decode::<Claims>(raw, &DecodingKey::from_secret(secret), &validation)
        .map(|data| data.claims)
        .map_err(|_| AuthError)
}

pub fn session_cookie(token: &str, max_age: i64, secure: bool) -> String {
    let mut value =
        format!("{COOKIE_NAME}={token}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax");
    if secure {
        value.push_str("; Secure");
    }
    value
}

pub fn clear_session_cookie(secure: bool) -> String {
    session_cookie("", 0, secure)
}

pub fn session_from_cookie_header(raw: &str) -> Option<String> {
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("frevo_session=") {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Cabeçalhos HTTP só aceitam ASCII. Identidade com acento vai percent-encoded e o `room` decodifica.
pub fn encode_identity(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

pub fn decode_identity(value: &str) -> String {
    percent_decode_str(value).decode_utf8_lossy().into_owned()
}

pub fn random_url_token(nbytes: usize) -> Result<String, AuthError> {
    let mut buf = vec![0u8; nbytes];
    getrandom::getrandom(&mut buf).map_err(|_| AuthError)?;
    use base64::Engine;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf))
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_and_verify_roundtrip() {
        let secret = b"test-secret";
        let raw = issue_token(secret, "u-123", "joao", "João", "", 3600).unwrap();
        let got = verify_token(secret, &raw).unwrap();
        assert_eq!(got.uid, "u-123");
        assert_eq!(got.handle, "joao");
        assert_eq!(got.name, "João");
        assert!(verify_token(b"wrong-secret", &raw).is_err());
        assert!(issue_token(b"", "u", "h", "n", "", 60).is_err());
    }

    #[test]
    fn identity_header_roundtrip() {
        let raw = "João_frevo / foto";
        assert_eq!(decode_identity(&encode_identity(raw)), raw);
        assert!(encode_identity(raw).is_ascii());
    }

    #[test]
    fn reads_session_cookie() {
        let header = "outro=1; frevo_session=abc.def; tema=claro";
        assert_eq!(
            session_from_cookie_header(header).as_deref(),
            Some("abc.def")
        );
        assert_eq!(session_from_cookie_header("frevo_session="), None);
    }
}
