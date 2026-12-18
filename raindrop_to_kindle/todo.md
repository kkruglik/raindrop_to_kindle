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

- [ ] **Clearer `expect` message** (`db/digest.rs`)
  `.expect("always valid string")` -> `.expect("Vec<i64> always serializes to JSON")`

## Cleanup

- [ ] Remove the commented `debug.eml` line in `mail.rs` and the `debug.eml` file after testing.
