use serde::Serialize;
use sqlx::postgres::PgPool;

#[derive(Debug)]
pub enum StoreError {
    HandleTaken,
    NotFound,
    BadRequest(&'static str),
    Conflict(&'static str),
    Db(sqlx::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::HandleTaken => write!(f, "apelido já está em uso"),
            StoreError::NotFound => write!(f, "usuário não encontrado"),
            StoreError::BadRequest(msg) | StoreError::Conflict(msg) => write!(f, "{msg}"),
            StoreError::Db(err) => write!(f, "banco: {err}"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: String,
    pub email: String,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: String,
}

#[derive(Debug, Serialize)]
pub struct HouseAccess {
    pub allowed: bool,
    pub is_owner: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Person {
    pub handle: String,
    pub display_name: String,
    pub avatar_url: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct FriendLists {
    pub incoming: Vec<Person>,
    pub outgoing: Vec<Person>,
    pub accepted: Vec<Person>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Invite {
    pub handle: String,
    pub display_name: String,
    pub expires_at: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct InviteLists {
    pub sent: Vec<Invite>,
    pub received: Vec<Invite>,
}

#[derive(Clone)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn migrate(&self) -> Result<(), sqlx::Error> {
        // Protocolo simples: CREATE não pode ir em statement preparado.
        sqlx::raw_sql(include_str!("../migrations/001_init.sql"))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn upsert_google_user(
        &self,
        sub: &str,
        email: &str,
        display_name: &str,
        avatar_url: &str,
    ) -> Result<User, StoreError> {
        let row = sqlx::query(
            r#"
            INSERT INTO social.users (google_sub, email, display_name, avatar_url)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (google_sub) DO UPDATE
              SET email = EXCLUDED.email,
                  avatar_url = CASE WHEN social.users.avatar_url = '' THEN EXCLUDED.avatar_url ELSE social.users.avatar_url END
            RETURNING id::text AS id, email, handle, display_name, avatar_url
            "#,
        )
        .bind(sub)
        .bind(email)
        .bind(display_name)
        .bind(avatar_url)
        .fetch_one(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        user_from_row(&row)
    }

    pub async fn get_user_by_id(&self, id: &str) -> Result<User, StoreError> {
        let row = sqlx::query(
            r#"
            SELECT id::text AS id, email, handle, display_name, avatar_url
            FROM social.users
            WHERE id = $1::uuid
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        match row {
            Some(row) => user_from_row(&row),
            None => Err(StoreError::NotFound),
        }
    }

    pub async fn set_handle(
        &self,
        user_id: &str,
        handle: &str,
        display_name: &str,
    ) -> Result<User, StoreError> {
        let handle = handle.trim().to_lowercase();
        let display_name = display_name.trim();
        let result = sqlx::query(
            r#"
            UPDATE social.users
            SET handle = $2,
                display_name = CASE WHEN $3 <> '' THEN $3 ELSE display_name END
            WHERE id = $1::uuid
            RETURNING id::text AS id, email, handle, display_name, avatar_url
            "#,
        )
        .bind(user_id)
        .bind(handle)
        .bind(display_name)
        .fetch_optional(&self.pool)
        .await;

        match result {
            Ok(Some(row)) => user_from_row(&row),
            Ok(None) => Err(StoreError::NotFound),
            Err(err) if is_unique(&err) => Err(StoreError::HandleTaken),
            Err(err) => Err(StoreError::Db(err)),
        }
    }

    pub async fn check_house_access(
        &self,
        user_id: &str,
        house_handle: &str,
    ) -> Result<HouseAccess, StoreError> {
        let house_handle = house_handle.trim().to_lowercase();
        let owner_id: Option<String> =
            sqlx::query_scalar("SELECT id::text FROM social.users WHERE handle = $1")
                .bind(&house_handle)
                .fetch_optional(&self.pool)
                .await
                .map_err(StoreError::Db)?;
        let Some(owner_id) = owner_id else {
            return Ok(HouseAccess {
                allowed: false,
                is_owner: false,
                reason: "casa não encontrada".into(),
            });
        };
        if owner_id == user_id {
            return Ok(HouseAccess {
                allowed: true,
                is_owner: true,
                reason: String::new(),
            });
        }

        let is_friend: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM social.friendships
                WHERE status = 'accepted'
                  AND ((user_a = $1::uuid AND user_b = $2::uuid) OR (user_a = $2::uuid AND user_b = $1::uuid))
            )
            "#,
        )
        .bind(&owner_id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        if is_friend {
            return Ok(HouseAccess {
                allowed: true,
                is_owner: false,
                reason: String::new(),
            });
        }

        let is_invited: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM social.house_invites
                WHERE house_owner_id = $1::uuid
                  AND invited_user_id = $2::uuid
                  AND expires_at > now()
            )
            "#,
        )
        .bind(&owner_id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        if is_invited {
            return Ok(HouseAccess {
                allowed: true,
                is_owner: false,
                reason: String::new(),
            });
        }

        Ok(HouseAccess {
            allowed: false,
            is_owner: false,
            reason: "apenas amigos ou convidados podem entrar nesta casa".into(),
        })
    }

    pub async fn request_friend(&self, user_id: &str, handle: &str) -> Result<(), StoreError> {
        let other = self.user_id_by_handle(handle).await?;
        if other == user_id {
            return Err(StoreError::BadRequest("não dá para adicionar a si mesmo"));
        }
        if let Some((requester, status)) = self.friendship_between(user_id, &other).await? {
            return Err(match (status.as_str(), requester == user_id) {
                ("accepted", _) => StoreError::Conflict("vocês já são amigos"),
                ("pending", true) => StoreError::Conflict("pedido já enviado"),
                ("pending", false) => StoreError::Conflict("essa pessoa já te enviou um pedido"),
                _ => StoreError::Conflict("amizade já existe"),
            });
        }
        sqlx::query(
            r#"
            INSERT INTO social.friendships (user_a, user_b, status)
            VALUES ($1::uuid, $2::uuid, 'pending')
            "#,
        )
        .bind(user_id)
        .bind(other)
        .execute(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        Ok(())
    }

    pub async fn accept_friend(&self, user_id: &str, handle: &str) -> Result<(), StoreError> {
        let other = self.user_id_by_handle(handle).await?;
        let updated = sqlx::query(
            r#"
            UPDATE social.friendships
            SET status = 'accepted'
            WHERE user_a = $2::uuid AND user_b = $1::uuid AND status = 'pending'
            "#,
        )
        .bind(user_id)
        .bind(other)
        .execute(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    pub async fn decline_friend(&self, user_id: &str, handle: &str) -> Result<(), StoreError> {
        let other = self.user_id_by_handle(handle).await?;
        let deleted = sqlx::query(
            r#"
            DELETE FROM social.friendships
            WHERE status = 'pending'
              AND ((user_a = $1::uuid AND user_b = $2::uuid) OR (user_a = $2::uuid AND user_b = $1::uuid))
            "#,
        )
        .bind(user_id)
        .bind(other)
        .execute(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        if deleted.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    pub async fn list_friends(&self, user_id: &str) -> Result<FriendLists, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT
                CASE
                    WHEN f.status = 'accepted' THEN 'accepted'
                    WHEN f.user_a = $1::uuid THEN 'outgoing'
                    ELSE 'incoming'
                END AS bucket,
                u.handle,
                u.display_name,
                u.avatar_url
            FROM social.friendships f
            JOIN social.users u
              ON u.id = CASE WHEN f.user_a = $1::uuid THEN f.user_b ELSE f.user_a END
            WHERE f.user_a = $1::uuid OR f.user_b = $1::uuid
            ORDER BY u.handle
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(StoreError::Db)?;

        use sqlx::Row;
        let mut lists = FriendLists {
            incoming: Vec::new(),
            outgoing: Vec::new(),
            accepted: Vec::new(),
        };
        for row in rows {
            let person = person_from_row(&row)?;
            let bucket: String = row.try_get("bucket").map_err(StoreError::Db)?;
            match bucket.as_str() {
                "accepted" => lists.accepted.push(person),
                "outgoing" => lists.outgoing.push(person),
                _ => lists.incoming.push(person),
            }
        }
        Ok(lists)
    }

    pub async fn create_invite(
        &self,
        owner_id: &str,
        handle: &str,
        hours: i64,
    ) -> Result<(), StoreError> {
        if !(1..=24 * 7).contains(&hours) {
            return Err(StoreError::BadRequest(
                "o convite dura entre 1 hora e 7 dias",
            ));
        }
        let invited = self.user_id_by_handle(handle).await?;
        if invited == owner_id {
            return Err(StoreError::BadRequest("não dá para convidar a si mesmo"));
        }
        sqlx::query(
            r#"
            INSERT INTO social.house_invites (house_owner_id, invited_user_id, expires_at)
            VALUES ($1::uuid, $2::uuid, now() + ($3::int * interval '1 hour'))
            ON CONFLICT (house_owner_id, invited_user_id)
            DO UPDATE SET expires_at = EXCLUDED.expires_at
            "#,
        )
        .bind(owner_id)
        .bind(invited)
        .bind(hours as i32)
        .execute(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        Ok(())
    }

    pub async fn revoke_invite(&self, owner_id: &str, handle: &str) -> Result<(), StoreError> {
        let invited = self.user_id_by_handle(handle).await?;
        let deleted = sqlx::query(
            r#"
            DELETE FROM social.house_invites
            WHERE house_owner_id = $1::uuid AND invited_user_id = $2::uuid
            "#,
        )
        .bind(owner_id)
        .bind(invited)
        .execute(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        if deleted.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    pub async fn list_invites(&self, user_id: &str) -> Result<InviteLists, StoreError> {
        let sent = self
            .invites_where(
                "i.house_owner_id = $1::uuid AND i.invited_user_id = u.id",
                user_id,
            )
            .await?;
        let received = self
            .invites_where(
                "i.invited_user_id = $1::uuid AND i.house_owner_id = u.id",
                user_id,
            )
            .await?;
        Ok(InviteLists { sent, received })
    }

    async fn invites_where(&self, join_on: &str, user_id: &str) -> Result<Vec<Invite>, StoreError> {
        let sql = format!(
            r#"
            SELECT u.handle, u.display_name, u.avatar_url,
                   to_char(i.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') AS expires_at
            FROM social.house_invites i
            JOIN social.users u ON {join_on}
            WHERE i.expires_at > now()
            ORDER BY u.handle
            "#
        );
        let rows = sqlx::query(&sql)
            .bind(user_id)
            .fetch_all(&self.pool)
            .await
            .map_err(StoreError::Db)?;
        rows.iter().map(invite_from_row).collect()
    }

    async fn user_id_by_handle(&self, handle: &str) -> Result<String, StoreError> {
        let handle = handle.trim().to_lowercase();
        sqlx::query_scalar("SELECT id::text FROM social.users WHERE handle = $1")
            .bind(handle)
            .fetch_optional(&self.pool)
            .await
            .map_err(StoreError::Db)?
            .ok_or(StoreError::NotFound)
    }

    async fn friendship_between(
        &self,
        user_id: &str,
        other_id: &str,
    ) -> Result<Option<(String, String)>, StoreError> {
        let row = sqlx::query(
            r#"
            SELECT user_a::text AS user_a, status
            FROM social.friendships
            WHERE (user_a = $1::uuid AND user_b = $2::uuid)
               OR (user_a = $2::uuid AND user_b = $1::uuid)
            "#,
        )
        .bind(user_id)
        .bind(other_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(StoreError::Db)?;
        match row {
            Some(row) => {
                use sqlx::Row;
                Ok(Some((
                    row.try_get("user_a").map_err(StoreError::Db)?,
                    row.try_get("status").map_err(StoreError::Db)?,
                )))
            }
            None => Ok(None),
        }
    }
}

fn user_from_row(row: &sqlx::postgres::PgRow) -> Result<User, StoreError> {
    use sqlx::Row;
    Ok(User {
        id: row.try_get("id").map_err(StoreError::Db)?,
        email: row.try_get("email").map_err(StoreError::Db)?,
        handle: row
            .try_get::<Option<String>, _>("handle")
            .map_err(StoreError::Db)?
            .unwrap_or_default(),
        display_name: row.try_get("display_name").map_err(StoreError::Db)?,
        avatar_url: row.try_get("avatar_url").map_err(StoreError::Db)?,
    })
}

fn person_from_row(row: &sqlx::postgres::PgRow) -> Result<Person, StoreError> {
    use sqlx::Row;
    Ok(Person {
        handle: row
            .try_get::<Option<String>, _>("handle")
            .map_err(StoreError::Db)?
            .unwrap_or_default(),
        display_name: row.try_get("display_name").map_err(StoreError::Db)?,
        avatar_url: row.try_get("avatar_url").map_err(StoreError::Db)?,
    })
}

fn invite_from_row(row: &sqlx::postgres::PgRow) -> Result<Invite, StoreError> {
    use sqlx::Row;
    let person = person_from_row(row)?;
    Ok(Invite {
        handle: person.handle,
        display_name: person.display_name,
        expires_at: row.try_get("expires_at").map_err(StoreError::Db)?,
    })
}

fn is_unique(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .and_then(|db| db.code())
        .is_some_and(|code| code == "23505")
}

pub fn valid_handle(handle: &str) -> bool {
    let len = handle.chars().count();
    (3..=20).contains(&len)
        && handle
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    use sqlx::postgres::{PgConnection, PgPoolOptions};
    use sqlx::Connection;

    use super::*;

    const ADMIN_URL: &str = "postgres://frevo:frevo@127.0.0.1:5432/postgres";

    #[test]
    fn handle_rules() {
        assert!(valid_handle("joao_frevo"));
        assert!(!valid_handle("Jo"));
        assert!(!valid_handle("ab"));
        assert!(!valid_handle("com espaço"));
    }

    #[tokio::test]
    async fn migrate_twice_on_empty_database() {
        if !postgres_port_open() {
            eprintln!("skip migrate_twice_on_empty_database: Postgres não está em 127.0.0.1:5432");
            return;
        }

        let mut admin = PgConnection::connect(ADMIN_URL)
            .await
            .expect("Postgres respondeu na porta, mas a conexão admin falhou");
        let db = format!("frevo_migrate_{}", std::process::id());
        let outcome = exercise_migrate(&db).await;
        let _ = sqlx::raw_sql(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{db}' AND pid <> pg_backend_pid()"
        ))
        .execute(&mut admin)
        .await;
        let _ = sqlx::raw_sql(&format!("DROP DATABASE IF EXISTS {db}"))
            .execute(&mut admin)
            .await;
        outcome.expect("migração em banco vazio");
    }

    #[tokio::test]
    async fn friendship_and_invite_gate_house_access() {
        if !postgres_port_open() {
            eprintln!(
                "skip friendship_and_invite_gate_house_access: Postgres não está em 127.0.0.1:5432"
            );
            return;
        }

        let mut admin = PgConnection::connect(ADMIN_URL)
            .await
            .expect("Postgres respondeu na porta, mas a conexão admin falhou");
        let db = format!("frevo_access_{}", std::process::id());
        let outcome = exercise_access(&db).await;
        let _ = sqlx::raw_sql(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{db}' AND pid <> pg_backend_pid()"
        ))
        .execute(&mut admin)
        .await;
        let _ = sqlx::raw_sql(&format!("DROP DATABASE IF EXISTS {db}"))
            .execute(&mut admin)
            .await;
        outcome.expect("amizade e convite");
    }

    async fn exercise_access(db: &str) -> Result<(), String> {
        let mut admin = PgConnection::connect(ADMIN_URL)
            .await
            .map_err(|err| err.to_string())?;
        sqlx::raw_sql(&format!("DROP DATABASE IF EXISTS {db}"))
            .execute(&mut admin)
            .await
            .map_err(|err| err.to_string())?;
        sqlx::raw_sql(&format!("CREATE DATABASE {db}"))
            .execute(&mut admin)
            .await
            .map_err(|err| err.to_string())?;
        drop(admin);

        let url = format!("postgres://frevo:frevo@127.0.0.1:5432/{db}");
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .map_err(|err| err.to_string())?;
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

        pool.close().await;
        Ok(())
    }

    async fn exercise_migrate(db: &str) -> Result<(), sqlx::Error> {
        let mut admin = PgConnection::connect(ADMIN_URL).await?;
        sqlx::raw_sql(&format!("DROP DATABASE IF EXISTS {db}"))
            .execute(&mut admin)
            .await?;
        sqlx::raw_sql(&format!("CREATE DATABASE {db}"))
            .execute(&mut admin)
            .await?;
        drop(admin);

        let url = format!("postgres://frevo:frevo@127.0.0.1:5432/{db}");
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await?;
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
        pool.close().await;
        Ok(())
    }

    fn postgres_port_open() -> bool {
        let addr: SocketAddr = "127.0.0.1:5432".parse().expect("endereço");
        match TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
            Ok(stream) => {
                drop(stream);
                true
            }
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => false,
            Err(_) => false,
        }
    }
}
