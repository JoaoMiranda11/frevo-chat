mod http;
mod store;

use http::Config;
use store::Store;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_target(false).init();

    let db_url = env_or(
        "DATABASE_URL",
        "postgres://frevo:frevo@localhost:5432/frevo?sslmode=disable",
    );
    let addr = env_or("SOCIAL_ADDR", "127.0.0.1:8081");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await?;
    let store = Store::new(pool);
    store.migrate().await?;

    let cfg = Config {
        google_client_id: std::env::var("GOOGLE_CLIENT_ID").unwrap_or_default(),
        google_client_secret: std::env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default(),
        google_redirect_url: env_or(
            "GOOGLE_REDIRECT_URL",
            "http://localhost:8787/auth/google/callback",
        ),
        jwt_secret: env_or("JWT_SECRET", "troque-este-segredo-em-producao").into_bytes(),
        cookie_secure: std::env::var("COOKIE_SECURE").ok().as_deref() == Some("true"),
        web_origin: env_or("WEB_ORIGIN", "http://localhost:5173"),
    };

    let app = http::router(store, cfg);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("social ouvindo em {addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

fn env_or(key: &str, fallback: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}
