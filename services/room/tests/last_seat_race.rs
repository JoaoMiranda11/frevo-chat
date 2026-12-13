use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use axum::{routing::get, Router};
use frevo_auth::{
    issue_room_token, Claims, HDR_AVATAR_URL, HDR_DISPLAY_NAME, HDR_HANDLE, HDR_IS_OWNER,
    HDR_ROOM_TOKEN, HDR_USER_ID,
};
use frevo_room::{
    house::{Avatar, Manager},
    ws::{self, RoomState},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Barrier};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{
    client::IntoClientRequest, handshake::client::Request, http::StatusCode, Error, Message,
};
use tokio_tungstenite::{
    connect_async, connect_async_with_config, MaybeTlsStream, WebSocketStream,
};

const ROOM_SECRET: &[u8] = b"segredo-da-sala-de-teste";
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn serve_room() -> String {
    serve(frevo_room::router(ROOM_SECRET.to_vec())).await
}

async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("ws://{addr}/ws/houses/ana")
}

fn signed_request(url: &str, id: &str, house: &str, owner: bool) -> Request {
    let user = Claims {
        uid: id.into(),
        handle: if owner { "ana".into() } else { id.into() },
        name: "Pessoa de Teste".into(),
        avatar_url: "/avatar.png".into(),
        sub: id.into(),
        iat: 0,
        exp: 0,
    };
    let token = issue_room_token(ROOM_SECRET, &user, house, owner).unwrap();
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert(HDR_ROOM_TOKEN, token.parse().unwrap());
    request
}

async fn connect(request: Request) -> Socket {
    let (socket, response) = timeout(
        Duration::from_secs(2),
        connect_async_with_config(request, None, true),
    )
    .await
    .expect("timeout aguardando upgrade")
    .unwrap();
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    socket
}

