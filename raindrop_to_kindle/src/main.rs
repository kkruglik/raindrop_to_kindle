mod config;
mod db;
mod digest;
mod domain;
mod errors;
mod jobs;
mod mail;
mod raindrop;
mod scraper;

// use anyhow::Ok;

use anyhow::Context;
use lettre::{
    AsyncSmtpTransport, Tokio1Executor, message::Mailbox,
    transport::smtp::authentication::Credentials,
};
use sqlx::sqlite::SqlitePool;
use tracing_subscriber::EnvFilter;

use crate::{
    config::env_var,
    db::users::get_active_users,
    domain::create_test_user,
    jobs::run_user_pipeline,
    raindrop::RaindropApiClient,
    scraper::{build_http_client, build_scraper_client},
};

async fn lifespan(pool: &SqlitePool) -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE)
        .init();
    dotenvy::dotenv().context("failed to load env variables")?;
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .context("failed to run migrations")?;
    Ok(())
}

pub(crate) struct DigestMailer {
    pub(crate) transport: AsyncSmtpTransport<Tokio1Executor>,
    pub(crate) from: Mailbox,
}

impl DigestMailer {
    fn new(transport: AsyncSmtpTransport<Tokio1Executor>, from: Mailbox) -> Self {
        DigestMailer { transport, from }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let db_pool = SqlitePool::connect("data.db").await?;

    lifespan(&db_pool).await?;

    let smtp_username = env_var("SMTP_USERNAME")?;
    let smtp_password = env_var("SMTP_PASSWORD")?;
    let smtp_server = env_var("SMTP_SERVER")?;
    // The "from" address is validated once at startup: an invalid one stops the program here.
    let sender = smtp_username.parse::<Mailbox>()?;

    let creds = Credentials::new(smtp_username, smtp_password);
    let transport: AsyncSmtpTransport<Tokio1Executor> =
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(smtp_server.as_str())?
            .credentials(creds)
            .build();

    let mailer = DigestMailer::new(transport, sender);

    let rd_client = RaindropApiClient::new(build_http_client()?);
    let scraper_client = build_scraper_client()?;

    create_test_user(&db_pool, &rd_client).await?;

    let active_users = get_active_users(&db_pool).await?;

    for user in &active_users {
        run_user_pipeline(user, &db_pool, &rd_client, &mailer, &scraper_client).await?;
    }

    Ok(())
}
