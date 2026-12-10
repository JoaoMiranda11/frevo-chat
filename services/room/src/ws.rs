use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use frevo_auth::{decode_identity, HDR_AVATAR_URL, HDR_DISPLAY_NAME, HDR_HANDLE, HDR_USER_ID};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::astar::Point;
use crate::house::{Avatar, Event, House, JoinError, Manager};

#[derive(Clone)]
pub struct RoomState {
    pub manager: Arc<Manager>,
}

pub async fn ws(
    State(state): State<RoomState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> impl IntoResponse {
    let user_id = header_value(&headers, HDR_USER_ID);
    let user_handle = header_value(&headers, HDR_HANDLE);
    if handle.trim().is_empty() || user_id.is_empty() || user_handle.is_empty() {
        return (
            StatusCode::UNAUTHORIZED,
            "cabeçalhos de autenticação ausentes",
        )
            .into_response();
    }
    let avatar = Avatar {
        user_id,
        handle: user_handle,
        display_name: header_value(&headers, HDR_DISPLAY_NAME),
        avatar_url: header_value(&headers, HDR_AVATAR_URL),
        x: 0,
        y: 0,
    };
    let house = state.manager.get_or_create(&handle);
    upgrade
        .on_upgrade(move |socket| session(socket, house, avatar))
        .into_response()
}

fn header_value(headers: &HeaderMap, name: &str) -> String {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(decode_identity)
        .unwrap_or_default()
}

async fn session(socket: WebSocket, house: House, avatar: Avatar) {
    let (tx, mut rx) = mpsc::channel(32);
    let user_id = avatar.user_id.clone();
    let generation = match house.join(avatar, tx).await {
        Ok(generation) => generation,
        Err(err) => {
            let mut socket = socket;
            let ev = Event::Error {
                code: match err {
                    JoinError::Full => "house_full".into(),
                    JoinError::Closed => "house_closed".into(),
                },
                message: err.to_string(),
            };
            if let Ok(text) = serde_json::to_string(&ev) {
                let _ = socket.send(Message::Text(text.into())).await;
            }
            return;
        }
    };

    let (mut sink, mut stream) = socket.split();
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Some(ev) => {
                        let Ok(text) = serde_json::to_string(&ev) else { continue };
                        if sink.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => handle_client(&house, &user_id, text.as_str()).await,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
    house.leave(&user_id, generation).await;
}

async fn handle_client(house: &House, user_id: &str, text: &str) {
    let Ok(msg) = serde_json::from_str::<ClientMsg>(text) else {
        return;
    };
    match msg.kind.as_str() {
        "move" => house.move_to(user_id, Point { x: msg.x, y: msg.y }).await,
        "chat" => house.chat(user_id, &msg.text).await,
        _ => {}
    }
}

#[derive(Deserialize)]
struct ClientMsg {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    #[serde(default)]
    text: String,
}