async fn denied(request: Request) {
    let err = timeout(Duration::from_secs(2), connect_async(request))
        .await
        .expect("timeout aguardando recusa")
        .unwrap_err();
    let Error::Http(response) = err else {
        panic!("esperava resposta HTTP de recusa: {err}");
    };
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

async fn frame(socket: &mut Socket) -> Message {
    timeout(Duration::from_secs(2), socket.next())
        .await
        .expect("timeout aguardando quadro")
        .expect("socket terminou sem enviar o quadro")
        .unwrap()
}

async fn event(socket: &mut Socket) -> Value {
    let message = frame(socket).await;
    let Message::Text(text) = message else {
        panic!("esperava quadro de texto, recebi {message:?}");
    };
    serde_json::from_str(text.as_str()).unwrap()
}

#[tokio::test]
async fn forged_identity_headers_without_a_token_are_unauthorized() {
    let url = serve_room().await;
    let mut request = url.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert(HDR_USER_ID, "u-ana".parse().unwrap());
    request
        .headers_mut()
        .insert(HDR_HANDLE, "ana".parse().unwrap());
    request
        .headers_mut()
        .insert(HDR_IS_OWNER, "true".parse().unwrap());
    denied(request).await;
}

#[tokio::test]
async fn wrong_house_and_invalid_tokens_are_unauthorized() {
    let url = serve_room().await;
    denied(signed_request(&url, "u-ana", "bia", true)).await;
    let mut request = url.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert(HDR_ROOM_TOKEN, "inválido".as_bytes().try_into().unwrap());
    denied(request).await;
}

#[tokio::test]
async fn valid_token_upgrades_and_snapshot_uses_only_signed_identity() {
    let url = serve_room().await;
    let mut request = signed_request(&url, "u-bia", "  AnA ", false);
    for (name, value) in [
        (HDR_USER_ID, "u-ana"),
        (HDR_HANDLE, "ana"),
        (HDR_DISPLAY_NAME, "Nome Forjado"),
        (HDR_AVATAR_URL, "/outra.png"),
        (HDR_IS_OWNER, "true"),
    ] {
        request.headers_mut().insert(name, value.parse().unwrap());
    }
    let mut socket = connect(request).await;
    let snapshot = event(&mut socket).await;
    assert_eq!(snapshot["type"], "snapshot");
    assert_eq!(snapshot["house_handle"], "ana");
    assert_eq!(snapshot["avatars"].as_array().unwrap().len(), 1);
    let avatar = &snapshot["avatars"][0];
    assert_eq!(avatar["user_id"], "u-bia");
    assert_eq!(avatar["handle"], "u-bia");
    assert_eq!(avatar["display_name"], "Pessoa de Teste");
    assert_eq!(avatar["avatar_url"], "/avatar.png");
    assert_eq!(avatar["is_owner"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replaced_socket_gets_error_and_close() {
    let mut tasks = tokio::task::JoinSet::new();
    for group in 0..24 {
        tasks.spawn(async move {
            let url = serve_room().await;
            for round in 0..30 {
                let round = group * 30 + round;
                timeout(Duration::from_secs(5), replacement_round(&url, round))
                    .await
                    .unwrap_or_else(|_| panic!("timeout na rodada de substituição {round}"));
            }
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap();
    }
}

async fn replacement_round(url: &str, round: usize) {
    let mut old = connect(signed_request(url, "u-ana", "ana", true)).await;
    assert_eq!(event(&mut old).await["type"], "snapshot");
    for _ in 0..8 {
        old.send(Message::text(
            r#"{"type":"chat","text":"mensagem da sessão antiga"}"#,
        ))
        .await
        .unwrap();
    }
    assert_eq!(event(&mut old).await["type"], "chat");

    let request = signed_request(url, "u-ana", "ana", true);
    let current = tokio::spawn(async move {
        let mut socket = connect(request).await;
        let snapshot = event(&mut socket).await;
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["avatars"].as_array().unwrap().len(), 1);
        socket
    });
    let error = loop {
        let event = event(&mut old).await;
        match event["type"].as_str() {
            Some("error") => break event,
            Some("chat") => assert_eq!(event["user_id"], "u-ana"),
            other => panic!("evento inesperado na rodada de substituição {round}: {other:?}"),
        }
    };
    assert_eq!(error["code"], "session_replaced");
    assert!(error["message"].is_string());
    assert!(matches!(frame(&mut old).await, Message::Close(_)));
    current.await.unwrap();
}

#[tokio::test]
async fn actor_shutdown_sends_close_to_the_socket() {
    let manager = Arc::new(Manager::new());
    let url = serve(
        Router::new()
            .route("/ws/houses/{handle}", get(ws::ws))
            .with_state(RoomState {
                manager: manager.clone(),
                room_auth_secret: ROOM_SECRET.to_vec(),
            }),
    )
    .await;
    let mut socket = connect(signed_request(&url, "u-ana", "ana", true)).await;
    assert_eq!(event(&mut socket).await["type"], "snapshot");

    let (tx, _rx) = mpsc::channel(8);
    let (house, _observer) = manager
        .join(
            "ana",
            Avatar {
                user_id: "u-bia".into(),
                handle: "bia".into(),
                display_name: "Bia".into(),
                avatar_url: String::new(),
                is_owner: false,
                x: 0,
                y: 0,
            },
            tx,
        )
        .await
        .unwrap();
    assert_eq!(event(&mut socket).await["type"], "avatar_joined");
    house.stop();
    assert!(matches!(frame(&mut socket).await, Message::Close(_)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn last_seat_race_keeps_the_winner_open_and_rejects_the_losers() {
    for round in 0..5 {
        timeout(Duration::from_secs(5), last_seat_round())
            .await
            .unwrap_or_else(|_| panic!("timeout na rodada {round}"));
    }
}

async fn last_seat_round() {
    const INCUMBENTS: usize = 6;
    const CONTENDERS: usize = 4;
    let url = serve_room().await;
    let mut incumbents = Vec::new();
    for i in 0..INCUMBENTS {
        let mut socket = connect(signed_request(&url, &format!("u-{i}"), "ana", i == 0)).await;
        let snapshot = event(&mut socket).await;
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["avatars"].as_array().unwrap().len(), i + 1);
        incumbents.push(socket);
    }
    for (i, socket) in incumbents.iter_mut().enumerate() {
        for j in i + 1..INCUMBENTS {
            let joined = event(socket).await;
            assert_eq!(joined["type"], "avatar_joined");
            assert_eq!(joined["avatar"]["user_id"], format!("u-{j}"));
        }
    }

    let barrier = Arc::new(Barrier::new(CONTENDERS));
    let mut tasks = Vec::new();
    for i in 0..CONTENDERS {
        let id = format!("candidato-{i}");
        let request = signed_request(&url, &id, "ana", false);
        let barrier = barrier.clone();
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            let mut socket = connect(request).await;
            let first = event(&mut socket).await;
            (id, socket, first)
        }));
    }
    let mut winners = Vec::new();
    let mut rejected = 0;
    for task in tasks {
        let (id, mut socket, first) = task.await.unwrap();
        match first["type"].as_str() {
            Some("snapshot") => winners.push((id, socket, first)),
            Some("error") => {
                assert_eq!(first["code"], "house_full");
                assert!(first["message"].is_string());
                assert!(matches!(frame(&mut socket).await, Message::Close(_)));
                rejected += 1;
            }
            other => panic!("esperava um snapshot ou um erro: {other:?}"),
        }
    }
    assert_eq!(winners.len(), 1);
    assert_eq!(rejected, CONTENDERS - 1);
    let (winner_id, mut winner, snapshot) = winners.pop().unwrap();
    let avatars = snapshot["avatars"].as_array().unwrap();
    let ids: HashSet<_> = avatars
        .iter()
        .map(|avatar| avatar["user_id"].as_str().unwrap())
        .collect();
    assert_eq!(avatars.len(), 7);
    assert_eq!(ids.len(), 7);
    assert!(ids.contains(winner_id.as_str()));
    assert!(avatars
        .iter()
        .any(|avatar| avatar["user_id"] == "u-0" && avatar["is_owner"] == true));
    winner
        .send(Message::text(
            json!({"type": "chat", "text": "cheguei"}).to_string(),
        ))
        .await
        .unwrap();
    let reply = event(&mut winner).await;
    assert_eq!(reply["type"], "chat");
    assert_eq!(reply["user_id"], winner_id);
    assert_eq!(reply["text"], "cheguei");
    for socket in &mut incumbents {
        let joined = event(socket).await;
        assert_eq!(joined["type"], "avatar_joined");
        assert_eq!(joined["avatar"]["user_id"], winner_id);
        assert_eq!(event(socket).await, reply);
    }
}
