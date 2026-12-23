use crate::{
    domain::{KindleEmail, TelegramUserId, User, UserId},
    raindrop::RaindropToken,
};

#[derive(sqlx::FromRow)]
struct UserRow {
    id: i64,
    telegram_id: i64,
    is_active: bool,
    kindle_email: String,
    raindrop_token: String,
    min_articles: i64,
    timezone: String,
}

/// Invalid data in the db (e.g. a malformed kindle_email) becomes
/// sqlx::Error::Decode instead of a panic.
impl TryFrom<UserRow> for User {
    type Error = sqlx::Error;

    fn try_from(row: UserRow) -> Result<Self, Self::Error> {
        let kindle_email = row
            .kindle_email
            .parse::<KindleEmail>()
            .map_err(|e| sqlx::Error::Decode(Box::new(e)))?;

        Ok(User {
            id: UserId(row.id),
            telegram_id: TelegramUserId(row.telegram_id),
            is_active: row.is_active,
            kindle_email,
            raindrop_token: RaindropToken(row.raindrop_token),
            min_articles: row.min_articles,
            timezone: row.timezone,
        })
    }
}

// TODO: a duplicate telegram_id fails as a UNIQUE violation (sqlx::Error::Database -> is_unique_violation()).
// It means "user already registered". Decide where to translate it into a domain error: here or in the use case.
pub async fn create_user(
    executor: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    telegram_id: TelegramUserId,
    kindle_email: &KindleEmail,
    raindrop_token: &RaindropToken,
    min_articles: u32,
    timezone: &str,
) -> Result<User, sqlx::Error> {
    let row = sqlx::query_as!(
        UserRow,
        r#"
        INSERT INTO users (telegram_id, kindle_email, raindrop_token, min_articles, timezone)
        VALUES (?, ?, ?, ?, ?)
        RETURNING
            id as "id!: i32",
            telegram_id,
            is_active,
            kindle_email,
            raindrop_token,
            min_articles as "min_articles!: u32",
            timezone
        "#,
        telegram_id.0,
        kindle_email.as_str(),
        raindrop_token.0,
        min_articles,
        timezone
    )
    .fetch_one(executor)
    .await?;

    User::try_from(row)
}

pub async fn get_active_users(
    executor: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
) -> Result<Vec<User>, sqlx::Error> {
    let rows = sqlx::query_as!(
        UserRow,
        r#"
        SELECT
            id,
            telegram_id,
            is_active,
            kindle_email,
            raindrop_token,
            min_articles,
            timezone
        FROM users
        WHERE is_active = true
        "#,
    )
    .fetch_all(executor)
    .await?;

    rows.into_iter().map(User::try_from).collect()
}

pub async fn get_user_by_telegram_id(
    executor: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    telegram_id: TelegramUserId,
) -> Result<Option<User>, sqlx::Error> {
    let row = sqlx::query_as!(
        UserRow,
        r#"
        SELECT
            id as "id!: i32",
            telegram_id,
            is_active,
            kindle_email,
            raindrop_token,
            min_articles as "min_articles!: u32",
            timezone
        FROM users
        WHERE telegram_id = ?
        "#,
        telegram_id.0
    )
    .fetch_optional(executor)
    .await?;

    row.map(User::try_from).transpose()
}
