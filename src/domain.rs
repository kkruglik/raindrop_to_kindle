use std::str::FromStr;

use anyhow::Context;
use lettre::message::Mailbox;
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::{
    config::env_var,
    db::{
        collections::{create_raindrop_collection, get_collection_by_id},
        users::{create_user, get_user_by_telegram_id},
    },
    raindrop::{RaindropApiClient, RaindropCollectionId, RaindropItemId, RaindropToken},
};

#[derive(Debug, Copy, Clone)]
pub(crate) struct ContentId(pub(crate) i64);

#[derive(Debug, Copy, Clone)]
pub(crate) struct DigestId(pub(crate) i64);

#[derive(Debug, Copy, Clone, Deserialize)]
pub(crate) struct UserId(pub(crate) i64);

#[derive(Debug, Copy, Clone)]
pub(crate) struct TelegramUserId(pub(crate) i64);

#[derive(Debug, Clone)]
pub(crate) struct KindleEmail(pub(crate) lettre::Address);

impl FromStr for KindleEmail {
    type Err = lettre::address::AddressError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let address = s.parse::<lettre::Address>()?;
        Ok(KindleEmail(address))
    }
}

impl KindleEmail {
    pub(crate) fn as_str(&self) -> &str {
        self.0.as_ref()
    }

    pub(crate) fn to_mailbox(&self) -> Mailbox {
        Mailbox::new(None, self.0.clone())
    }
}

#[derive(Debug)]
pub(crate) enum ContentStatus {
    Pending,
    Scraped,
    Failed,
}

#[derive(Debug)]
pub(crate) struct Content {
    pub(crate) id: ContentId,
    pub(crate) collection_id: RaindropCollectionId,
    pub(crate) raindrop_item_id: RaindropItemId,
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) state: ContentStatus,
    pub(crate) created_at: chrono::NaiveDateTime,
    pub(crate) digest_id: Option<DigestId>,
    pub(crate) text: Option<String>,
}

#[derive(Debug)]
pub(crate) enum ScrapeOutcome {
    Scraped { text: String },
    Failed { error: String },
}

#[derive(Debug)]
pub(crate) struct ScrapeResult {
    pub(crate) id: ContentId,
    pub(crate) status: ScrapeOutcome,
}

impl ScrapeResult {
    pub(crate) fn new(id: ContentId, status: ScrapeOutcome) -> Self {
        ScrapeResult { id, status }
    }
}

#[derive(Debug)]
pub(crate) struct User {
    pub(crate) id: UserId,
    pub(crate) telegram_id: TelegramUserId,
    pub(crate) is_active: bool,
    pub(crate) kindle_email: KindleEmail,
    pub(crate) raindrop_token: RaindropToken,
    pub(crate) min_articles: i64,
    pub(crate) timezone: String,
}

pub(crate) struct Digest {
    id: DigestId,
    user_id: UserId,
    sent_at: chrono::NaiveDateTime,
}

impl Digest {
    pub(crate) fn new(id: DigestId, user_id: UserId, sent_at: chrono::NaiveDateTime) -> Self {
        Digest {
            id,
            user_id,
            sent_at,
        }
    }
}

impl User {
    fn new(
        id: UserId,
        telegram_id: TelegramUserId,
        is_active: bool,
        kindle_email: KindleEmail,
        raindrop_token: RaindropToken,
        min_articles: i64,
        timezone: &str,
    ) -> Self {
        User {
            id,
            telegram_id,
            is_active,
            kindle_email,
            raindrop_token,
            min_articles,
            timezone: timezone.to_string(),
        }
    }

    pub(crate) fn has_enough_for_digest(&self, available: usize) -> bool {
        available >= self.min_articles as usize
    }
}

impl ContentStatus {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            ContentStatus::Pending => "pending",
            ContentStatus::Scraped => "scraped",
            ContentStatus::Failed => "failed",
        }
    }
}

pub(crate) async fn create_test_user(
    pool: &SqlitePool,
    rd_api_client: &RaindropApiClient,
) -> anyhow::Result<()> {
    // starting a registration of new user
    // registration of user -> goes to telegram mod
    // 1. get user kindle email
    // 2. get user rb token
    // 3. get timezone
    // 4. get min artilce to send digest
    // 5. get collection id
    let tg_id = TelegramUserId(123456789);
    let email = KindleEmail::from_str(&env_var("TEST_KINDLE_EMAIL")?)
        .context("TEST_KINDLE_EMAIL is not a valid email")?;
    let token = RaindropToken(env_var("RAINDROP_TOKEN")?);
    let min_articles = 3;
    let tz = "Europe/Moscow";
    let collection_id = RaindropCollectionId(
        env_var("TEST_RAINDROP_COLLECTION_ID")?
            .parse()
            .context("TEST_RAINDROP_COLLECTION_ID is not a number")?,
    );

    // validation of registration
    // fetch collection metadata -> success -> show to user
    // fail -> explain how to send right collection_id
    // TODO(errors): validate token + collection_id BEFORE creating the user.
    // Move fetch_collection_metadata above this block: otherwise a user with an invalid token
    // or wrong collection_id is already saved to db and will fail in every pipeline run.
    // Later (telegram registration): match on RaindropError::Unauthorized / CollectionNotFound
    // to tell the user what to fix instead of bubbling up with `?`.
    let user = match get_user_by_telegram_id(pool, tg_id).await? {
        Some(user) => user,
        None => create_user(pool, tg_id, &email, &token, min_articles, tz).await?,
    };

    // saving collection data to db
    // saved -> show user -> all done
    let collection_meta = rd_api_client
        .fetch_collection_metadata(collection_id, &token)
        .await?;

    tracing::info!(
        user_id = user.id.0,
        collection_id = collection_meta.id.0,
        collection_title = %collection_meta.title,
        "fetched raindrop collection metadata"
    );

    match get_collection_by_id(pool, collection_id).await? {
        Some(collection) => collection,
        None => {
            create_raindrop_collection(pool, collection_id, user.id, collection_meta.title.as_str())
                .await?
        }
    };
    Ok(())
}
