use std::collections::HashSet;
use std::time::Duration;

use frevo_auth::{
    issue_room_token, Claims, HDR_AVATAR_URL, HDR_DISPLAY_NAME, HDR_HANDLE, HDR_IS_OWNER,
    HDR_ROOM_TOKEN, HDR_USER_ID,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{
    client::IntoClientRequest, handshake::client::Request, http::StatusCode, Error, Message,
};
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

const ROOM_SECRET: &[u8] = b"segredo-da-sala-de-teste";
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn serve_room() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, frevo_room::router(ROOM_SECRET.to_vec()))
            .await
            .unwrap();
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
    let (socket, response) = timeout(Duration::from_secs(2), connect_async(request))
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
    let Message::Text(text) = frame(socket).await else {
        panic!("esperava quadro de texto");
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

#[tokio::test]
async fn replaced_socket_gets_error_and_close() {
    let url = serve_room().await;
    let mut old = connect(signed_request(&url, "u-ana", "ana", true)).await;
    assert_eq!(event(&mut old).await["type"], "snapshot");
    let mut current = connect(signed_request(&url, "u-ana", "ana", true)).await;
    assert_eq!(
        event(&mut current).await["avatars"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let error = event(&mut old).await;
    assert_eq!(error["type"], "error");
    assert_eq!(error["code"], "session_replaced");
    assert!(error["message"].is_string());
    assert!(matches!(frame(&mut old).await, Message::Close(_)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn last_seat_race_keeps_the_winner_open_and_rejects_the_loser() {
    let url = serve_room().await;
    let mut incumbents = Vec::new();
    for i in 0..6 {
        let mut socket = connect(signed_request(&url, &format!("u-{i}"), "ana", i == 0)).await;
        let snapshot = event(&mut socket).await;
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["avatars"].as_array().unwrap().len(), i + 1);
        incumbents.push(socket);
    }

    let (mut first, mut second) = tokio::join!(
        connect(signed_request(&url, "u-primeiro", "ana", false)),
        connect(signed_request(&url, "u-segundo", "ana", false)),
    );
    let (first_event, second_event) = tokio::join!(event(&mut first), event(&mut second));
    let (winner, winner_id, snapshot, loser, error) =
        match (first_event["type"].as_str(), second_event["type"].as_str()) {
            (Some("snapshot"), Some("error")) => (
                &mut first,
                "u-primeiro",
                first_event,
                &mut second,
                second_event,
            ),
            (Some("error"), Some("snapshot")) => (
                &mut second,
                "u-segundo",
                second_event,
                &mut first,
                first_event,
            ),
            other => panic!("esperava um snapshot e um erro: {other:?}"),
        };
    let avatars = snapshot["avatars"].as_array().unwrap();
    let ids: HashSet<_> = avatars
        .iter()
        .map(|avatar| avatar["user_id"].as_str().unwrap())
        .collect();
    assert_eq!(avatars.len(), 7);
    assert_eq!(ids.len(), 7);
    assert!(ids.contains(winner_id));
    assert!(avatars
        .iter()
        .any(|avatar| avatar["user_id"] == "u-0" && avatar["is_owner"] == true));
    assert_eq!(error["code"], "house_full");
    assert!(error["message"].is_string());
    assert!(matches!(frame(loser).await, Message::Close(_)));

    winner
        .send(Message::text(
            json!({"type": "chat", "text": "cheguei"}).to_string(),
        ))
        .await
        .unwrap();
    let reply = event(winner).await;
    assert_eq!(reply["type"], "chat");
    assert_eq!(reply["user_id"], winner_id);
    assert_eq!(reply["text"], "cheguei");
}
