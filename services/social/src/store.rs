use serde::Serialize;
use sqlx::postgres::PgPool;

#[derive(Debug)]
pub enum StoreError {
    HandleTaken,
    NotFound,
    Db(sqlx::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::HandleTaken => write!(f, "apelido já está em uso"),
            StoreError::NotFound => write!(f, "usuário não encontrado"),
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

#[derive(Clone)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn migrate(&self) -> Result<(), sqlx::Error> {
        let sql = include_str!("../migrations/001_init.sql");
        for stmt in sql.split(';') {
            let stmt = stmt.trim();
            if stmt.is_empty() {
                continue;
            }
            sqlx::query(stmt).execute(&self.pool).await?;
        }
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
    use super::*;

    #[test]
    fn handle_rules() {
        assert!(valid_handle("joao_frevo"));
        assert!(!valid_handle("Jo"));
        assert!(!valid_handle("ab"));
        assert!(!valid_handle("com espaço"));
    }
}
