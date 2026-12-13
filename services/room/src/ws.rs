use std::sync::Arc;

use axum::extract::ws::{rejection::WebSocketUpgradeRejection, Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use frevo_auth::{verify_room_token, RoomAdmissionClaims, HDR_ROOM_TOKEN};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::astar::Point;
use crate::house::{Avatar, Event, House, JoinError, Manager};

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
    let replaced = tokio::select! {
        biased;
        replaced = session.wait_for_replacement() => replaced,
        () = relay(&mut socket, &house, &user_id, session_id, &mut rx) => false,
    };
    if replaced {
        send_error_and_close(
            &mut socket,
            "session_replaced",
            "outra conexão assumiu sua sessão nesta casa".into(),
        )
        .await;
    }
}

async fn send_error_and_close(socket: &mut WebSocket, code: &str, message: String) {
    let ev = Event::Error {
        code: code.into(),
        message,
    };
    if let Ok(text) = serde_json::to_string(&ev) {
        let _ = socket.send(Message::Text(text.into())).await;
    }
    let _ = socket.send(Message::Close(None)).await;
}

async fn relay(
    socket: &mut WebSocket,
    house: &House,
    user_id: &str,
    session_id: u64,
    rx: &mut mpsc::Receiver<Event>,
) {
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Some(ev) => {
                        let Ok(text) = serde_json::to_string(&ev) else { continue };
                        if socket.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        handle_client(house, user_id, session_id, text.as_str()).await;
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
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
