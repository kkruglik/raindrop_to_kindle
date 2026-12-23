mod config;
mod db;
mod digest;
mod domain;
mod ebook;
mod errors;
mod jobs;
mod mail;
mod raindrop;
mod scraper;

// use anyhow::Ok;

use std::time::Duration;

use anyhow::Context;
use lettre::{
    AsyncSmtpTransport, Tokio1Executor, message::Mailbox,
    transport::smtp::authentication::Credentials,
};
use sqlx::sqlite::SqlitePool;
use tokio::time::{MissedTickBehavior, interval};
use tracing_subscriber::EnvFilter;

use crate::{
    config::env_var,
    db::users::get_active_users,
    domain::create_test_user,
    jobs::run_user_pipeline,
    raindrop::RaindropApiClient,
    scraper::{build_http_client, build_scraper_client},
};

// `.env` is optional: locally it holds the settings, on the server systemd sets the variables.
// A missing file is fine, a broken one is still an error.
fn load_dotenv() -> anyhow::Result<()> {
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(e) if e.not_found() => Ok(()),
        Err(e) => Err(e).context("failed to parse .env file"),
    }
}

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE)
        .init();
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
    // Before tracing, so `RUST_LOG` from `.env` applies to logging too.
    load_dotenv()?;
    init_tracing();

    // e.g. `sqlite:///var/lib/raindrop_to_kindle/data.db?mode=rwc`, `mode=rwc` creates the file
    let db_pool = SqlitePool::connect(&env_var("DATABASE_URL")?)
        .await
        .context("failed to connect to database")?;
    sqlx::migrate!("./migrations")
        .run(&db_pool)
        .await
        .context("failed to run migrations")?;

    let smtp_username = env_var("SMTP_USERNAME")?;
    let smtp_password = env_var("SMTP_PASSWORD")?;
    let smtp_server = env_var("SMTP_SERVER")?;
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

    let mut ticker = interval(Duration::from_mins(30));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("shutdown signal received, stopping scheduler");
                break;
            }
        }

        let active_users = match get_active_users(&db_pool).await {
            Ok(users) => users,
            Err(e) => {
                tracing::error!(error = %e, "failed to fetch active users, retrying on next tick");
                continue;
            }
        };

        for user in &active_users {
            if let Err(e) =
                run_user_pipeline(user, &db_pool, &rd_client, &mailer, &scraper_client).await
            {
                tracing::error!(
                    user_id = user.id.0,
                    error = format!("{e:#}"),
                    "user pipeline failed"
                );
            }
        }
    }

    Ok(())
}
