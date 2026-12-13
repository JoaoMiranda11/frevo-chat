use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{rejection::WebSocketUpgradeRejection, Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use frevo_auth::{verify_room_token, RoomAdmissionClaims, HDR_ROOM_TOKEN};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::astar::Point;
use crate::house::{Avatar, Event, House, JoinError, Manager};

const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct RoomState {
    pub manager: Arc<Manager>,
    pub room_auth_secret: Vec<u8>,
}

pub async fn ws(
    State(state): State<RoomState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let Some(claims) = headers
        .get(HDR_ROOM_TOKEN)
        .and_then(|token| token.to_str().ok())
        .and_then(|token| verify_room_token(&state.room_auth_secret, token, &handle).ok())
    else {
        return (StatusCode::UNAUTHORIZED, "autorização de entrada inválida").into_response();
    };
    match upgrade {
        Ok(upgrade) => upgrade.on_upgrade(move |socket| session(socket, state.manager, claims)),
        Err(err) => err.into_response(),
    }
}

async fn session(mut socket: WebSocket, manager: Arc<Manager>, claims: RoomAdmissionClaims) {
    let (tx, mut rx) = mpsc::channel(32);
    let user_id = claims.uid;
    let avatar = Avatar {
        user_id: user_id.clone(),
        handle: claims.handle,
        display_name: claims.name,
        avatar_url: claims.avatar_url,
        is_owner: claims.is_owner,
        x: 0,
        y: 0,
    };
    let (house, mut session) = match manager.join(&claims.house_handle, avatar, tx).await {
        Ok(joined) => joined,
        Err(err) => {
            let code = match err {
                JoinError::Full => "house_full",
                JoinError::Closed => "house_closed",
            };
            send_error_and_close(&mut socket, code, err.to_string()).await;
            return;
        }
    };

    let session_id = session.id();
    let actor_closed = tokio::select! {
        biased;
        replaced = session.wait_for_replacement() => !replaced,
        actor_closed = relay(&mut socket, &house, &user_id, session_id, &mut rx) => actor_closed,
    };
    if session.was_replaced() {
        send_error_and_close(
            &mut socket,
            "session_replaced",
            "outra conexão assumiu sua sessão nesta casa".into(),
        )
        .await;
    } else if actor_closed {
        close_socket(&mut socket, None).await;
    }
}

async fn send_error_and_close(socket: &mut WebSocket, code: &str, message: String) {
    let error = Event::Error {
        code: code.into(),
        message,
    };
    close_socket(socket, Some(error)).await;
}

async fn close_socket(socket: &mut WebSocket, error: Option<Event>) {
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
        if let Some(text) = error.and_then(|event| serde_json::to_string(&event).ok()) {
            let _ = socket.send(Message::Text(text.into())).await;
        }
        if socket.send(Message::Close(None)).await.is_err() {
            return;
        }
        while let Some(Ok(message)) = socket.recv().await {
            if matches!(message, Message::Close(_)) {
                break;
            }
        }
    })
    .await;
}

// Retorna true quando o canal de eventos da casa fecha.
async fn relay(
    socket: &mut WebSocket,
    house: &House,
    user_id: &str,
    session_id: u64,
    rx: &mut mpsc::Receiver<Event>,
) -> bool {
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Some(ev) => {
                        let Ok(text) = serde_json::to_string(&ev) else { continue };
                        if socket.send(Message::Text(text.into())).await.is_err() {
                            return false;
                        }
                    }
                    None => return true,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        handle_client(house, user_id, session_id, text.as_str()).await;
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return false,
                    _ => {}
                }
            }
        }
    }
}

async fn handle_client(house: &House, user_id: &str, session_id: u64, text: &str) {
    let Ok(msg) = serde_json::from_str::<ClientMsg>(text) else {
        return;
    };
    match msg.kind.as_str() {
        "move" => {
            house
                .move_to(user_id, session_id, Point { x: msg.x, y: msg.y })
                .await
        }
        "chat" => house.chat(user_id, session_id, &msg.text).await,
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
