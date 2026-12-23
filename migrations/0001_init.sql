-- migrations/0001_init.sql

CREATE TABLE users (
    id             INTEGER       PRIMARY KEY AUTOINCREMENT,
    telegram_id    BIGINT        NOT NULL UNIQUE,
    is_active      BOOLEAN       NOT NULL DEFAULT 1,
    kindle_email   VARCHAR(255)  NOT NULL,
    raindrop_token VARCHAR(512)  NOT NULL,
    min_articles   INTEGER       NOT NULL CHECK (min_articles > 0),
    timezone       VARCHAR(64)   NOT NULL
);

CREATE TABLE raindrop_collection (
    id             BIGINT        NOT NULL PRIMARY KEY,
    user_id        INTEGER       NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title          VARCHAR(255)  NOT NULL,
    last_synced_at TIMESTAMP NOT NULL
);

CREATE TABLE digest (
    id         INTEGER      PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER      NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    sent_at TIMESTAMP    NOT NULL
);

CREATE TABLE content (
    id               INTEGER       PRIMARY KEY AUTOINCREMENT,
    collection_id    BIGINT        NOT NULL REFERENCES raindrop_collection(id) ON DELETE CASCADE,
    digest_id        INTEGER       REFERENCES digest(id) ON DELETE SET NULL,
    raindrop_item_id BIGINT        NOT NULL,
    text             TEXT,
    error            TEXT,
    title         VARCHAR(1000) NOT NULL,
    url              VARCHAR(2048) NOT NULL,
    status           VARCHAR(20)   NOT NULL DEFAULT 'pending'
                     CHECK (status IN ('pending', 'scraped', 'failed')),
    created_at       TIMESTAMP     NOT NULL,

    UNIQUE (collection_id, raindrop_item_id),

    CHECK ((status = 'scraped') = (text IS NOT NULL)),
    CHECK (error IS NULL OR status = 'failed'),
    CHECK (digest_id IS NULL OR status = 'scraped')
);

CREATE INDEX idx_raindrop_collection_user    ON raindrop_collection(user_id);
CREATE INDEX idx_digest_user                 ON digest(user_id);
CREATE INDEX idx_content_collection_status   ON content(collection_id, status);
CREATE INDEX idx_content_digest              ON content(digest_id);
