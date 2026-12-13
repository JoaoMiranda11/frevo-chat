use axum::extract::Path;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::Router;
use frevo_auth::{
    clear_session_cookie, issue_token, random_url_token, session_cookie,
    session_from_cookie_header, verify_token, Claims, SESSION_TTL_SECS,
};
use serde::Deserialize;

use crate::store::{valid_handle, Store, StoreError, User};

const OAUTH_STATE_COOKIE: &str = "frevo_oauth_state";

#[derive(Clone)]
pub struct Config {
    pub google_client_id: String,
    pub google_client_secret: String,
    pub google_redirect_url: String,
    pub jwt_secret: Vec<u8>,
    pub cookie_secure: bool,
    pub web_origin: HeaderValue,
}

#[derive(Clone)]
struct AppState {
    store: Store,
    cfg: Config,
    http: reqwest::Client,
}

pub fn router(store: Store, cfg: Config) -> Router {
    let state = AppState {
        store,
        cfg,
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("cliente http"),
    };
    Router::new()
        .route("/healthz", get(health))
        .route("/auth/google/login", get(google_login))
        .route("/auth/google/callback", get(google_callback))
        .route("/auth/logout", post(logout))
        .route("/api/me", get(me))
        .route("/api/onboarding", post(onboarding))
        .route("/api/friends", get(list_friends).post(request_friend))
        .route("/api/friends/{handle}/accept", post(accept_friend))
        .route("/api/friends/{handle}/decline", post(decline_friend))
        .route("/api/invites", get(list_invites).post(create_invite))
        .route("/api/invites/{handle}", delete(revoke_invite))
        .route("/api/houses/{handle}/access", get(my_house_access))
        .route("/internal/house-access", get(house_access))
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    axum::Json(serde_json::json!({"status": "ok"}))
}

async fn google_login(State(state): State<AppState>) -> Response {
    if state.cfg.google_client_id.is_empty() || state.cfg.google_client_secret.is_empty() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET não configurados",
        )
            .into_response();
    }
    let Ok(oauth_state) = random_url_token(24) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "erro interno").into_response();
    };
    let qs = serde_urlencoded::to_string([
        ("client_id", state.cfg.google_client_id.as_str()),
        ("redirect_uri", state.cfg.google_redirect_url.as_str()),
        ("response_type", "code"),
        ("scope", "openid email profile"),
        ("state", oauth_state.as_str()),
        ("access_type", "online"),
    ])
    .unwrap_or_default();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        header_value(&state_cookie(&oauth_state, 300, state.cfg.cookie_secure)),
    );
    headers.insert(
        header::LOCATION,
        header_value(&format!(
            "https://accounts.google.com/o/oauth2/v2/auth?{qs}"
        )),
    );
    (StatusCode::FOUND, headers).into_response()
}

async fn google_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let cookie_state = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(state_from_cookie);
    if cookie_state.is_none()
        || q.state.is_empty()
        || cookie_state.as_deref() != Some(q.state.as_str())
    {
        return (StatusCode::BAD_REQUEST, "estado OAuth inválido").into_response();
    }
    if q.code.is_empty() {
        return (StatusCode::BAD_REQUEST, "código OAuth ausente").into_response();
    }

    let token = match exchange_code(&state, &q.code).await {
        Ok(token) => token,
        Err(_) => {
            return (StatusCode::BAD_GATEWAY, "falha ao trocar código no Google").into_response()
        }
    };
    let profile = match google_profile(&state, &token).await {
        Ok(profile) => profile,
        Err(_) => {
            return (StatusCode::BAD_GATEWAY, "falha ao consultar perfil Google").into_response()
        }
    };
    if profile.id.is_empty() {
        return (StatusCode::BAD_GATEWAY, "perfil Google inválido").into_response();
    }
    let user = match state
        .store
        .upsert_google_user(&profile.id, &profile.email, &profile.name, &profile.picture)
        .await
    {
        Ok(user) => user,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "erro ao salvar usuário").into_response()
        }
    };
    let Ok(jwt) = issue_for(&state, &user) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "erro ao emitir token").into_response();
    };

    let mut out = HeaderMap::new();
    out.append(
        header::SET_COOKIE,
        header_value(&state_cookie("", 0, state.cfg.cookie_secure)),
    );
    out.append(
        header::SET_COOKIE,
        header_value(&session_cookie(
            &jwt,
            SESSION_TTL_SECS,
            state.cfg.cookie_secure,
        )),
    );
    out.insert(header::LOCATION, state.cfg.web_origin.clone());
    (StatusCode::FOUND, out).into_response()
}

