use tracing_subscriber::EnvFilter;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let fixture = match std::env::var("MERLIN_PROFILE")
        .unwrap_or_else(|_| "fixture".into())
        .as_str()
    {
        "fixture" => true,
        "google" => false,
        _ => anyhow::bail!("Unknown MERLIN_PROFILE"),
    };
    let config = if fixture {
        merlin::config::Config::fixture()
    } else {
        merlin::config::Config::google(
            &std::env::var("MERLIN_TIMEZONE").unwrap_or_else(|_| "America/New_York".into()),
        )?
    };
    let service = merlin::services::multi::service(config, fixture);
    tonic::transport::Server::builder()
        .serve_with_shutdown("127.0.0.1:50052".parse()?, service, async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
