use std::sync::Arc;

use axum::{routing::get, Router};

pub mod astar;
pub mod house;
pub mod ws;

pub fn router(room_auth_secret: Vec<u8>) -> Router {
    Router::new()
        .route(
            "/healthz",
            get(|| async { axum::Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/ws/houses/{handle}", get(ws::ws))
        .with_state(ws::RoomState {
            manager: Arc::new(house::Manager::new()),
            room_auth_secret,
        })
}