async fn logout(State(state): State<AppState>) -> impl IntoResponse {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        header_value(&clear_session_cookie(state.cfg.cookie_secure)),
    );
    (
        StatusCode::OK,
        headers,
        axum::Json(serde_json::json!({"ok": true})),
    )
}

async fn me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    match state.store.get_user_by_id(&claims.uid).await {
        Ok(user) => json_me(StatusCode::OK, &user),
        Err(_) => json_error(StatusCode::UNAUTHORIZED, "usuário não encontrado"),
    }
}

async fn onboarding(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    let body: OnboardingBody = match serde_json::from_slice(&body) {
        Ok(body) => body,
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "json inválido"),
    };
    let handle = body.handle.trim().to_lowercase();
    if !valid_handle(&handle) {
        return json_error(
            StatusCode::BAD_REQUEST,
            "apelido deve ter 3 a 20 caracteres (letras minúsculas, números ou _)",
        );
    }
    let user = match state
        .store
        .set_handle(&claims.uid, &handle, &body.display_name)
        .await
    {
        Ok(user) => user,
        Err(StoreError::HandleTaken) => {
            return json_error(StatusCode::CONFLICT, "apelido já está em uso")
        }
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "erro ao salvar apelido"),
    };
    let mut headers = HeaderMap::new();
    if let Ok(jwt) = issue_for(&state, &user) {
        headers.insert(
            header::SET_COOKIE,
            header_value(&session_cookie(
                &jwt,
                SESSION_TTL_SECS,
                state.cfg.cookie_secure,
            )),
        );
    }
    let payload = serde_json::json!({
        "user": user,
        "needs_onboarding": false,
    });
    (StatusCode::OK, headers, axum::Json(payload)).into_response()
}

async fn list_friends(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    match state.store.list_friends(&claims.uid).await {
        Ok(lists) => axum::Json(lists).into_response(),
        Err(err) => store_error(err),
    }
}

async fn request_friend(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    let Ok(body) = serde_json::from_slice::<HandleBody>(&body) else {
        return json_error(StatusCode::BAD_REQUEST, "json inválido");
    };
    match state.store.request_friend(&claims.uid, &body.handle).await {
        Ok(()) => axum::Json(serde_json::json!({"ok": true})).into_response(),
        Err(err) => store_error(err),
    }
}

async fn accept_friend(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(handle): Path<String>,
) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    match state.store.accept_friend(&claims.uid, &handle).await {
        Ok(()) => axum::Json(serde_json::json!({"ok": true})).into_response(),
        Err(err) => store_error(err),
    }
}

async fn decline_friend(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(handle): Path<String>,
) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    match state.store.decline_friend(&claims.uid, &handle).await {
        Ok(()) => axum::Json(serde_json::json!({"ok": true})).into_response(),
        Err(err) => store_error(err),
    }
}

async fn list_invites(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    match state.store.list_invites(&claims.uid).await {
        Ok(lists) => axum::Json(lists).into_response(),
        Err(err) => store_error(err),
    }
}

async fn create_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    let Ok(body) = serde_json::from_slice::<InviteBody>(&body) else {
        return json_error(StatusCode::BAD_REQUEST, "json inválido");
    };
    let hours = body.expires_in_hours.unwrap_or(24);
    match state
        .store
        .create_invite(&claims.uid, &body.handle, hours)
        .await
    {
        Ok(()) => axum::Json(serde_json::json!({"ok": true})).into_response(),
        Err(err) => store_error(err),
    }
}

async fn revoke_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(handle): Path<String>,
) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    match state.store.revoke_invite(&claims.uid, &handle).await {
        Ok(()) => axum::Json(serde_json::json!({"ok": true})).into_response(),
        Err(err) => store_error(err),
    }
}

async fn my_house_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(handle): Path<String>,
) -> Response {
    let Some(claims) = authenticate(&state, &headers) else {
        return json_error(StatusCode::UNAUTHORIZED, "não autenticado");
    };
    match state.store.check_house_access(&claims.uid, &handle).await {
        Ok(access) => axum::Json(access).into_response(),
        Err(err) => store_error(err),
    }
}

