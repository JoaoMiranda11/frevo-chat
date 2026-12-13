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
pub const HDR_ROOM_TOKEN: &str = "x-frevo-room-token";
const ROOM_TOKEN_TTL_SECS: i64 = 30;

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoomAdmissionClaims {
    pub uid: String,
    pub handle: String,
    pub name: String,
    pub avatar_url: String,
    pub house_handle: String,
    pub is_owner: bool,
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

pub fn normalize_house_handle(handle: &str) -> String {
    handle.trim().to_lowercase()
}

pub fn issue_room_token(
    secret: &[u8],
    user: &Claims,
    house_handle: &str,
    is_owner: bool,
) -> Result<String, AuthError> {
    let house_handle = normalize_house_handle(house_handle);
    if secret.is_empty() || user.uid.is_empty() || user.handle.is_empty() || house_handle.is_empty()
    {
        return Err(AuthError);
    }

    let iat = now_unix();
    let claims = RoomAdmissionClaims {
        uid: user.uid.clone(),
        handle: user.handle.clone(),
        name: user.name.clone(),
        avatar_url: user.avatar_url.clone(),
        house_handle,
        is_owner,
        iat,
        exp: iat + ROOM_TOKEN_TTL_SECS,
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret),
    )
    .map_err(|_| AuthError)
}

pub fn verify_room_token(
    secret: &[u8],
    raw: &str,
    expected_house_handle: &str,
) -> Result<RoomAdmissionClaims, AuthError> {
    if secret.is_empty() {
        return Err(AuthError);
    }
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    let claims = decode::<RoomAdmissionClaims>(raw, &DecodingKey::from_secret(secret), &validation)
        .map_err(|_| AuthError)?
        .claims;
    if claims.exp <= now_unix()
        || claims.exp.checked_sub(claims.iat) != Some(ROOM_TOKEN_TTL_SECS)
        || claims.uid.is_empty()
        || claims.handle.is_empty()
        || claims.house_handle.is_empty()
        || claims.house_handle != normalize_house_handle(expected_house_handle)
    {
        return Err(AuthError);
    }
    Ok(claims)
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

/// Codifica texto UTF-8 para transporte em ASCII.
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

    const ROOM_SECRET: &[u8] = b"segredo-da-sala-de-teste";

    fn room_token(house_handle: &str) -> String {
        let raw = issue_token(b"sessao", "u-123", "joao", "João", "/foto", 3600).unwrap();
        let user = verify_token(b"sessao", &raw).unwrap();
        issue_room_token(ROOM_SECRET, &user, house_handle, true).unwrap()
    }

    #[test]
    fn room_token_roundtrip() {
        let claims = verify_room_token(ROOM_SECRET, &room_token("joao"), "joao").unwrap();
        assert_eq!(claims.uid, "u-123");
        assert_eq!(claims.handle, "joao");
        assert_eq!(claims.name, "João");
        assert_eq!(claims.avatar_url, "/foto");
        assert_eq!(claims.house_handle, "joao");
        assert!(claims.is_owner);
        assert_eq!(claims.exp - claims.iat, 30);
    }

    #[test]
    fn room_token_rejects_the_wrong_secret() {
        assert!(verify_room_token(b"outro segredo", &room_token("joao"), "joao").is_err());
    }

    #[test]
    fn room_token_rejects_expired_claims_without_leeway() {
        let mut claims = verify_room_token(ROOM_SECRET, &room_token("joao"), "joao").unwrap();
        claims.exp = now_unix() - 1;
        claims.iat = claims.exp - ROOM_TOKEN_TTL_SECS;
        let raw = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(ROOM_SECRET),
        )
        .unwrap();
        assert!(verify_room_token(ROOM_SECRET, &raw, "joao").is_err());
    }

    #[test]
    fn room_token_rejects_another_house() {
        assert!(verify_room_token(ROOM_SECRET, &room_token("joao"), "maria").is_err());
    }

    #[test]
    fn room_token_normalizes_the_house_handle() {
        let claims = verify_room_token(ROOM_SECRET, &room_token("  JoÃo "), " JOÃO ").unwrap();
        assert_eq!(claims.house_handle, "joão");
        assert_eq!(claims.handle, "joao");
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
