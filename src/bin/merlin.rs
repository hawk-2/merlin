use std::sync::Arc;

use anyhow::Context;
use merlin::{
    adapter::Adapter,
    config::Config,
    google::{
        auth::{self, ClientConfig, RefreshingToken, StoredToken},
        client::{API, GoogleSource},
        source::FixtureSource,
    },
    services::{authenticated_router, router},
};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let profile = std::env::var("MERLIN_PROFILE").unwrap_or_else(|_| "fixture".into());
    let server = match profile.as_str() {
        "fixture" => {
            let source = FixtureSource::from_json(include_str!("../../fixtures/classroom.json"))?;
            router(Adapter::new(Config::fixture(), Arc::new(source))?)?
        }
        "google" => {
            let credential = std::env::var("MERLIN_GRPC_TOKEN")
                .context("The google profile needs MERLIN_GRPC_TOKEN")?;
            let timezone =
                std::env::var("MERLIN_TIMEZONE").unwrap_or_else(|_| "America/New_York".into());
            let config = Config::google(&timezone)?;
            let client = ClientConfig::load(&auth::client_path()?)?;
            let token = StoredToken::load(&auth::token_path()?)?;
            let token = RefreshingToken::new(auth::TOKEN.parse()?, client, token)?;
            let source = GoogleSource::new(API.parse()?, Arc::new(token))?;
            authenticated_router(Adapter::new(config, Arc::new(source))?, credential.into())?
        }
        _ => anyhow::bail!("MERLIN_PROFILE must be fixture or google"),
    };

    let address = "127.0.0.1:50052".parse()?;
    tracing::info!(%address, %profile, "Merlin listening");
    server
        .serve_with_shutdown(address, async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
