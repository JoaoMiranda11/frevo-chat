//! Semeia dois usuários de desenvolvimento e imprime cookies de sessão para validar o fluxo
//! de visita sem credenciais do Google. Exemplo do Cargo: não faz parte do binário do serviço.
//!
//! Uso: `make dev-session` (exige APP_ENV=dev, DATABASE_URL e JWT_SECRET no ambiente).

use std::process::ExitCode;

use frevo_auth::config::{read_env, require_non_empty, AppEnv, ConfigError};
use frevo_auth::{issue_token, COOKIE_NAME, SESSION_TTL_SECS};
use frevo_social::store::Store;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::ConnectOptions;

const DEV_USERS: [(&str, &str, &str); 2] = [
    ("dev-ana", "dev-ana@frevo.invalid", "Ana (dev)"),
    ("dev-bia", "dev-bia@frevo.invalid", "Bia (dev)"),
];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("seed_dev_session: {err}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn run() -> anyhow::Result<()> {
    // Só roda em dev, e o valor precisa ser exatamente "dev".
    let env = AppEnv::parse(read_env("APP_ENV")?.as_deref())?;
    if env != AppEnv::Dev {
        anyhow::bail!("recusado: este utilitário só roda com APP_ENV=dev");
    }
    let db_url = read_env("DATABASE_URL")?;
    let db_url = require_non_empty("DATABASE_URL", db_url.as_deref())?;
    let secret = read_env("JWT_SECRET")?;
    let secret = require_non_empty("JWT_SECRET", secret.as_deref())?;

    let url: reqwest::Url = db_url
        .parse()
        .map_err(|_| ConfigError::new("DATABASE_URL", "informe uma URL válida do Postgres"))?;
    let options = PgConnectOptions::from_url(&url)
        .map_err(|_| ConfigError::new("DATABASE_URL", "informe uma URL válida do Postgres"))?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let store = Store::new(pool);

    for (sub, email, name) in DEV_USERS {
        // Mesma operação do callback do Google; o apelido fica vazio (e é preservado se já escolhido).
        let user = store
            .upsert_google_user(sub, email, name, "")
            .await
            .map_err(|err| anyhow::anyhow!("erro ao salvar usuário: {err}"))?;
        // Token montado como em `issue_for` (http.rs), com as claims do usuário no banco.
        let jwt = issue_token(
            secret.as_bytes(),
            &user.id,
            &user.handle,
            &user.display_name,
            &user.avatar_url,
            SESSION_TTL_SECS,
        )
        .map_err(|_| anyhow::anyhow!("erro ao emitir token"))?;
        println!("{name}\t{COOKIE_NAME}={jwt}");
    }

    eprintln!();
    eprintln!("Dica: use um perfil de navegador por usuário. Em http://localhost:5173, abra");
    eprintln!("as ferramentas de desenvolvedor, aba Application/Armazenamento, Cookies, e crie o");
    eprintln!("cookie `{COOKIE_NAME}` (domínio localhost, caminho /) com o valor após o `=`. Recarregue a página.");
    eprintln!(
        "Sem apelido, o app abre o onboarding; ao concluir, ele reemite o cookie com o apelido."
    );
    Ok(())
}
