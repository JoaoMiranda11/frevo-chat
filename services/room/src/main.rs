use std::sync::Arc;

use axum::routing::get;
use axum::Router;
use frevo_room::house::Manager;
use frevo_room::ws::{ws, RoomState};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    let addr = env_or("ROOM_ADDR", "127.0.0.1:8082");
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
        .unwrap_or_else(|err| panic!("room: não foi possível escutar em {addr}: {err}"));
    tracing::info!("room ouvindo em {addr}");
    axum::serve(listener, app)
        .await
        .unwrap_or_else(|err| panic!("room: {err}"));
}

fn env_or(key: &str, fallback: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}
