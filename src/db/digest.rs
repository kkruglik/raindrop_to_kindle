use crate::{
    domain::{Content, Digest, DigestId, UserId},
    raindrop::RaindropCollectionId,
};

#[derive(sqlx::FromRow)]
struct DigestRow {
    id: i64,
    user_id: i64,
    sent_at: chrono::NaiveDateTime,
}

impl From<DigestRow> for Digest {
    fn from(row: DigestRow) -> Self {
        Digest::new(DigestId(row.id), UserId(row.user_id), row.sent_at)
    }
}

pub async fn save_digest(
    db: impl sqlx::Acquire<'_, Database = sqlx::Sqlite>,
    user_id: UserId,
    collection_id: RaindropCollectionId,
    items: &[Content],
) -> Result<DigestId, sqlx::Error> {
    let mut tx = db.begin().await?;
    let sent_at = chrono::Utc::now().naive_utc();

    let digest = sqlx::query_as!(
        DigestRow,
        r#"
        INSERT INTO digest (user_id, sent_at)
        VALUES (?, ?)
        RETURNING
            id as "id!: i32",
            user_id as "user_id!: i32",
            sent_at as "sent_at!: chrono::NaiveDateTime"
        "#,
        user_id.0,
        sent_at
    )
    .fetch_one(&mut *tx)
    .await?;

    let sent_items = items.iter().map(|x| x.id.0).collect::<Vec<i64>>();

    sqlx::query!(
        r#"
        UPDATE content
        SET digest_id = ?
        WHERE collection_id = ?
          AND digest_id IS NULL
          AND id IN (SELECT value FROM json_each(?))
        "#,
        &digest.id,
        collection_id.0,
        serde_json::to_string(&sent_items).expect("Vec<i64> always serializes to JSON")
    )
    .execute(&mut *tx)
    .await?;

    // if result.rows_affected() as usize != sent_items.len() {
    //     return Err("some articles are already in a digest or not in this collection".into());
    // }
    tx.commit().await?;

    Ok(DigestId(digest.id))
}