fn store_error(err: StoreError) -> Response {
    let (status, message) = match err {
        StoreError::NotFound => (StatusCode::NOT_FOUND, "não encontrado"),
        StoreError::HandleTaken => (StatusCode::CONFLICT, "apelido já está em uso"),
        StoreError::BadRequest(message) => (StatusCode::BAD_REQUEST, message),
        StoreError::Conflict(message) => (StatusCode::CONFLICT, message),
        StoreError::Db(err) => {
            tracing::error!("social: {err}");
            (StatusCode::INTERNAL_SERVER_ERROR, "erro interno")
        }
    };
    json_error(status, message)
}

async fn house_access(State(state): State<AppState>, Query(q): Query<AccessQuery>) -> Response {
    if q.user_id.is_empty() || q.house_handle.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "parâmetros obrigatórios");
    }
    match state
        .store
        .check_house_access(&q.user_id, &q.house_handle)
        .await
    {
        Ok(access) => axum::Json(access).into_response(),
        Err(_) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "erro ao checar acesso"),
    }
}

fn authenticate(state: &AppState, headers: &HeaderMap) -> Option<Claims> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = session_from_cookie_header(raw)?;
    verify_token(&state.cfg.jwt_secret, &token).ok()
}

fn issue_for(state: &AppState, user: &User) -> Result<String, frevo_auth::AuthError> {
    issue_token(
        &state.cfg.jwt_secret,
        &user.id,
        &user.handle,
        &user.display_name,
        &user.avatar_url,
        SESSION_TTL_SECS,
    )
}

async fn exchange_code(state: &AppState, code: &str) -> Result<String, ()> {
    let body = serde_urlencoded::to_string([
        ("code", code),
        ("client_id", state.cfg.google_client_id.as_str()),
        ("client_secret", state.cfg.google_client_secret.as_str()),
        ("redirect_uri", state.cfg.google_redirect_url.as_str()),
        ("grant_type", "authorization_code"),
    ])
    .map_err(|_| ())?;
    let resp = state
        .http
        .post("https://oauth2.googleapis.com/token")
        .header(
            header::CONTENT_TYPE.as_str(),
            "application/x-www-form-urlencoded",
        )
        .body(body)
        .send()
        .await
        .map_err(|_| ())?;
    if !resp.status().is_success() {
        return Err(());
    }
    let token: TokenResponse = resp.json().await.map_err(|_| ())?;
    if token.access_token.is_empty() {
        return Err(());
    }
    Ok(token.access_token)
}

async fn google_profile(state: &AppState, access_token: &str) -> Result<GoogleProfile, ()> {
    let resp = state
        .http
        .get("https://www.googleapis.com/oauth2/v2/userinfo")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|_| ())?;
    if !resp.status().is_success() {
        return Err(());
    }
    resp.json().await.map_err(|_| ())
}

fn json_me(status: StatusCode, user: &User) -> Response {
    (
        status,
        axum::Json(serde_json::json!({
            "user": user,
            "needs_onboarding": user.handle.is_empty(),
        })),
    )
        .into_response()
}

fn json_error(status: StatusCode, error: &str) -> Response {
    (status, axum::Json(serde_json::json!({"error": error}))).into_response()
}

fn state_cookie(value: &str, max_age: i64, secure: bool) -> String {
    let mut cookie =
        format!("{OAUTH_STATE_COOKIE}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax");
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

fn state_from_cookie(raw: &str) -> Option<String> {
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("frevo_oauth_state=") {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn header_value(value: &str) -> axum::http::HeaderValue {
    axum::http::HeaderValue::from_str(value).expect("cabeçalho ascii")
}

#[derive(Deserialize)]
struct CallbackQuery {
    #[serde(default)]
    code: String,
    #[serde(default)]
    state: String,
}

#[derive(Deserialize)]
struct HandleBody {
    #[serde(default)]
    handle: String,
}

#[derive(Deserialize)]
struct InviteBody {
    #[serde(default)]
    handle: String,
    expires_in_hours: Option<i64>,
}

#[derive(Deserialize)]
struct OnboardingBody {
    #[serde(default)]
    handle: String,
    #[serde(default)]
    display_name: String,
}

#[derive(Deserialize)]
struct AccessQuery {
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    house_handle: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct GoogleProfile {
    #[serde(default)]
    id: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    picture: String,
}
