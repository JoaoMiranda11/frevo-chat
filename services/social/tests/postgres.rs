use std::future::Future;
use std::time::Duration;

use frevo_social::store::{Person, Store, StoreError, User};
use sqlx::postgres::{PgConnectOptions, PgConnection, PgPool, PgPoolOptions};
use sqlx::Connection;

const ADMIN_URL: &str = "postgres://frevo:frevo@localhost:5432/frevo?sslmode=disable";

async fn with_database<F>(test: impl FnOnce(PgPool) -> F + Send + 'static)
where
    F: Future<Output = ()> + Send + 'static,
{
    let url = match std::env::var("TEST_DATABASE_ADMIN_URL") {
        Ok(url) => url,
        Err(std::env::VarError::NotPresent) => ADMIN_URL.into(),
        Err(err) => panic!("TEST_DATABASE_ADMIN_URL inválida: {err}"),
    };
    let options: PgConnectOptions = url.parse().expect("TEST_DATABASE_ADMIN_URL inválida");
    let mut admin =
        tokio::time::timeout(Duration::from_secs(5), PgConnection::connect_with(&options))
            .await
            .expect("tempo esgotado ao conectar ao Postgres; confira TEST_DATABASE_ADMIN_URL")
            .expect("não foi possível conectar ao Postgres; confira TEST_DATABASE_ADMIN_URL");

    let db: String =
        sqlx::query_scalar("SELECT 'frevo_test_' || replace(gen_random_uuid()::text, '-', '')")
            .fetch_one(&mut admin)
            .await
            .expect("gerar nome do banco de teste");
    sqlx::raw_sql(&format!("CREATE DATABASE {db}"))
        .execute(&mut admin)
        .await
        .expect("criar banco de teste");

    // A tarefa separada permite remover o banco mesmo quando uma asserção falha.
    let test_options = options.database(&db);
    let outcome = tokio::spawn(async move {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(test_options)
            .await
            .expect("conectar ao banco de teste");
        test(pool.clone()).await;
        pool.close().await;
    });
    let outcome = outcome.await;

    sqlx::raw_sql(&format!("DROP DATABASE {db} WITH (FORCE)"))
        .execute(&mut admin)
        .await
        .expect("remover banco de teste");
    if let Err(err) = outcome {
        std::panic::resume_unwind(err.into_panic());
    }
}

#[tokio::test]
#[ignore = "requer Postgres"]
async fn migrate_twice_on_empty_database() {
    with_database(|pool| async {
        exercise_migrate(pool)
            .await
            .expect("migração em banco vazio");
    })
    .await;
}

#[tokio::test]
#[ignore = "requer Postgres"]
async fn friendship_and_invite_gate_house_access() {
    with_database(|pool| async {
        exercise_access(pool).await.expect("amizade e convite");
    })
    .await;
}

#[tokio::test]
#[ignore = "requer Postgres"]
async fn concurrent_symmetric_friend_requests_create_single_row() {
    with_database(|pool| async move {
        let store = Store::new(pool.clone());
        store.migrate().await.unwrap();
        let other_pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(pool.connect_options().as_ref().clone())
            .await
            .unwrap();
        let other_store = Store::new(other_pool.clone());

        for attempt in 0..20 {
            let a = create_user(&store, &format!("ana_{attempt}")).await;
            let b = create_user(&store, &format!("bia_{attempt}")).await;
            let (a_result, b_result) = tokio::join!(
                store.request_friend(&a.id, &b.handle),
                other_store.request_friend(&b.id, &a.handle),
            );
            let (requester, recipient) = match (a_result, b_result) {
                (Ok(()), Err(StoreError::Conflict(_))) => (&a, &b),
                (Err(StoreError::Conflict(_)), Ok(())) => (&b, &a),
                results => {
                    panic!("tentativa {attempt}: esperava um sucesso e um conflito: {results:?}")
                }
            };

            let rows: Vec<(String, String, String)> = sqlx::query_as(
                r#"
                SELECT user_a::text, user_b::text, status FROM social.friendships
                WHERE (user_a, user_b) IN (($1::uuid, $2::uuid), ($2::uuid, $1::uuid))
                "#,
            )
            .bind(&a.id)
            .bind(&b.id)
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(
                rows,
                [(requester.id.clone(), recipient.id.clone(), "pending".into())]
            );

            let outgoing = store.list_friends(&requester.id).await.unwrap();
            assert_eq!(outgoing.outgoing, [person(recipient)]);
            assert!(outgoing.incoming.is_empty());
            assert!(outgoing.accepted.is_empty());

            let incoming = store.list_friends(&recipient.id).await.unwrap();
            assert_eq!(incoming.incoming, [person(requester)]);
            assert!(incoming.outgoing.is_empty());
            assert!(incoming.accepted.is_empty());
        }
        other_pool.close().await;
    })
    .await;
}

async fn create_user(store: &Store, handle: &str) -> User {
    let user = store
        .upsert_google_user(handle, &format!("{handle}@example.com"), handle, "")
        .await
        .unwrap();
    store.set_handle(&user.id, handle, handle).await.unwrap()
}

fn person(user: &User) -> Person {
    Person {
        handle: user.handle.clone(),
        display_name: user.display_name.clone(),
        avatar_url: user.avatar_url.clone(),
    }
}

#[tokio::test]
#[ignore = "requer Postgres"]
async fn migration_dedups_preexisting_symmetric_rows() {
    with_database(|pool| async move {
        sqlx::raw_sql(
            r#"
            CREATE SCHEMA social;
            CREATE TABLE social.users (
                id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
                google_sub TEXT UNIQUE NOT NULL,
                email TEXT NOT NULL,
                handle TEXT UNIQUE,
                display_name TEXT NOT NULL,
                avatar_url TEXT NOT NULL DEFAULT '',
                created_at TIMESTAMPTZ NOT NULL DEFAULT now()
            );
            CREATE TABLE social.friendships (
                user_a UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
                user_b UUID NOT NULL REFERENCES social.users(id) ON DELETE CASCADE,
                status TEXT NOT NULL CHECK (status IN ('pending', 'accepted')),
                created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
                PRIMARY KEY (user_a, user_b)
            );

            INSERT INTO social.users (id, google_sub, email, display_name)
            SELECT lpad(n::text, 32, '0')::uuid, n::text, n || '@example.com', n::text
            FROM generate_series(1, 7) AS n;

            INSERT INTO social.friendships (user_a, user_b, status, created_at)
            SELECT requester.id, recipient.id, pairs.status, pairs.created_at::timestamptz
            FROM (VALUES
                ('1', '2', 'pending',  '2026-01-01T00:00:00Z'),
                ('2', '1', 'accepted', '2026-02-01T00:00:00Z'),
                ('3', '4', 'pending',  '2026-02-01T00:00:00Z'),
                ('4', '3', 'pending',  '2026-01-01T00:00:00Z'),
                ('5', '6', 'accepted', '2026-01-01T00:00:00Z'),
                ('6', '5', 'accepted', '2026-01-01T00:00:00Z'),
                ('7', '7', 'accepted', '2026-01-01T00:00:00Z')
            ) AS pairs(user_a, user_b, status, created_at)
            JOIN social.users AS requester ON requester.google_sub = pairs.user_a
            JOIN social.users AS recipient ON recipient.google_sub = pairs.user_b;
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        Store::new(pool.clone()).migrate().await.unwrap();

        let rows: Vec<(String, String, String)> = sqlx::query_as(
            r#"
            SELECT requester.google_sub, recipient.google_sub, f.status
            FROM social.friendships AS f
            JOIN social.users AS requester ON requester.id = f.user_a
            JOIN social.users AS recipient ON recipient.id = f.user_b
            ORDER BY requester.google_sub
            "#,
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            [
                ("2".into(), "1".into(), "accepted".into()),
                ("4".into(), "3".into(), "pending".into()),
                ("5".into(), "6".into(), "accepted".into()),
            ],
        );

        let index_exists: bool =
            sqlx::query_scalar("SELECT to_regclass('social.friendships_pair_unique') IS NOT NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(index_exists, "índice único de amizades ausente");

        for (requester, recipient, expected_code) in [("1", "2", "23505"), ("7", "7", "23514")] {
            let error = sqlx::query(
                r#"
                INSERT INTO social.friendships (user_a, user_b, status)
                VALUES (lpad($1, 32, '0')::uuid, lpad($2, 32, '0')::uuid, 'pending')
                "#,
            )
            .bind(requester)
            .bind(recipient)
            .execute(&pool)
            .await
            .expect_err("o banco aceitou uma amizade inválida");
            assert_eq!(
                error
                    .as_database_error()
                    .and_then(|db| db.code())
                    .as_deref(),
                Some(expected_code),
            );
        }
    })
    .await;
}

async fn exercise_access(pool: PgPool) -> Result<(), String> {
    let store = Store::new(pool.clone());
    store.migrate().await.map_err(|err| err.to_string())?;

    let ana = store
        .upsert_google_user("sub-ana", "ana@example.com", "Ana", "")
        .await
        .map_err(|err| err.to_string())?;
    let bia = store
        .upsert_google_user("sub-bia", "bia@example.com", "Bia", "")
        .await
        .map_err(|err| err.to_string())?;
    let caio = store
        .upsert_google_user("sub-caio", "caio@example.com", "Caio", "")
        .await
        .map_err(|err| err.to_string())?;
    store
        .set_handle(&ana.id, "ana", "Ana")
        .await
        .map_err(|err| err.to_string())?;
    store
        .set_handle(&bia.id, "bia", "Bia")
        .await
        .map_err(|err| err.to_string())?;
    store
        .set_handle(&caio.id, "caio", "Caio")
        .await
        .map_err(|err| err.to_string())?;

    let denied = store
        .check_house_access(&bia.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    if denied.allowed {
        return Err("bia entrou na casa da ana antes da amizade".into());
    }

    store
        .request_friend(&bia.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    store
        .decline_friend(&ana.id, "bia")
        .await
        .map_err(|err| err.to_string())?;
    let after_decline = store
        .check_house_access(&bia.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    if after_decline.allowed {
        return Err("recusar o pedido liberou a casa".into());
    }

    store
        .request_friend(&bia.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    let pending = store
        .check_house_access(&bia.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    if pending.allowed {
        return Err("pedido pendente liberou a casa".into());
    }
    let incoming = store
        .list_friends(&ana.id)
        .await
        .map_err(|err| err.to_string())?;
    if incoming.incoming.len() != 1 || incoming.incoming[0].handle != "bia" {
        return Err(format!("pendentes recebidos: {incoming:?}"));
    }
    if !incoming.outgoing.is_empty() || !incoming.accepted.is_empty() {
        return Err("o pedido caiu na lista errada de ana".into());
    }
    let outgoing = store
        .list_friends(&bia.id)
        .await
        .map_err(|err| err.to_string())?;
    if outgoing.outgoing.len() != 1 || outgoing.outgoing[0].handle != "ana" {
        return Err(format!("pendentes enviados: {outgoing:?}"));
    }

    store
        .accept_friend(&ana.id, "bia")
        .await
        .map_err(|err| err.to_string())?;
    let accepted = store
        .check_house_access(&bia.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    if !accepted.allowed || accepted.is_owner {
        return Err("amizade aceita não liberou a casa da ana para bia".into());
    }
    let reverse = store
        .check_house_access(&ana.id, "bia")
        .await
        .map_err(|err| err.to_string())?;
    if !reverse.allowed || reverse.is_owner {
        return Err("amizade aceita não liberou a casa da bia para ana".into());
    }

    match store.request_friend(&ana.id, "ana").await {
        Err(StoreError::BadRequest(_)) => {}
        other => return Err(format!("auto-amizade: {other:?}")),
    }
    match store.request_friend(&ana.id, "ninguem").await {
        Err(StoreError::NotFound) => {}
        other => return Err(format!("apelido inexistente: {other:?}")),
    }
    match store.request_friend(&bia.id, "ana").await {
        Err(StoreError::Conflict(_)) => {}
        other => return Err(format!("já amigos: {other:?}")),
    }
    let missing = store
        .check_house_access(&bia.id, "ninguem")
        .await
        .map_err(|err| err.to_string())?;
    if missing.allowed || !missing.reason.contains("não encontrada") {
        return Err(format!("casa inexistente: {missing:?}"));
    }

    let stranger = store
        .check_house_access(&caio.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    if stranger.allowed {
        return Err("caio entrou sem amizade e sem convite".into());
    }
    store
        .create_invite(&ana.id, "caio", 24)
        .await
        .map_err(|err| err.to_string())?;
    let friends = store
        .list_friends(&ana.id)
        .await
        .map_err(|err| err.to_string())?;
    if friends.accepted.iter().any(|p| p.handle == "caio")
        || friends.incoming.iter().any(|p| p.handle == "caio")
        || friends.outgoing.iter().any(|p| p.handle == "caio")
    {
        return Err("convite virou amizade".into());
    }
    let invited = store
        .check_house_access(&caio.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    if !invited.allowed || invited.is_owner {
        return Err("convite válido não liberou a casa".into());
    }
    let sent = store
        .list_invites(&ana.id)
        .await
        .map_err(|err| err.to_string())?;
    if sent.sent.len() != 1 || sent.sent[0].handle != "caio" || !sent.received.is_empty() {
        return Err(format!("convites enviados: {sent:?}"));
    }
    let received = store
        .list_invites(&caio.id)
        .await
        .map_err(|err| err.to_string())?;
    if received.received.len() != 1
        || received.received[0].handle != "ana"
        || !received.sent.is_empty()
    {
        return Err(format!("convites recebidos: {received:?}"));
    }

    sqlx::query(
        r#"
        UPDATE social.house_invites
        SET expires_at = now() - interval '1 minute'
        WHERE house_owner_id = $1::uuid AND invited_user_id = $2::uuid
        "#,
    )
    .bind(&ana.id)
    .bind(&caio.id)
    .execute(&pool)
    .await
    .map_err(|err| err.to_string())?;
    let expired = store
        .check_house_access(&caio.id, "ana")
        .await
        .map_err(|err| err.to_string())?;
    if expired.allowed {
        return Err("convite vencido ainda libera a casa".into());
    }
    let hidden = store
        .list_invites(&ana.id)
        .await
        .map_err(|err| err.to_string())?;
    if !hidden.sent.is_empty() {
        return Err("convite vencido ainda aparece na lista".into());
    }

    store
        .create_invite(&ana.id, "caio", 1)
        .await
        .map_err(|err| err.to_string())?;
    if !store
        .check_house_access(&caio.id, "ana")
        .await
        .map_err(|err| err.to_string())?
        .allowed
    {
        return Err("convite renovado não liberou a casa".into());
    }
    store
        .revoke_invite(&ana.id, "caio")
        .await
        .map_err(|err| err.to_string())?;
    if store
        .check_house_access(&caio.id, "ana")
        .await
        .map_err(|err| err.to_string())?
        .allowed
    {
        return Err("convite revogado ainda libera a casa".into());
    }

    match store.create_invite(&ana.id, "caio", 0).await {
        Err(StoreError::BadRequest(_)) => {}
        other => return Err(format!("prazo zero: {other:?}")),
    }
    match store.create_invite(&ana.id, "caio", 24 * 7 + 1).await {
        Err(StoreError::BadRequest(_)) => {}
        other => return Err(format!("prazo acima de 7 dias: {other:?}")),
    }
    match store.create_invite(&ana.id, "ana", 24).await {
        Err(StoreError::BadRequest(_)) => {}
        other => return Err(format!("auto-convite: {other:?}")),
    }
    Ok(())
}

async fn exercise_migrate(pool: PgPool) -> Result<(), sqlx::Error> {
    let store = Store::new(pool.clone());
    store.migrate().await?;
    store.migrate().await?;

    let tables: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*) FROM information_schema.tables
        WHERE table_schema = 'social'
          AND table_name IN ('users', 'friendships', 'house_invites')
        "#,
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(tables, 3, "schema social incompleto");
    Ok(())
}
