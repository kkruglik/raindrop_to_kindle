# TODO

## Errors

- [ ] **Known trade-off: digest may be sent twice** (`jobs.rs`, `run_collection_pipeline`)
  Email is sent first, then saved (at-least-once). If saving fails after a successful send,
  the next run sends the same articles again. Chosen on purpose: duplicate is better than lost.
  The error log "failed to save digest to db" is the signal that it happened.

- [ ] **Validate token + collection_id before creating the user** (`domain.rs`, `create_test_user`)
  Move `fetch_collection_metadata` above `create_user`. Otherwise a user with an invalid token
  or wrong collection_id is saved to db and fails in every pipeline run.
  Later in telegram registration: match `RaindropError::Unauthorized` / `CollectionNotFound`
  to tell the user what to fix.

- [ ] **`validate_user_token` is a `todo!()` stub** (`raindrop.rs`)
  Implement it (`&self`, `async`, `Result<(), RaindropError>`) together with the item above,
  or delete it.

- [ ] **Duplicate telegram_id on registration** (`db/users.rs`, `create_user`)
  A second registration fails as a UNIQUE violation (`sqlx::Error::Database` -> `is_unique_violation()`).
  Decide where to turn it into "user already registered": in the db fn or in the use case.

- [ ] **Decide on the `rows_affected` check** (`db/digest.rs`, `save_digest`)
  It is commented out now. If it comes back: return the count from the db fn
  (`Ok(result.rows_affected())`) and let `jobs.rs` decide if it is an error.
  Early return without `tx.commit()` is safe: sqlx rolls back the transaction on drop.

## Security

- [ ] **Sanitize article HTML** (`scraper.rs`, `extract_article_html`)
  Third-party HTML goes into the digest as is. Unclosed tags can swallow the following chapters,
  and it can still contain iframe/form/style/event attributes and tracking images.
  Fix: `ammonia::clean(&article.content)` before storing (re-serializes HTML, so tags are balanced).
  If images become `data:` URIs later, allow the `data` scheme for `img` in `ammonia::Builder`.

## Concurrency

- [ ] **Run users in parallel** (`main.rs`, scheduler loop)
  Now everything runs one by one on the main thread (`block_on`), tokio worker threads are idle.
  Spawn one task per user with `tokio::task::JoinSet`. Gives parallelism and isolation:
  a panic in one user comes back as `Err(JoinError)` from `join_next` instead of killing the service.
  - `tokio::spawn` needs `'static + Send`: move owned values into the task.
    `SqlitePool` and `reqwest::Client` clone cheaply (Arc inside), wrap `RaindropApiClient`
    and `DigestMailer` in `Arc`, move `User` with `for user in active_users`.
  - Wait for all tasks (`while let Some(res) = tasks.join_next().await`) before the next tick,
    otherwise a slow run overlaps the next one and the same items can be sent twice.

- [ ] **Scrape URLs in parallel** (`jobs.rs`, `scrape_collection_url`)
  Most of the run time is sequential HTTP waits. Use `futures::stream::iter(...).buffer_unordered(N)`
  (needs the `futures` crate) or `JoinSet` + `Semaphore` (tokio only).
  Results come back out of order, which is fine: each `ScrapeResult` has its `ContentId`.
  Keep the single `add_scraped_content` write at the end (one SQLite write per collection).

- [ ] **One global scrape limit for both levels**
  Limits multiply: 10 users x 5 URLs = 50 requests and 50 HTML parses at once.
  Create `Arc<tokio::sync::Semaphore>` (e.g. 10 permits) in `main`, pass it down to
  `scrape_collection_url`, take `acquire().await` before each `scrape_url`.
  Also protects single hosts (e.g. many habr links) from rate limits / Cloudflare blocks.

- [ ] **Watch out when going parallel**
  - SQLite allows one writer at a time: parallel users can hit `database is locked`
    (sqlx waits up to the 5 s busy timeout).
  - Raindrop API limit is ~120 requests/min, Gmail has its own sending limits.
  - `Readability` parsing is sync CPU work and blocks a worker thread: move it to
    `tokio::task::spawn_blocking` if it gets heavy.

## Cleanup

- [ ] Remove the commented `debug.eml` line in `mail.rs` and the `debug.eml` file after testing.
