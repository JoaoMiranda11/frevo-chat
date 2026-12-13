use std::process::ExitCode;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use frevo_auth::config::{
    read_env, validate_bind_addr, validate_room_auth_secret, validate_secret, validate_url, AppEnv,
    ConfigError,
};
use frevo_auth::{
    encode_identity, issue_room_token, normalize_house_handle, session_from_cookie_header,
    verify_token, HDR_ROOM_TOKEN,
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
    room_auth_secret: Vec<u8>,
    room_connect_timeout: Duration,
    house_access_timeout: Duration,
    http: reqwest::Client,
}

struct Config {
    addr: String,
    social_url: String,
    room_http: String,
    jwt_secret: Vec<u8>,
    room_auth_secret: Vec<u8>,
}

fn main() -> ExitCode {
    let result = load_config(read_env).and_then(run);
    if let Err(err) = result {
        eprintln!("gateway: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[tokio::main]
async fn run(cfg: Config) -> Result<(), ConfigError> {
    tracing_subscriber::fmt().with_target(false).init();
    let state = AppState {
        social_url: cfg.social_url,
        room_http: cfg.room_http,
        jwt_secret: cfg.jwt_secret,
        room_auth_secret: cfg.room_auth_secret,
        room_connect_timeout: Duration::from_secs(5),
        house_access_timeout: Duration::from_secs(5),
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .expect("cliente http"),
    };

    let listener = tokio::net::TcpListener::bind(&cfg.addr)
        .await
        .map_err(|_| ConfigError::new("GATEWAY_ADDR", "não foi possível escutar no endereço"))?;
    tracing::info!("gateway ouvindo em {}", cfg.addr);
    axum::serve(listener, router(state))
        .await
        .unwrap_or_else(|err| panic!("gateway: {err}"));
    Ok(())
}

fn load_config(
    lookup: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
) -> Result<Config, ConfigError> {
    let env = AppEnv::parse(lookup("APP_ENV")?.as_deref())?;
    let jwt_secret = String::from_utf8(validate_secret(env, lookup("JWT_SECRET")?)?)
        .expect("segredo de sessão em UTF-8");
    let room_auth_secret =
        String::from_utf8(validate_room_auth_secret(env, lookup("ROOM_AUTH_SECRET")?)?)
            .expect("segredo de admissão em UTF-8");
    if room_auth_secret.trim() == jwt_secret.trim() {
        return Err(ConfigError::new(
            "ROOM_AUTH_SECRET",
            "use um segredo diferente de JWT_SECRET",
        ));
    }

    let upstream_url = |name, default| {
        let value = env.with_dev_default(lookup(name)?, default);
        let url = validate_url(name, value.as_deref(), reqwest::Url::parse)?;
        if url.query().is_some() || url.fragment().is_some() {
            return Err(ConfigError::new(
                name,
                "informe uma URL base sem consulta ou fragmento",
            ));
        }
        Ok(String::from(url))
    };

    Ok(Config {
        jwt_secret: jwt_secret.into_bytes(),
        room_auth_secret: room_auth_secret.into_bytes(),
        social_url: upstream_url("SOCIAL_URL", "http://127.0.0.1:8081")?,
        room_http: upstream_url("ROOM_URL", "http://127.0.0.1:8082")?,
        addr: validate_bind_addr(
            "GATEWAY_ADDR",
            env.with_dev_default(lookup("GATEWAY_ADDR")?, "127.0.0.1:8787"),
        )?,
    })
}

fn router(state: AppState) -> Router {
    Router::new()
        .route(
            "/healthz",
            get(|| async { axum::Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/auth/{*path}", axum::routing::any(proxy_social))
        .route("/api/{*path}", axum::routing::any(proxy_social))
        .route("/ws/houses/{handle}", get(proxy_ws))
        .with_state(state)
}

async fn proxy_social(State(state): State<AppState>, req: Request<Body>) -> Response {
    let path = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/");
    let Some(url) = public_social_url(&state.social_url, path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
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
    let bytes = match upstream.bytes().await {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!("gateway: erro ao ler resposta do social: {err}");
            return (StatusCode::BAD_GATEWAY, "erro ao ler resposta do social").into_response();
        }
    };
    (status, out, bytes).into_response()
}

fn public_social_url(base: &str, path_and_query: &str) -> Option<reqwest::Url> {
    let base = reqwest::Url::parse(base).ok()?;
    let url = base.join(path_and_query).ok()?;
    let path = url.path();
    if url.origin() != base.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || !(path.starts_with("/api/") || path.starts_with("/auth/"))
    {
        return None;
    }

    // A normalização da URL preserva separadores codificados no caminho.
    if path
        .as_bytes()
        .windows(3)
        .any(|bytes| bytes.eq_ignore_ascii_case(b"%2f") || bytes.eq_ignore_ascii_case(b"%5c"))
    {
        return None;
    }
    Some(url)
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

    let handle = normalize_house_handle(&handle);
    if handle.is_empty() {
        return (StatusCode::BAD_REQUEST, "informe o apelido da casa").into_response();
    }
    let access = match check_house_access(&state, &claims.uid, &handle).await {
        Ok(access) => access,
        Err(err) => {
            tracing::warn!("gateway: erro ao checar acesso no social: {err}");
            return (StatusCode::BAD_GATEWAY, "erro ao validar acesso à casa").into_response();
        }
    };
    if let Some(reason) = denial_reason(&access) {
        return (StatusCode::FORBIDDEN, reason).into_response();
    }
    let room_token =
        match issue_room_token(&state.room_auth_secret, &claims, &handle, access.is_owner) {
            Ok(token) => token,
            Err(_) => {
                tracing::warn!("gateway: erro ao emitir autorização de entrada na casa");
                return (StatusCode::BAD_GATEWAY, "erro ao autorizar entrada na casa")
                    .into_response();
            }
        };

    let room_url = format!(
        "{}/ws/houses/{}",
        to_ws_base(&state.room_http),
        encode_identity(&handle)
    );
    ws.on_upgrade(move |socket| bridge(socket, room_url, room_token, state.room_connect_timeout))
        .into_response()
}

async fn bridge(
    mut socket: WebSocket,
    room_url: String,
    room_token: String,
    connect_timeout: Duration,
) {
    let connect = async {
        let mut request = room_url
            .into_client_request()
            .map_err(|err| err.to_string())?;
        let mut token = HeaderValue::from_str(&room_token).map_err(|err| err.to_string())?;
        token.set_sensitive(true);
        request.headers_mut().insert(HDR_ROOM_TOKEN, token);
        connect_async(request).await.map_err(|err| err.to_string())
    };
    let upstream = tokio::time::timeout(connect_timeout, connect)
        .await
        .map_err(|_| "tempo esgotado".to_owned())
        .and_then(|result| result);
    let upstream = match upstream {
        Ok((upstream, _)) => upstream,
        Err(err) => {
            tracing::warn!("gateway: erro ao conectar ao room: {err}");
            let error = serde_json::json!({
                "type": "error",
                "code": "room_unavailable",
                "message": "casa indisponível no momento",
            });
            let _ = socket.send(Message::Text(error.to_string().into())).await;
            let _ = socket.send(Message::Close(None)).await;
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
                    Some(Ok(UpstreamMessage::Close(_))) => {
                        let _ = client_sink.send(Message::Close(None)).await;
                        break;
                    }
                    None | Some(Err(_)) => break,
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
        .timeout(state.house_access_timeout)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    // O social informa recusas e casas inexistentes no JSON de uma resposta 200.
    if resp.status() != StatusCode::OK {
        return Err(format!("social respondeu HTTP {}", resp.status()));
    }
    resp.json().await.map_err(|e| e.to_string())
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

#[derive(Deserialize)]
struct HouseAccess {
    allowed: bool,
    is_owner: bool,
    #[serde(default)]
    reason: String,
}

fn denial_reason(access: &HouseAccess) -> Option<String> {
    if access.allowed {
        return None;
    }
    Some(if access.reason.is_empty() {
        "acesso negado".to_string()
    } else {
        access.reason.clone()
    })
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::time::Duration;

    use axum::body::Body;
    use axum::extract::{Query, WebSocketUpgrade};
    use axum::http::{header, HeaderMap, Request, StatusCode};
    use axum::response::Response;
    use axum::routing::get;
    use axum::{Router, ServiceExt};
    use frevo_auth::{
        issue_token, verify_room_token, COOKIE_NAME, HDR_AVATAR_URL, HDR_DISPLAY_NAME, HDR_HANDLE,
        HDR_IS_OWNER, HDR_ROOM_TOKEN, HDR_USER_ID,
    };
    use futures_util::StreamExt;
    use serde::Deserialize;
    use serde_json::{json, Value};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::time::timeout;
    use tokio_tungstenite::tungstenite::{
        client::IntoClientRequest, handshake::client::Request as BrowserRequest, Error, Message,
    };
    use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

    use super::{load_config, public_social_url, router, AppState};

    const JWT_SECRET: &[u8] = b"sessao-de-teste-do-gateway";
    const ROOM_SECRET: &[u8] = b"autorizacao-de-teste-do-room";
    const TEST_UPSTREAM_TIMEOUT: Duration = Duration::from_millis(200);
    type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

    #[test]
    fn dev_loads_local_defaults() {
        let cfg = load_config(|name| Ok((name == "APP_ENV").then(|| "dev".into()))).unwrap();
        assert_eq!(cfg.addr, "127.0.0.1:8787");
        assert_eq!(cfg.social_url, "http://127.0.0.1:8081/");
        assert_eq!(cfg.room_http, "http://127.0.0.1:8082/");
        assert_ne!(cfg.room_auth_secret, cfg.jwt_secret);
    }

    #[test]
    fn prod_requires_each_variable() {
        let vars = [
            ("APP_ENV", "prod"),
            ("JWT_SECRET", "0123456789abcdef0123456789abcdef"),
            ("ROOM_AUTH_SECRET", "abcdef0123456789abcdef0123456789"),
            ("SOCIAL_URL", "http://social-http:8081"),
            ("ROOM_URL", "https://room.test"),
            ("GATEWAY_ADDR", "0.0.0.0:8787"),
        ];
        let cfg = load_config(|name| {
            Ok(vars
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).into()))
        })
        .unwrap();
        assert_eq!(cfg.social_url, "http://social-http:8081/");
        assert_eq!(cfg.room_http, "https://room.test/");
        assert_eq!(cfg.addr, "0.0.0.0:8787");
        for (absent, _) in vars {
            let result = load_config(|name| {
                Ok(vars
                    .iter()
                    .find(|(key, _)| *key == name && name != absent)
                    .map(|(_, value)| (*value).into()))
            });
            assert_eq!(result.err().unwrap().variable, absent);
        }
    }

    #[test]
    fn room_auth_secret_must_differ_from_jwt_secret() {
        for (jwt_secret, room_secret) in [
            ("segredo-compartilhado", "segredo-compartilhado"),
            (" segredo-compartilhado", "segredo-compartilhado\t"),
        ] {
            let result = load_config(|name| {
                Ok(match name {
                    "APP_ENV" => Some("dev".into()),
                    "JWT_SECRET" => Some(jwt_secret.into()),
                    "ROOM_AUTH_SECRET" => Some(room_secret.into()),
                    _ => None,
                })
            });
            let err = result.err().unwrap();
            assert_eq!(err.variable, "ROOM_AUTH_SECRET");
            assert_eq!(
                err.to_string(),
                "ROOM_AUTH_SECRET: use um segredo diferente de JWT_SECRET"
            );
        }
    }

    #[test]
    fn dev_rejects_malformed_upstream_urls_and_address() {
        for (variable, value) in [
            ("SOCIAL_URL", "ftp://social"),
            ("ROOM_URL", "http://["),
            ("ROOM_URL", "https://room.test?x=y"),
            ("GATEWAY_ADDR", "0.0.0.0"),
        ] {
            let result = load_config(|name| {
                Ok(match name {
                    "APP_ENV" => Some("dev".into()),
                    name if name == variable => Some(value.into()),
                    _ => None,
                })
            });
            assert_eq!(result.err().unwrap().variable, variable);
        }
    }

    #[derive(Deserialize)]
    struct AccessQuery {
        #[serde(default)]
        house_handle: String,
        #[serde(default)]
        user_id: String,
    }

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    async fn serve_gateway(social_url: String, room_http: String) -> String {
        serve(router(AppState {
            social_url,
            room_http,
            jwt_secret: JWT_SECRET.to_vec(),
            room_auth_secret: ROOM_SECRET.to_vec(),
            room_connect_timeout: TEST_UPSTREAM_TIMEOUT,
            house_access_timeout: TEST_UPSTREAM_TIMEOUT,
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap(),
        }))
        .await
    }

    async fn authorized_social() -> String {
        serve(Router::new().route(
            "/internal/house-access",
            get(|Query(q): Query<AccessQuery>| async move {
                assert_eq!(q.user_id, "u-bia");
                assert_eq!(q.house_handle, "bia");
                axum::Json(json!({"allowed": true, "is_owner": true}))
            }),
        ))
        .await
    }

    fn browser_request(gateway_url: &str, house: &str) -> BrowserRequest {
        let url = format!(
            "ws://{}/ws/houses/{house}",
            gateway_url.strip_prefix("http://").unwrap()
        );
        let mut request = url.into_client_request().unwrap();
        let token = issue_token(JWT_SECRET, "u-bia", "bia", "Bia", "/bia.png", 60).unwrap();
        request.headers_mut().insert(
            header::COOKIE,
            format!("{COOKIE_NAME}={token}").parse().unwrap(),
        );
        request
    }

    async fn browser_socket(request: BrowserRequest) -> Socket {
        let (socket, response) = timeout(Duration::from_secs(2), connect_async(request))
            .await
            .expect("timeout aguardando upgrade do gateway")
            .unwrap();
        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        socket
    }

    async fn browser_frame(socket: &mut Socket) -> Message {
        timeout(Duration::from_secs(8), socket.next())
            .await
            .expect("timeout aguardando quadro do gateway")
            .expect("gateway encerrou sem enviar quadro")
            .unwrap()
    }

    async fn assert_access_outage(social_url: String) {
        let gateway_url = serve_gateway(social_url, String::new()).await;
        let err = timeout(
            Duration::from_secs(8),
            connect_async(browser_request(&gateway_url, "bia")),
        )
        .await
        .expect("timeout aguardando resposta do gateway")
        .unwrap_err();
        let Error::Http(response) = err else {
            panic!("esperava uma resposta HTTP do gateway: {err}");
        };
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    }

    #[test]
    fn social_url_preserves_public_namespaces_and_query() {
        for (path, expected) in [
            ("/api/me", "http://social:8081/api/me"),
            (
                "/auth/google/../google/callback?state=a%2Fb",
                "http://social:8081/auth/google/callback?state=a%2Fb",
            ),
        ] {
            let url = public_social_url("http://social:8081/", path).unwrap();
            assert_eq!(url.as_str(), expected);
        }
    }

    #[test]
    fn social_url_rejects_paths_outside_public_namespaces_and_other_origins() {
        for path in [
            "/internal/house-access",
            "/api/../internal/house-access",
            "/auth/%2e%2E/internal/house-access",
            "/api/..%2Finternal/house-access",
            "/auth/..%5Cinternal/house-access",
            "/api",
            "/apiv2/me",
            "//other:8081/api/me",
            "//user:pass@social:8081/api/me",
            "https://social:8081/api/me",
            "http://social:8082/api/me",
        ] {
            assert!(
                public_social_url("http://social:8081", path).is_none(),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn router_blocks_public_paths_that_escape_to_internal_social_routes() {
        let unexpected_calls = Arc::new(AtomicUsize::new(0));
        let calls = unexpected_calls.clone();
        let social = Router::new()
            .route("/api/me", get(|| async { StatusCode::NO_CONTENT }))
            .fallback(move || async move {
                calls.fetch_add(1, Ordering::Relaxed);
                StatusCode::OK
            });
        let mut gateway = router(AppState {
            social_url: serve(social).await,
            room_http: String::new(),
            jwt_secret: Vec::new(),
            room_auth_secret: Vec::new(),
            room_connect_timeout: TEST_UPSTREAM_TIMEOUT,
            house_access_timeout: TEST_UPSTREAM_TIMEOUT,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap(),
        });

        // Envia a URI diretamente ao roteador para preservar o caminho recebido.
        async fn request(
            gateway: &mut impl ServiceExt<Request<Body>, Response = Response, Error = Infallible>,
            path: &str,
        ) -> StatusCode {
            let req = Request::get(path).body(Body::empty()).unwrap();
            gateway.call(req).await.unwrap().status()
        }

        assert_eq!(
            request(&mut gateway, "/api/me").await,
            StatusCode::NO_CONTENT
        );
        for path in [
            "/api/../internal/house-access",
            "/api/%2e%2e/internal/house-access",
            "/api/..%2Finternal/house-access",
        ] {
            assert_eq!(
                request(&mut gateway, path).await,
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
        assert_eq!(unexpected_calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn stranger_is_denied_with_the_social_reason() {
        let reason = super::denial_reason(&super::HouseAccess {
            allowed: false,
            is_owner: false,
            reason: "apenas amigos ou convidados podem entrar nesta casa".into(),
        });
        assert_eq!(
            reason.as_deref(),
            Some("apenas amigos ou convidados podem entrar nesta casa")
        );
        assert!(super::denial_reason(&super::HouseAccess {
            allowed: true,
            is_owner: false,
            reason: String::new(),
        })
        .is_none());
        assert_eq!(
            super::denial_reason(&super::HouseAccess {
                allowed: false,
                is_owner: false,
                reason: String::new(),
            })
            .as_deref(),
            Some("acesso negado")
        );
    }

    #[tokio::test]
    async fn stranger_is_forbidden_before_the_socket_opens() {
        let social = Router::new().route(
            "/internal/house-access",
            get(|Query(q): Query<AccessQuery>| async move {
                let allowed = q.user_id == "u-bia" && q.house_handle == "amigo";
                axum::Json(serde_json::json!({
                    "allowed": allowed,
                    "is_owner": false,
                    "reason": if allowed {
                        ""
                    } else {
                        "apenas amigos ou convidados podem entrar nesta casa"
                    }
                }))
            }),
        );
        let social_url = serve(social).await;
        let secret = b"teste-secreto-gateway".to_vec();
        let state = AppState {
            social_url,
            room_http: "http://127.0.0.1:9".into(),
            jwt_secret: secret.clone(),
            room_auth_secret: ROOM_SECRET.to_vec(),
            room_connect_timeout: TEST_UPSTREAM_TIMEOUT,
            house_access_timeout: TEST_UPSTREAM_TIMEOUT,
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap(),
        };
        let gateway_url = serve(router(state)).await;
        let token = issue_token(&secret, "u-bia", "bia", "Bia", "", 3600).unwrap();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let upgrade = |handle: &str| {
            client
                .get(format!("{gateway_url}/ws/houses/{handle}"))
                .header(header::CONNECTION, "upgrade")
                .header(header::UPGRADE, "websocket")
                .header(header::SEC_WEBSOCKET_VERSION, "13")
                .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
        };

        let denied = upgrade("estranho")
            .header(header::COOKIE, format!("{COOKIE_NAME}={token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let body = denied.text().await.unwrap();
        assert!(body.contains("amigos ou convidados"));

        let allowed = upgrade("amigo")
            .header(header::COOKIE, format!("{COOKIE_NAME}={token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(allowed.status(), StatusCode::SWITCHING_PROTOCOLS);

        let anonymous = upgrade("amigo").send().await.unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn social_internal_error_or_invalid_json_is_a_bad_gateway() {
        for status in [StatusCode::INTERNAL_SERVER_ERROR, StatusCode::OK] {
            let social = Router::new().route(
                "/internal/house-access",
                get(move || async move { (status, "resposta sem decisão de acesso") }),
            );
            assert_access_outage(serve(social).await).await;
        }
    }

    #[tokio::test]
    async fn social_transport_error_is_a_bad_gateway() {
        let social = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", social.local_addr().unwrap());
        tokio::spawn(async move {
            let (socket, _) = social.accept().await.unwrap();
            drop(socket);
        });
        assert_access_outage(url).await;
    }

    #[tokio::test]
    async fn social_timeout_is_a_bad_gateway() {
        let social = Router::new().route(
            "/internal/house-access",
            get(std::future::pending::<StatusCode>),
        );
        assert_access_outage(serve(social).await).await;
    }

    #[tokio::test]
    async fn truncated_social_response_body_is_a_bad_gateway() {
        let social = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let social_url = format!("http://{}", social.local_addr().unwrap());
        tokio::spawn(async move {
            let (socket, _) = social.accept().await.unwrap();
            let mut request = BufReader::new(socket);
            loop {
                let mut line = String::new();
                assert!(request.read_line(&mut line).await.unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
            }
            let mut socket = request.into_inner();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\ncurto")
                .await
                .unwrap();
            socket.shutdown().await.unwrap();
        });
        let gateway_url = serve_gateway(social_url, String::new()).await;
        let response = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap()
            .get(format!("{gateway_url}/api/me"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            response.text().await.unwrap(),
            "erro ao ler resposta do social"
        );
    }

    #[tokio::test]
    async fn room_receives_only_signed_admission_and_gateway_forwards_close() {
        const FORGED_TOKEN: &str = "token-forjado-pelo-cliente";
        let room = Router::new().route(
            "/ws/houses/bia",
            get(|headers: HeaderMap, ws: WebSocketUpgrade| async move {
                for name in [
                    HDR_USER_ID,
                    HDR_HANDLE,
                    HDR_DISPLAY_NAME,
                    HDR_AVATAR_URL,
                    HDR_IS_OWNER,
                ] {
                    assert!(!headers.contains_key(name));
                }
                assert!(!headers.contains_key(header::COOKIE));
                assert_eq!(headers.get_all(HDR_ROOM_TOKEN).iter().count(), 1);
                let token = headers[HDR_ROOM_TOKEN].to_str().unwrap();
                assert_ne!(token, FORGED_TOKEN);
                let claims = verify_room_token(ROOM_SECRET, token, "bia").unwrap();
                assert_eq!(claims.uid, "u-bia");
                assert_eq!(claims.handle, "bia");
                assert_eq!(claims.name, "Bia");
                assert_eq!(claims.avatar_url, "/bia.png");
                assert_eq!(claims.house_handle, "bia");
                assert!(claims.is_owner);
                ws.on_upgrade(|mut socket| async move {
                    socket
                        .send(super::Message::Text(
                            json!({"type": "snapshot"}).to_string().into(),
                        ))
                        .await
                        .unwrap();
                    socket.send(super::Message::Close(None)).await.unwrap();
                })
            }),
        );
        let gateway_url = serve_gateway(authorized_social().await, serve(room).await).await;
        let mut request = browser_request(&gateway_url, "%20BiA%20");
        for (name, value) in [
            (HDR_USER_ID, "u-forjado"),
            (HDR_HANDLE, "apelido-forjado"),
            (HDR_IS_OWNER, "false"),
            (HDR_ROOM_TOKEN, FORGED_TOKEN),
        ] {
            request.headers_mut().insert(name, value.parse().unwrap());
        }
        let mut socket = browser_socket(request).await;
        let frame = browser_frame(&mut socket).await;
        let snapshot: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        assert_eq!(snapshot["type"], "snapshot");
        assert!(matches!(
            browser_frame(&mut socket).await,
            Message::Close(_)
        ));
    }

    async fn assert_room_unavailable(room_url: String) {
        let gateway_url = serve_gateway(authorized_social().await, room_url).await;
        let mut socket = browser_socket(browser_request(&gateway_url, "%20BiA%20")).await;
        let frame = browser_frame(&mut socket).await;
        let error: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        assert_eq!(error["type"], "error");
        assert_eq!(error["code"], "room_unavailable");
        assert!(error["message"].is_string());
        assert!(matches!(
            browser_frame(&mut socket).await,
            Message::Close(_)
        ));
    }

    #[tokio::test]
    async fn room_rejection_sends_an_error_and_closes_the_socket() {
        let room = Router::new().route(
            "/ws/houses/bia",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        );
        assert_room_unavailable(serve(room).await).await;
    }

    #[tokio::test]
    async fn room_timeout_sends_an_error_and_closes_the_socket() {
        let room = Router::new().route("/ws/houses/bia", get(std::future::pending::<StatusCode>));
        assert_room_unavailable(serve(room).await).await;
    }
}
