use std::process::ExitCode;

use axum::http::HeaderValue;
use frevo_auth::config::{
    parse_bool, read_env, require_non_empty, validate_bind_addr, validate_secret, validate_url,
    AppEnv, ConfigError,
};
use frevo_social::http::{self, Config};
use frevo_social::store::Store;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::ConnectOptions;

struct ServiceConfig {
    db_url: reqwest::Url,
    addr: String,
    http: Config,
}

fn main() -> ExitCode {
    let result = load_config(read_env)
        .map_err(anyhow::Error::from)
        .and_then(run);

    if let Err(err) = result {
        eprintln!("social: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[tokio::main]
async fn run(cfg: ServiceConfig) -> anyhow::Result<()> {
    let db_options = PgConnectOptions::from_url(&cfg.db_url)
        .map_err(|_| ConfigError::new("DATABASE_URL", "informe uma URL válida do Postgres"))?;
    tracing_subscriber::fmt().with_target(false).init();

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect_with(db_options)
        .await?;
    let store = Store::new(pool);
    store.migrate().await?;

    let app = http::router(store, cfg.http);
    let listener = tokio::net::TcpListener::bind(&cfg.addr)
        .await
        .map_err(|_| ConfigError::new("SOCIAL_ADDR", "não foi possível escutar no endereço"))?;
    tracing::info!("social ouvindo em {}", cfg.addr);
    axum::serve(listener, app).await?;
    Ok(())
}

fn load_config(
    lookup: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
) -> Result<ServiceConfig, ConfigError> {
    let env = AppEnv::parse(lookup("APP_ENV")?.as_deref())?;
    let jwt_secret = validate_secret(env, lookup("JWT_SECRET")?)?;

    let cookie_secure = lookup("COOKIE_SECURE")?;
    let cookie_secure = parse_bool(
        "COOKIE_SECURE",
        cookie_secure.as_deref().or(match env {
            AppEnv::Dev => Some("false"),
            AppEnv::Prod => None,
        }),
    )?;
    if env == AppEnv::Prod && !cookie_secure {
        return Err(ConfigError::new("COOKIE_SECURE", "use true em produção"));
    }

    let google_client_id = lookup("GOOGLE_CLIENT_ID")?.unwrap_or_default();
    let google_client_secret = lookup("GOOGLE_CLIENT_SECRET")?.unwrap_or_default();
    if env == AppEnv::Prod {
        require_non_empty("GOOGLE_CLIENT_ID", Some(&google_client_id))?;
        require_non_empty("GOOGLE_CLIENT_SECRET", Some(&google_client_secret))?;
    }

    let redirect = env.with_dev_default(
        lookup("GOOGLE_REDIRECT_URL")?,
        "http://localhost:8787/auth/google/callback",
    );
    let google_redirect_url = validate_url(
        "GOOGLE_REDIRECT_URL",
        redirect.as_deref(),
        // O Google compara a URI cadastrada com o texto enviado no OAuth.
        |value| reqwest::Url::parse(value).map(|_| value.to_owned()),
    )?;

    let origin = env.with_dev_default(lookup("WEB_ORIGIN")?, "http://localhost:5173");
    let origin = validate_url("WEB_ORIGIN", origin.as_deref(), reqwest::Url::parse)?;
    if origin.path() != "/"
        || origin.query().is_some()
        || origin.fragment().is_some()
        || !origin.username().is_empty()
        || origin.password().is_some()
    {
        return Err(ConfigError::new(
            "WEB_ORIGIN",
            "informe apenas a origem HTTP ou HTTPS",
        ));
    }
    let web_origin = HeaderValue::from_str(&origin.origin().ascii_serialization())
        .map_err(|_| ConfigError::new("WEB_ORIGIN", "informe uma origem válida para HTTP"))?;

    let db_url = env.with_dev_default(
        lookup("DATABASE_URL")?,
        "postgres://frevo:frevo@localhost:5432/frevo?sslmode=disable",
    );
    let db_url = require_non_empty("DATABASE_URL", db_url.as_deref())?;
    let invalid_db = || ConfigError::new("DATABASE_URL", "informe uma URL válida do Postgres");
    let db_url = reqwest::Url::parse(db_url).map_err(|_| invalid_db())?;
    if !matches!(db_url.scheme(), "postgres" | "postgresql") {
        return Err(invalid_db());
    }
    let addr = validate_bind_addr(
        "SOCIAL_ADDR",
        env.with_dev_default(lookup("SOCIAL_ADDR")?, "127.0.0.1:8081"),
    )?;

    Ok(ServiceConfig {
        db_url,
        addr,
        http: Config {
            google_client_id,
            google_client_secret,
            google_redirect_url,
            jwt_secret,
            cookie_secure,
            web_origin,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROD: [(&str, &str); 9] = [
        ("APP_ENV", "prod"),
        ("JWT_SECRET", "0123456789abcdef0123456789abcdef"),
        ("COOKIE_SECURE", "true"),
        ("GOOGLE_CLIENT_ID", "cliente"),
        ("GOOGLE_CLIENT_SECRET", "segredo"),
        (
            "GOOGLE_REDIRECT_URL",
            "https://frevo.test:443/auth/google/callback",
        ),
        ("WEB_ORIGIN", "https://frevo.test"),
        ("DATABASE_URL", "postgres://frevo@postgres/frevo"),
        ("SOCIAL_ADDR", "social-http:8081"),
    ];

    fn lookup<'a>(
        vars: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&'static str) -> Result<Option<String>, ConfigError> + 'a {
        |name| {
            Ok(vars
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).into()))
        }
    }

    #[test]
    fn dev_loads_local_defaults_without_google_credentials() {
        let cfg = load_config(lookup(&[("APP_ENV", "dev")])).unwrap();
        assert_eq!(cfg.addr, "127.0.0.1:8081");
        assert!(cfg.db_url.scheme() == "postgres");
        assert!(cfg.http.google_client_id.is_empty());
        assert!(cfg.http.google_client_secret.is_empty());
        assert!(!cfg.http.cookie_secure);
        assert_eq!(cfg.http.web_origin, "http://localhost:5173");
    }

    #[test]
    fn prod_loads_explicit_config_and_requires_every_variable() {
        let cfg = load_config(lookup(&PROD)).unwrap();
        assert_eq!(cfg.addr, "social-http:8081");
        assert!(cfg.http.cookie_secure);
        assert_eq!(cfg.http.web_origin, "https://frevo.test");
        assert_eq!(
            cfg.http.google_redirect_url,
            "https://frevo.test:443/auth/google/callback"
        );
        for (absent, _) in PROD {
            let vars: Vec<_> = PROD.into_iter().filter(|(key, _)| *key != absent).collect();
            assert_eq!(load_config(lookup(&vars)).err().unwrap().variable, absent);
        }
    }

    #[test]
    fn rejects_invalid_values_at_load_time() {
        for (variable, value) in [
            ("COOKIE_SECURE", "false"),
            ("COOKIE_SECURE", "TRUE"),
            ("GOOGLE_CLIENT_ID", ""),
            ("GOOGLE_CLIENT_SECRET", " "),
            ("GOOGLE_REDIRECT_URL", "/callback"),
            ("WEB_ORIGIN", "file:///tmp/frevo"),
            ("WEB_ORIGIN", "https://frevo.test\r\n"),
            ("WEB_ORIGIN", "https://frevo.test/perfil"),
            ("DATABASE_URL", ""),
            ("DATABASE_URL", "http://postgres/frevo"),
            ("SOCIAL_ADDR", "social-http"),
        ] {
            let vars =
                PROD.map(|(key, original)| (key, if key == variable { value } else { original }));
            assert_eq!(load_config(lookup(&vars)).err().unwrap().variable, variable);
        }
        let dev = [("APP_ENV", "dev"), ("COOKIE_SECURE", "")];
        assert_eq!(
            load_config(lookup(&dev)).err().unwrap().variable,
            "COOKIE_SECURE"
        );
    }
}
