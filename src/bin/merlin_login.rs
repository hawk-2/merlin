use std::{
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use merlin::google::auth::{self, ClientConfig};

const HELP: &str = "\
Sign in to Google Classroom and save the login for Merlin.

Usage: merlin-login [OPTIONS]

Options:
  --no-open            Print the sign-in address without opening a browser
  --timeout <SECONDS>  How long to wait for the sign-in (default: 300)
  -h, --help           Show this help

The client file comes from Google Cloud and is read from ~/.merlin/client.json, or
MERLIN_CLIENT_FILE. The login is saved to ~/.merlin/token.json, or MERLIN_TOKEN_FILE,
and only your account can read it.";

fn open_in_browser(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = Command::new("xdg-open");

    command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut open = true;
    let mut timeout = Duration::from_secs(300);
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--no-open" => open = false,
            "--timeout" => {
                let seconds = arguments.next().and_then(|value| value.parse().ok());
                timeout = Duration::from_secs(seconds.context("--timeout needs a whole number")?);
            }
            _ => bail!("Unknown option {argument}. Try --help."),
        }
    }

    dotenvy::dotenv().ok();
    let client = ClientConfig::load(&auth::client_path()?)?;
    let path = auth::token_path()?;
    let token = auth::login(&client, &auth::TOKEN.parse()?, timeout, |url| {
        println!("Sign in with the Google account that joined the class:\n\n  {url}\n");
        if open && !open_in_browser(url.as_str()) {
            println!("Couldn't open a browser, so open that address yourself.");
        }
    })
    .await?;
    token.save(&path)?;
    println!("Signed in. The login is saved to {}.", path.display());
    println!("\nStart Merlin with:");
    println!("  export MERLIN_GRPC_TOKEN=\"$(openssl rand -hex 32)\"");
    println!("  MERLIN_PROFILE=google cargo run --locked --bin merlin");
    Ok(())
}
