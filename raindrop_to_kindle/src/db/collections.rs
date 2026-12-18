use crate::{
    domain::{Content, ContentId, ContentStatus, DigestId, ScrapeOutcome, ScrapeResult, UserId},
    raindrop::{RaindropCollection, RaindropCollectionId, RaindropItem, RaindropItemId},
};

#[derive(sqlx::FromRow)]
struct RaindropCollectionRow {
    id: i64,
    user_id: i64,
    title: String,
    last_synced_at: chrono::NaiveDateTime,
}

impl From<RaindropCollectionRow> for RaindropCollection {
    fn from(value: RaindropCollectionRow) -> Self {
        RaindropCollection::new(
            RaindropCollectionId(value.id),
            UserId(value.user_id),
            &value.title,
            value.last_synced_at,
        )
    }
}

#[derive(sqlx::FromRow)]
struct ContentRow {
    id: i64,
    collection_id: i64,
    digest_id: Option<i64>,
    raindrop_item_id: i64,
    text: Option<String>,
    title: String,
    url: String,
    status: String,
    created_at: chrono::NaiveDateTime,
}

impl TryFrom<ContentRow> for Content {
    type Error = sqlx::Error;

    fn try_from(value: ContentRow) -> Result<Self, Self::Error> {
        let result = Content {
            id: ContentId(value.id),
            collection_id: RaindropCollectionId(value.collection_id),
            raindrop_item_id: RaindropItemId(value.raindrop_item_id),
            url: value.url,
            title: value.title,
            state: ContentStatus::try_from(value.status.as_str())?,
            created_at: value.created_at,
            digest_id: value.digest_id.map(DigestId),
            text: value.text,
        };
        Ok(result)
    }
}

impl TryFrom<&str> for ContentStatus {
    type Error = sqlx::Error;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "pending" => Ok(ContentStatus::Pending),
            "scraped" => Ok(ContentStatus::Scraped),
            "failed" => Ok(ContentStatus::Failed),
            other => Err(sqlx::Error::Decode(
                format!("unknown content status '{other}'").into(),
            )),
        }
    }
}

pub async fn create_raindrop_collection(
    executor: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    collection_id: RaindropCollectionId,
    user_id: UserId,
    title: &str,
) -> Result<RaindropCollection, sqlx::Error> {
    let last_synced_at = chrono::Utc::now().naive_utc();
    let row = sqlx::query_as!(
        RaindropCollectionRow,
        r#"
        INSERT INTO raindrop_collection (id, user_id, title, last_synced_at)
        VALUES (?, ?, ?, ?)
        RETURNING *
        "#,
        collection_id.0,
        user_id.0,
        title,
        last_synced_at
    )
    .fetch_one(executor)
    .await?;

    Ok(RaindropCollection::from(row))
}

pub async fn get_collection_by_id(
    executor: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    collection_id: RaindropCollectionId,
) -> Result<Option<RaindropCollection>, sqlx::Error> {
    let row = sqlx::query_as!(
        RaindropCollectionRow,
        r#"
        SELECT
            id,
            user_id,
            title,
            last_synced_at
        FROM raindrop_collection
        WHERE id = ?
        "#,
        collection_id.0
    )
    .fetch_optional(executor)
    .await?;

    Ok(row.map(RaindropCollection::from))
}

pub async fn add_collection_items(
    db: impl sqlx::Acquire<'_, Database = sqlx::Sqlite>,
    collection_id: RaindropCollectionId,
    items: &[RaindropItem],
) -> Result<u64, sqlx::Error> {
    let mut conn = db.acquire().await?;
    let mut inserted = 0;
    for item in items {
        let result = sqlx::query!(
            r#"
            INSERT INTO content (collection_id, raindrop_item_id, title, url, created_at)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT (collection_id, raindrop_item_id) DO NOTHING
            "#,
            collection_id.0,
            item.id.0,
            item.title,
            item.url,
            item.created_at
        )
        .execute(&mut *conn)
        .await?;
        inserted += result.rows_affected();
    }
    Ok(inserted)
}

pub async fn get_collection_items(
    executor: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    collection_id: RaindropCollectionId,
    state: ContentStatus,
) -> Result<Vec<Content>, sqlx::Error> {
    let row = sqlx::query_as!(
        ContentRow,
        r#"
        SELECT
            id,
            collection_id,
            digest_id,
            raindrop_item_id,
            text,
            title,
            url,
            status,
            created_at
        FROM content
        WHERE collection_id = ? AND status = ? AND digest_id IS NULL
        ORDER BY created_at DESC
        "#,
        collection_id.0,
        &state.as_str()
    )
    .fetch_all(executor)
    .await?;

    row.into_iter().map(Content::try_from).collect()
}

pub async fn get_active_users_collections(
    executor: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    user_id: UserId,
) -> Result<Vec<RaindropCollection>, sqlx::Error> {
    let rows = sqlx::query_as!(
        RaindropCollectionRow,
        r#"
        SELECT
            id,
            user_id,
            title,
            last_synced_at
        FROM raindrop_collection
        WHERE user_id = ?
        "#,
        user_id.0
    )
    .fetch_all(executor)
    .await?;

    let collections = rows.into_iter().map(RaindropCollection::from).collect();
    Ok(collections)
}

pub async fn add_scraped_content(
    db: impl sqlx::Acquire<'_, Database = sqlx::Sqlite>,
    collection_id: RaindropCollectionId,
    items: &[ScrapeResult],
) -> Result<(), sqlx::Error> {
    let mut conn = db.acquire().await?;

    let mut failed_items: Vec<(i64, &str)> = Vec::new();
    let mut success_items: Vec<(i64, &str)> = Vec::new();
    for item in items {
        match &item.status {
            ScrapeOutcome::Scraped { text } => success_items.push((item.id.0, text.as_str())),
            ScrapeOutcome::Failed { error } => failed_items.push((item.id.0, error.as_str())),
        }
    }

    sqlx::query!(
        r#"
        UPDATE content
        SET status = 'failed', error = json_extract(j.value, '$[1]')
        FROM json_each(?) AS j
        WHERE content.collection_id = ?
        AND content.id = json_extract(j.value, '$[0]')
        "#,
        serde_json::to_string(&failed_items).expect("Vec<(i64, &str)> always serializes to JSON"),
        collection_id.0
    )
    .execute(&mut *conn)
    .await?;

    sqlx::query!(
        r#"
        UPDATE content
        SET status = 'scraped', text = json_extract(j.value, '$[1]'), error = NULL
        FROM json_each(?) AS j
        WHERE content.collection_id = ?
        AND content.id = json_extract(j.value, '$[0]')
        "#,
        serde_json::to_string(&success_items).expect("Vec<(i64, &str)> always serializes to JSON"),
        collection_id.0
    )
    .execute(&mut *conn)
    .await?;

    Ok(())
}
