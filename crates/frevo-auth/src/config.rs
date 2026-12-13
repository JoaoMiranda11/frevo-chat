use std::fmt;
use std::net::SocketAddr;

const DEV_JWT_SECRET: &str = "troque-este-segredo-em-producao";
const DEV_ROOM_AUTH_SECRET: &str = "frevo-room-local-dev";
const SECRET_PLACEHOLDERS: [&str; 3] = [DEV_JWT_SECRET, "frevo-local-dev", DEV_ROOM_AUTH_SECRET];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnv {
    Dev,
    Prod,
}

impl AppEnv {
    pub fn parse(value: Option<&str>) -> Result<Self, ConfigError> {
        match value {
            Some("dev") => Ok(Self::Dev),
            Some("prod") => Ok(Self::Prod),
            _ => Err(ConfigError::new("APP_ENV", "use dev ou prod")),
        }
    }

    pub fn with_dev_default(self, value: Option<String>, fallback: &str) -> Option<String> {
        match value {
            None if self == Self::Dev => Some(fallback.to_owned()),
            Some(value) if self == Self::Dev && value.is_empty() => Some(fallback.to_owned()),
            value => value,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ConfigError {
    pub variable: &'static str,
    message: &'static str,
}

impl ConfigError {
    pub fn new(variable: &'static str, message: &'static str) -> Self {
        Self { variable, message }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.variable, self.message)
    }
}

impl std::error::Error for ConfigError {}

pub fn read_env(variable: &'static str) -> Result<Option<String>, ConfigError> {
    match std::env::var(variable) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err(ConfigError::new(variable, "use um valor em UTF-8"))
        }
    }
}

pub fn require_non_empty<'a>(
    variable: &'static str,
    value: Option<&'a str>,
) -> Result<&'a str, ConfigError> {
    value
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ConfigError::new(variable, "informe um valor não vazio"))
}

pub fn validate_secret(env: AppEnv, value: Option<String>) -> Result<Vec<u8>, ConfigError> {
    validate_shared_secret(env, "JWT_SECRET", value, DEV_JWT_SECRET)
}

pub fn validate_room_auth_secret(
    env: AppEnv,
    value: Option<String>,
) -> Result<Vec<u8>, ConfigError> {
    validate_shared_secret(env, "ROOM_AUTH_SECRET", value, DEV_ROOM_AUTH_SECRET)
}

fn validate_shared_secret(
    env: AppEnv,
    variable: &'static str,
    value: Option<String>,
    dev_default: &str,
) -> Result<Vec<u8>, ConfigError> {
    let value = env.with_dev_default(value, dev_default);
    let secret = require_non_empty(variable, value.as_deref())?;
    let trimmed = secret.trim();
    if env == AppEnv::Prod && (SECRET_PLACEHOLDERS.contains(&trimmed) || trimmed.len() < 32) {
        return Err(ConfigError::new(
            variable,
            "use um segredo de pelo menos 32 bytes diferente dos valores de desenvolvimento",
        ));
    }
    Ok(secret.as_bytes().to_vec())
}

pub fn parse_bool(variable: &'static str, value: Option<&str>) -> Result<bool, ConfigError> {
    match value {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => Err(ConfigError::new(variable, "use true ou false")),
    }
}

pub fn validate_url<T, E>(
    variable: &'static str,
    value: Option<&str>,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> Result<T, ConfigError> {
    let value = require_non_empty(variable, value)?;
    let invalid = || ConfigError::new(variable, "informe uma URL HTTP ou HTTPS absoluta");
    let (scheme, rest) = value.split_once("://").ok_or_else(invalid)?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || rest.starts_with('/')
        || value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return Err(invalid());
    }
    parse(value).map_err(|_| invalid())
}

