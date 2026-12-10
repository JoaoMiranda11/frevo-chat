use std::time::Duration;

use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use frevo_auth::{
    encode_identity, session_from_cookie_header, verify_token, Claims, HDR_AVATAR_URL,
    HDR_DISPLAY_NAME, HDR_HANDLE, HDR_IS_OWNER, HDR_USER_ID,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio_tungstenite::{
    connect_async, tungstenite::client::IntoClientRequest, tungstenite::Message as UpstreamMessage,
};

#[derive(Clone)]
struct AppState {
    social_url: String,
    room_http: String,
    jwt_secret: Vec<u8>,
    http: reqwest::Client,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    let addr = env_or("GATEWAY_ADDR", "127.0.0.1:8080");
    let social_url = env_or("SOCIAL_URL", "http://127.0.0.1:8081");
    let room_http = env_or("ROOM_URL", "http://127.0.0.1:8082");
    let state = AppState {
        social_url,
        room_http,
        jwt_secret: env_or("JWT_SECRET", "troque-este-segredo-em-producao").into_bytes(),
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .expect("cliente http"),
    };

    let app = Router::new()
        .route(
            "/healthz",
            get(|| async { axum::Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/auth/{*path}", axum::routing::any(proxy_social))
        .route("/api/{*path}", axum::routing::any(proxy_social))
        .route("/ws/houses/{handle}", get(proxy_ws))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|err| panic!("gateway: não foi possível escutar em {addr}: {err}"));
    tracing::info!("gateway ouvindo em {addr}");
    axum::serve(listener, app)
        .await
        .unwrap_or_else(|err| panic!("gateway: {err}"));
}

async fn proxy_social(State(state): State<AppState>, req: Request<Body>) -> Response {
    let path = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/");
    let url = format!("{}{path}", state.social_url.trim_end_matches('/'));
    let method = reqwest::Method::from_bytes(req.method().as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let mut headers = HeaderMap::new();
    for name in [header::COOKIE, header::CONTENT_TYPE, header::ACCEPT] {
        if let Some(value) = req.headers().get(&name) {
            headers.insert(name, value.clone());
        }
    }
    let body = match axum::body::to_bytes(req.into_body(), 1024 * 1024).await {
        Ok(body) => body,
        Err(_) => return (StatusCode::BAD_REQUEST, "corpo inválido").into_response(),
    };

    let upstream = match state
        .http
        .request(method, url)
        .headers(headers)
        .body(body)
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => {
            tracing::warn!("gateway: social indisponível: {err}");
            return (StatusCode::BAD_GATEWAY, "social indisponível").into_response();
        }
    };

    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out = HeaderMap::new();
    if let Some(value) = upstream.headers().get(header::CONTENT_TYPE) {
        if let Ok(value) = HeaderValue::from_bytes(value.as_bytes()) {
            out.insert(header::CONTENT_TYPE, value);
        }
    }
    if let Some(value) = upstream.headers().get(header::LOCATION) {
        if let Ok(value) = HeaderValue::from_bytes(value.as_bytes()) {
            out.insert(header::LOCATION, value);
        }
    }
    for value in upstream.headers().get_all(header::SET_COOKIE) {
        if let Ok(value) = HeaderValue::from_bytes(value.as_bytes()) {
            out.append(header::SET_COOKIE, value);
        }
    }
    let bytes = upstream.bytes().await.unwrap_or_default();
    (status, out, bytes).into_response()
}

async fn proxy_ws(
    State(state): State<AppState>,
    Path(handle): Path<String>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let Some(token) = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(session_from_cookie_header)
    else {
        return (StatusCode::UNAUTHORIZED, "não autenticado").into_response();
    };
    let claims = match verify_token(&state.jwt_secret, &token) {
        Ok(claims) => claims,
        Err(_) => return (StatusCode::UNAUTHORIZED, "sessão inválida").into_response(),
    };
    if claims.handle.is_empty() {
        return (
            StatusCode::FORBIDDEN,
            "finalize o primeiro acesso antes de entrar numa casa",
        )
            .into_response();
    }

    let access = match check_house_access(&state, &claims.uid, &handle).await {
        Ok(access) => access,
        Err(err) => {
            tracing::warn!("gateway: erro ao checar acesso no social: {err}");
            return (StatusCode::BAD_GATEWAY, "erro ao validar acesso à casa").into_response();
        }
    };
    if !access.allowed {
        let reason = if access.reason.is_empty() {
            "acesso negado".to_string()
        } else {
            access.reason
        };
        return (StatusCode::FORBIDDEN, reason).into_response();
    }

    let room_url = format!(
        "{}/ws/houses/{}",
        to_ws_base(&state.room_http),
        urlencoding_path(&handle)
    );
    ws.on_upgrade(move |socket| bridge(socket, room_url, claims, access.is_owner))
        .into_response()
}

async fn bridge(socket: WebSocket, room_url: String, claims: Claims, is_owner: bool) {
    let mut request = match room_url.into_client_request() {
        Ok(request) => request,
        Err(_) => return,
    };
    let headers = request.headers_mut();
    insert_identity(headers, HDR_USER_ID, &claims.uid);
    insert_identity(headers, HDR_HANDLE, &claims.handle);
    insert_identity(headers, HDR_DISPLAY_NAME, &claims.name);
    insert_identity(headers, HDR_AVATAR_URL, &claims.avatar_url);
    if is_owner {
        if let Ok(value) = HeaderValue::from_str("true") {
            headers.insert(HDR_IS_OWNER, value);
        }
    }

    let upstream = match connect_async(request).await {
        Ok((upstream, _)) => upstream,
        Err(err) => {
            tracing::warn!("gateway: room recusou o websocket: {err}");
            return;
        }
    };

    let (mut client_sink, mut client_stream) = socket.split();
    let (mut room_sink, mut room_stream) = upstream.split();
    loop {
        tokio::select! {
            incoming = client_stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if room_sink.send(UpstreamMessage::text(text.as_str())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            incoming = room_stream.next() => {
                match incoming {
                    Some(Ok(UpstreamMessage::Text(text))) => {
                        if client_sink.send(Message::Text(text.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(UpstreamMessage::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
}

async fn check_house_access(
    state: &AppState,
    user_id: &str,
    house_handle: &str,
) -> Result<HouseAccess, String> {
    let qs = serde_urlencoded::to_string([("user_id", user_id), ("house_handle", house_handle)])
        .map_err(|e| e.to_string())?;
    let url = format!(
        "{}/internal/house-access?{qs}",
        state.social_url.trim_end_matches('/')
    );
    let resp = state
        .http
        .get(url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if resp.status() != reqwest::StatusCode::OK {
        return Ok(HouseAccess {
            allowed: false,
            is_owner: false,
            reason: "acesso negado".into(),
        });
    }
    resp.json().await.map_err(|e| e.to_string())
}

fn insert_identity(headers: &mut HeaderMap, name: &'static str, value: &str) {
    if value.is_empty() {
        return;
    }
    let encoded = encode_identity(value);
    if let Ok(value) = HeaderValue::from_str(&encoded) {
        headers.insert(name, value);
    }
}

fn to_ws_base(http_base: &str) -> String {
    let trimmed = http_base.trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        trimmed.to_string()
    }
}

fn urlencoding_path(value: &str) -> String {
    encode_identity(value)
}

#[derive(Deserialize)]
struct HouseAccess {
    allowed: bool,
    is_owner: bool,
    #[serde(default)]
    reason: String,
}

fn env_or(key: &str, fallback: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}
