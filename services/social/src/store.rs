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
        .map_err(|err| {
            if is_unique(&err) {
                StoreError::Conflict("amizade já existe")
            } else {
                StoreError::Db(err)
            }
        })?;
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
    use super::valid_handle;

    #[test]
    fn handle_rules() {
        assert!(valid_handle("joao_frevo"));
        assert!(!valid_handle("Jo"));
        assert!(!valid_handle("ab"));
        assert!(!valid_handle("com espaço"));
    }
}