pub fn validate_bind_addr(
    variable: &'static str,
    value: Option<String>,
) -> Result<String, ConfigError> {
    let addr = require_non_empty(variable, value.as_deref())?;
    // Endereços também podem usar nomes de host, como os aliases de rede do Compose.
    let hostname_and_port = addr.rsplit_once(':').is_some_and(|(host, port)| {
        let host = host.strip_suffix('.').unwrap_or(host);
        host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            && port.parse::<u16>().is_ok()
    });
    if addr.parse::<SocketAddr>().is_err() && !hostname_and_port {
        return Err(ConfigError::new(
            variable,
            "informe um endereço no formato host:porta",
        ));
    }
    Ok(addr.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_env_is_explicit() {
        assert_eq!(AppEnv::parse(Some("dev")), Ok(AppEnv::Dev));
        assert_eq!(AppEnv::parse(Some("prod")), Ok(AppEnv::Prod));
        for value in [None, Some(""), Some("DEV"), Some("staging")] {
            assert_eq!(AppEnv::parse(value).unwrap_err().variable, "APP_ENV");
        }
    }

    #[test]
    fn defaults_apply_only_in_dev() {
        for value in [None, Some(String::new())] {
            assert_eq!(
                AppEnv::Dev
                    .with_dev_default(value.clone(), "local")
                    .as_deref(),
                Some("local")
            );
            assert_eq!(AppEnv::Prod.with_dev_default(value.clone(), "local"), value);
        }
    }

    #[test]
    fn dev_accepts_the_default_and_short_secrets() {
        assert_eq!(
            validate_secret(AppEnv::Dev, None).unwrap(),
            DEV_JWT_SECRET.as_bytes()
        );
        assert_eq!(
            validate_secret(AppEnv::Dev, Some(String::new())).unwrap(),
            DEV_JWT_SECRET.as_bytes()
        );
        for secret in [DEV_JWT_SECRET, "frevo-local-dev", "curto"] {
            assert_eq!(
                validate_secret(AppEnv::Dev, Some(secret.into())).unwrap(),
                secret.as_bytes()
            );
        }
    }

    #[test]
    fn prod_requires_a_non_placeholder_secret_of_at_least_32_bytes() {
        let short = "x".repeat(31);
        for value in [
            None,
            Some(""),
            Some(&short),
            Some(DEV_JWT_SECRET),
            Some("frevo-local-dev"),
        ] {
            assert_eq!(
                validate_secret(AppEnv::Prod, value.map(str::to_owned))
                    .unwrap_err()
                    .variable,
                "JWT_SECRET"
            );
        }
        let secret = "é".repeat(16);
        assert_eq!(
            validate_secret(AppEnv::Prod, Some(secret.clone())).unwrap(),
            secret.as_bytes()
        );
    }

    #[test]
    fn room_auth_secret_has_its_own_dev_default_and_prod_validation() {
        assert_eq!(
            validate_room_auth_secret(AppEnv::Dev, None).unwrap(),
            DEV_ROOM_AUTH_SECRET.as_bytes()
        );
        let padded_placeholder = format!("        {DEV_ROOM_AUTH_SECRET}        ");
        let padded_short_secret = format!("{}ab", " ".repeat(30));
        for value in [
            None,
            Some(""),
            Some(DEV_ROOM_AUTH_SECRET),
            Some(&padded_placeholder),
            Some(&padded_short_secret),
        ] {
            assert_eq!(
                validate_room_auth_secret(AppEnv::Prod, value.map(str::to_owned))
                    .unwrap_err()
                    .variable,
                "ROOM_AUTH_SECRET"
            );
        }
        let secret = format!(" {}\t", "x".repeat(32));
        assert_eq!(
            validate_room_auth_secret(AppEnv::Prod, Some(secret.clone())).unwrap(),
            secret.as_bytes()
        );
    }

    #[test]
    fn bool_is_strict() {
        assert_eq!(parse_bool("COOKIE_SECURE", Some("true")), Ok(true));
        assert_eq!(parse_bool("COOKIE_SECURE", Some("false")), Ok(false));
        for value in [None, Some(""), Some("True"), Some("1"), Some("false ")] {
            assert_eq!(
                parse_bool("COOKIE_SECURE", value).unwrap_err().variable,
                "COOKIE_SECURE"
            );
        }
    }

    #[test]
    fn non_empty_values_keep_their_contents() {
        assert_eq!(require_non_empty("VAR", Some(" a ")), Ok(" a "));
        for value in [None, Some(""), Some(" \t ")] {
            assert_eq!(require_non_empty("VAR", value).unwrap_err().variable, "VAR");
        }
    }

    #[test]
    fn url_validation_requires_an_absolute_http_url_and_a_successful_parse() {
        assert_eq!(
            validate_url("VAR", Some("https://frevo.test"), |_| Ok::<_, ()>(1)),
            Ok(1)
        );
        for value in [
            None,
            Some(""),
            Some("//frevo.test"),
            Some("ftp://frevo.test"),
            Some("http:///frevo.test"),
            Some("https://frevo.test\n"),
        ] {
            assert_eq!(
                validate_url("VAR", value, |_| Ok::<_, ()>(()))
                    .unwrap_err()
                    .variable,
                "VAR"
            );
        }
        assert_eq!(
            validate_url("VAR", Some("https://[inválido"), |_| Err::<(), _>(()))
                .unwrap_err()
                .variable,
            "VAR"
        );
    }

    #[test]
    fn bind_address_accepts_ip_or_hostname_with_port() {
        for addr in ["127.0.0.1:8081", "[::1]:8081", "social-http:8081"] {
            assert_eq!(
                validate_bind_addr("ADDR", Some(addr.into())).as_deref(),
                Ok(addr)
            );
        }
        for addr in [
            "127.0.0.1",
            ":8081",
            "social-http:65536",
            "http://social-http:8081",
            "[::z]:8081",
        ] {
            assert_eq!(
                validate_bind_addr("ADDR", Some(addr.into()))
                    .unwrap_err()
                    .variable,
                "ADDR"
            );
        }
    }
}
