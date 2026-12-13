use frevo_auth::config::{
    read_env, validate_bind_addr, validate_room_auth_secret, AppEnv, ConfigError,
};
use std::process::ExitCode;

struct Config {
    addr: String,
    room_auth_secret: Vec<u8>,
}

fn main() -> ExitCode {
    let result = load_config(read_env).and_then(run);
    if let Err(err) = result {
        eprintln!("room: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[tokio::main]
async fn run(config: Config) -> Result<(), ConfigError> {
    tracing_subscriber::fmt().with_target(false).init();
    let Config {
        addr,
        room_auth_secret,
    } = config;
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|_| ConfigError::new("ROOM_ADDR", "não foi possível escutar no endereço"))?;
    tracing::info!("room ouvindo em {addr}");
    axum::serve(listener, frevo_room::router(room_auth_secret))
        .await
        .unwrap_or_else(|err| panic!("room: {err}"));
    Ok(())
}

fn load_config(
    lookup: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
) -> Result<Config, ConfigError> {
    let env = AppEnv::parse(lookup("APP_ENV")?.as_deref())?;
    Ok(Config {
        addr: validate_bind_addr(
            "ROOM_ADDR",
            env.with_dev_default(lookup("ROOM_ADDR")?, "127.0.0.1:8082"),
        )?,
        room_auth_secret: validate_room_auth_secret(env, lookup("ROOM_AUTH_SECRET")?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_loads_local_address() {
        let config = load_config(|name| Ok((name == "APP_ENV").then(|| "dev".into()))).unwrap();
        assert_eq!(config.addr, "127.0.0.1:8082");
        assert!(!config.room_auth_secret.is_empty());
    }

    #[test]
    fn prod_requires_an_explicit_bind_address() {
        for addr in [None, Some("inválido"), Some("127.0.0.1")] {
            let result = load_config(|name| {
                Ok(match name {
                    "APP_ENV" => Some("prod".into()),
                    "ROOM_ADDR" => addr.map(str::to_owned),
                    _ => None,
                })
            });
            assert_eq!(result.err().unwrap().variable, "ROOM_ADDR");
        }
        let config = load_config(|name| {
            Ok(match name {
                "APP_ENV" => Some("prod".into()),
                "ROOM_ADDR" => Some("[::1]:8082".into()),
                "ROOM_AUTH_SECRET" => Some("x".repeat(32)),
                _ => None,
            })
        })
        .unwrap();
        assert_eq!(config.addr, "[::1]:8082");
    }

    #[test]
    fn prod_requires_a_room_auth_secret() {
        let result = load_config(|name| {
            Ok(match name {
                "APP_ENV" => Some("prod".into()),
                "ROOM_ADDR" => Some("[::1]:8082".into()),
                _ => None,
            })
        });
        assert_eq!(result.err().unwrap().variable, "ROOM_AUTH_SECRET");
    }

    #[test]
    fn app_env_is_required() {
        for value in [None, Some("staging")] {
            assert_eq!(
                load_config(|_| Ok(value.map(str::to_owned)))
                    .err()
                    .unwrap()
                    .variable,
                "APP_ENV"
            );
        }
    }
}
