use anyhow::Context;
use lettre::AsyncTransport;
use sqlx::SqlitePool;

use crate::{
    DigestMailer,
    db::{
        collections::{
            add_collection_items, add_scraped_content, get_active_users_collections,
            get_collection_items,
        },
        digest::save_digest,
    },
    digest::{build_digest, build_digest_id},
    domain::{ContentStatus, ScrapeOutcome, ScrapeResult, User},
    mail::build_email,
    raindrop::{RaindropApiClient, RaindropCollection, RaindropCollectionId, RaindropToken},
    scraper::scrape_url,
};

// job 1 - get pending items from user collection
pub async fn get_collection_urls(
    collection_id: RaindropCollectionId,
    raindrop_token: &RaindropToken,
    rd_api_client: &RaindropApiClient,
    pool: &SqlitePool,
) -> anyhow::Result<()> {
    let collection_items = rd_api_client
        .fetch_collection_items(collection_id, raindrop_token)
        .await
        .context("failed to fetch collection items from db")?;

    tracing::debug!(
        collection_id = collection_id.0,
        fetched_items = collection_items.len(),
        "fetched raindrop collection items"
    );

    let saved_items = add_collection_items(pool, collection_id, &collection_items)
        .await
        .context("failed to add collection items to db")?;

    tracing::info!(
        collection_id = collection_id.0,
        fetched_items = collection_items.len(),
        new_items = saved_items,
        already_known = collection_items.len() as u64 - saved_items,
        "synced raindrop collection items"
    );

    Ok(())
}

#[tracing::instrument(skip_all, fields(user_id = user.id.0))]
pub(crate) async fn run_user_pipeline(
    user: &User,
    pool: &SqlitePool,
    rd_api_client: &RaindropApiClient,
    mailer: &DigestMailer,
    http_client: &reqwest::Client,
) -> anyhow::Result<()> {
    tracing::info!("running user pipeline");
    let user_collections = get_active_users_collections(pool, user.id)
        .await
        .context("failed to fetch users from db")?;

    tracing::info!(
        user_id = user.id.0,
        user_collections = user_collections.len()
    );

    // TODO: how to run in parallel?
    for col in &user_collections {
        if let Err(e) =
            run_collection_pipeline(user, col, pool, rd_api_client, mailer, http_client).await
        {
            tracing::error!(collection_id = col.id.0, error = %e, "collection pipeline failed");
        }
    }
    Ok(())
}

#[tracing::instrument(skip_all, fields(user_id = user.id.0, collection_id = collection.id.0))]
async fn run_collection_pipeline(
    user: &User,
    collection: &RaindropCollection,
    pool: &SqlitePool,
    rd_api_client: &RaindropApiClient,
    mailer: &DigestMailer,
    http_client: &reqwest::Client,
) -> anyhow::Result<()> {
    // running a background jobs
    // collections.iter() -> run jobs ->
    // job 1: fetch rb items -> save to db
    // fn update_collection(collection_id: RaindropCollectionId) -> Result<(), Error>
    match get_collection_urls(collection.id, &user.raindrop_token, rd_api_client, pool).await {
        Ok(_) => tracing::info!("fetched collection items from raindrop"),
        Err(err) => tracing::error!(
            error = format!("{err:#}"),
            "failed to fetch collection items from raindrop, continuing with stored items"
        ),
    }

    // job 2: get pending items -> scrape content -> save content to db -> update status
    // fn scrape_collection(collection_id: RaindropCollectionId) -> Result<(), Error>
    let pending_items = get_collection_items(pool, collection.id, ContentStatus::Pending)
        .await
        .context("failed to fetch pending collection items from db")?;

    match scrape_collection_url(collection.id, pool, http_client).await {
        Ok(_) => tracing::info!("scraped collection urls successfully"),
        Err(err) => tracing::error!(
            error = format!("{err:#}"),
            "failed to scrape collection urls"
        ),
    }

    tracing::info!(pending_items = pending_items.len(), "pending items");

    // job 3: get scraped items -> check if its enough for digest -> build digest -> send to user ->
    // update collection items -> notify in telegram that digest with n items was send
    let scraped_items = get_collection_items(pool, collection.id, ContentStatus::Scraped)
        .await
        .context("failed to fetch scraped collection items from db")?;

    tracing::info!(
        scraped_items = scraped_items.len(),
        user_min_articles = user.min_articles,
        "scraped items"
    );

    if user.has_enough_for_digest(scraped_items.len()) {
        let digest_id = build_digest_id();
        let ebook = build_digest(&scraped_items, &digest_id);
        let email = build_email(mailer.from.clone(), &user.kindle_email, &ebook)
            .context("failed to build digest email")?;
        mailer
            .transport
            .send(email)
            .await
            .context("failed to send digest email")?;

        match save_digest(pool, user.id, collection.id, &scraped_items).await {
            Result::Ok(_) => tracing::info!(
                scraped_items = scraped_items.len(),
                digest_id = digest_id,
                "digest sent and saved to db"
            ),
            Result::Err(err) => tracing::error!(
                scraped_items = scraped_items.len(),
                digest_id = digest_id,
                error = %err,
               "failed to save digest to db"
            ),
        }
    } else {
        tracing::info!(
            scraped_items = scraped_items.len(),
            user_min_articles = user.min_articles,
            "not enough articles for digest"
        );
    }

    Ok(())
}

// job 2 - scrape content from links collections and save it
// TODO: maybe its a job
pub async fn scrape_collection_url(
    collection_id: RaindropCollectionId,
    pool: &SqlitePool,
    client: &reqwest::Client,
) -> anyhow::Result<()> {
    let pending_items = get_collection_items(pool, collection_id, ContentStatus::Pending)
        .await
        .with_context(|| {
            format!(
                "failed to load pending items from collection {}",
                collection_id.0
            )
        })?;

    if pending_items.is_empty() {
        tracing::info!(
            collection_id = collection_id.0,
            "no pending items to scrape"
        );
        return Ok(());
    }

    tracing::info!(
        collection_id = collection_id.0,
        pending_items = pending_items.len(),
        "starting to scrape pending items"
    );

    let mut results = Vec::with_capacity(pending_items.len());
    let mut scraped_count: usize = 0;
    let mut failed_count: usize = 0;

    // TODO: make scrape call run in parallel
    for item in pending_items.iter() {
        tracing::debug!(
            content_id = item.id.0,
            url = %item.url,
            title = %item.title,
            "scraping item"
        );
        let started = std::time::Instant::now();
        let scraped_item = match scrape_url(client, &item.url).await {
            Ok(result) => {
                scraped_count += 1;
                tracing::debug!(
                    content_id = item.id.0,
                    url = %item.url,
                    text_chars = result.chars().count(),
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "item scraped"
                );
                ScrapeResult::new(item.id, ScrapeOutcome::Scraped { text: result })
            }
            Err(error) => {
                failed_count += 1;
                let reason = format!("{:#}", anyhow::Error::from(error));
                tracing::warn!(
                    content_id = item.id.0,
                    url = %item.url,
                    title = %item.title,
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    error = %reason,
                    "failed to scrape item"
                );
                ScrapeResult::new(item.id, ScrapeOutcome::Failed { error: reason })
            }
        };
        results.push(scraped_item);
    }

    add_scraped_content(pool, collection_id, &results)
        .await
        .with_context(|| {
            format!(
                "failed to add scraped items to collection {}",
                collection_id.0
            )
        })?;

    tracing::info!(
        collection_id = collection_id.0,
        total = results.len(),
        scraped = scraped_count,
        failed = failed_count,
        "finished scraping pending items"
    );
    Ok(())
}
