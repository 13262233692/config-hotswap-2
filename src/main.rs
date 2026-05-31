pub mod config;
pub mod db;
pub mod api;
pub mod websocket;
pub mod long_polling;
pub mod sdk_generator;
pub mod auth;
pub mod models;
pub mod errors;

use clap::Parser;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(short, long, default_value = "0.0.0.0:8080")]
    bind: String,

    #[arg(short, long, default_value = "sqlite://config.db?mode=rwc")]
    database_url: String,

    #[arg(long, default_value = "300")]
    long_poll_timeout: u64,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "config_hotswap=debug,tower_http=debug,axum=trace".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let args = Args::parse();

    let state = config::AppState::new(&args.database_url, args.long_poll_timeout).await?;

    db::init_db(&state.db_pool).await?;

    let app = api::create_router(state);

    tracing::info!("Server listening on {}", args.bind);
    let listener = tokio::net::TcpListener::bind(&args.bind).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
