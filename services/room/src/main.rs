use std::process::ExitCode;
use std::sync::Arc;

use axum::routing::get;
use axum::Router;
use frevo_auth::config::{read_env, validate_bind_addr, AppEnv, ConfigError};
use frevo_room::house::Manager;
use frevo_room::ws::{ws, RoomState};

fn main() -> ExitCode {
    let result = load_config(read_env).and_then(run);
    if let Err(err) = result {
        eprintln!("room: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[tokio::main]
async fn run(addr: String) -> Result<(), ConfigError> {
    tracing_subscriber::fmt().with_target(false).init();
    let app = Router::new()
        .route(
            "/healthz",
            get(|| async { axum::Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/ws/houses/{handle}", get(ws))
        .with_state(RoomState {
            manager: Arc::new(Manager::new()),
        });

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|_| ConfigError::new("ROOM_ADDR", "não foi possível escutar no endereço"))?;
    tracing::info!("room ouvindo em {addr}");
    axum::serve(listener, app)
        .await
        .unwrap_or_else(|err| panic!("room: {err}"));
    Ok(())
}

fn load_config(
    lookup: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
) -> Result<String, ConfigError> {
    let env = AppEnv::parse(lookup("APP_ENV")?.as_deref())?;
    validate_bind_addr(
        "ROOM_ADDR",
        env.with_dev_default(lookup("ROOM_ADDR")?, "127.0.0.1:8082"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_loads_local_address() {
        let addr = load_config(|name| Ok((name == "APP_ENV").then(|| "dev".into()))).unwrap();
        assert_eq!(addr, "127.0.0.1:8082");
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
            assert_eq!(result.unwrap_err().variable, "ROOM_ADDR");
        }
        let addr = load_config(|name| {
            Ok(match name {
                "APP_ENV" => Some("prod".into()),
                "ROOM_ADDR" => Some("[::1]:8082".into()),
                _ => None,
            })
        })
        .unwrap();
        assert_eq!(addr, "[::1]:8082");
    }

    #[test]
    fn app_env_is_required() {
        for value in [None, Some("staging")] {
            assert_eq!(
                load_config(|_| Ok(value.map(str::to_owned)))
                    .unwrap_err()
                    .variable,
                "APP_ENV"
            );
        }
    }
}
