//! Google's OAuth flow for desktop apps: https://developers.google.com/identity/protocols/oauth2/native-app

use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, StatusCode};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    task::JoinSet,
};
use url::Url;

use super::client::{AccessToken, http_client, require_secure};
use crate::error::{Error, Result};

pub const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN: &str = "https://oauth2.googleapis.com/token";

/// Read-only access to the student's own data. Google's profile lookup needs an email, photo
/// or roster scope, which is the only reason `profile.emails` is here.
pub const SCOPES: [&str; 6] = [
    "https://www.googleapis.com/auth/classroom.courses.readonly",
    "https://www.googleapis.com/auth/classroom.coursework.me.readonly",
    "https://www.googleapis.com/auth/classroom.courseworkmaterials.readonly",
    "https://www.googleapis.com/auth/classroom.announcements.readonly",
    "https://www.googleapis.com/auth/classroom.topics.readonly",
    "https://www.googleapis.com/auth/classroom.profile.emails",
];

/// Access tokens are replaced this long before they expire.
const EARLY: Duration = Duration::from_secs(60);

fn check_scopes(granted: &[String]) -> Result<()> {
    let missing: Vec<_> = SCOPES
        .iter()
        .filter(|scope| !granted.iter().any(|granted| granted == *scope))
        .filter_map(|scope| scope.rsplit('/').next())
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::Login(format!(
        "missing permissions: {}. Run merlin-login and leave every box ticked.",
        missing.join(", ")
    )))
}

fn read(path: &Path, advice: &str) -> Result<Vec<u8>> {
    fs::read(path).map_err(|error| {
        let problem = match error.kind() {
            ErrorKind::NotFound => "doesn't exist",
            _ => "can't be read",
        };
        Error::Login(format!("{} {problem}. {advice}", path.display()))
    })
}

/// The app's identity, from the JSON file that Google Cloud provides.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub client_id: String,
    pub client_secret: Option<SecretString>,
}

impl ClientConfig {
    pub fn load(path: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct File {
            installed: Option<Installed>,
        }
        #[derive(Deserialize)]
        struct Installed {
            client_id: String,
            client_secret: Option<String>,
        }
        const ADVICE: &str = "Download the JSON for a Desktop client from Google Cloud.";

        let file: File = serde_json::from_slice(&read(path, ADVICE)?)?;
        let client = file.installed.ok_or_else(|| {
            Error::Login(format!(
                "{} isn't for a Desktop client. {ADVICE}",
                path.display()
            ))
        })?;
        Ok(Self {
            client_id: client.client_id,
            client_secret: client.client_secret.map(Into::into),
        })
    }
}

/// A finished login. The refresh token is a credential.
#[derive(Debug, Clone)]
pub struct StoredToken {
    refresh_token: SecretString,
    scopes: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct TokenFile {
    refresh_token: String,
    scopes: Vec<String>,
}

impl StoredToken {
    pub fn load(path: &Path) -> Result<Self> {
        let file: TokenFile = serde_json::from_slice(&read(path, "Run merlin-login.")?)?;
        check_scopes(&file.scopes)?;
        Ok(Self {
            refresh_token: file.refresh_token.into(),
            scopes: file.scopes,
        })
    }

    /// Replaces the file in one step, and only this user can read it.
    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_vec(&TokenFile {
            refresh_token: self.refresh_token.expose_secret().into(),
            scopes: self.scopes.clone(),
        })?;
        let folder = path.parent().unwrap_or(Path::new("."));
        let temporary = folder.join(format!(".merlin-{}.tmp", uuid::Uuid::new_v4()));
        create_private_folder(folder)
            .and_then(|()| write_private(&temporary, &json))
            .and_then(|()| fs::rename(&temporary, path))
            .map_err(|_| {
                let _ = fs::remove_file(&temporary);
                Error::Login(format!("couldn't save {}", path.display()))
            })
    }
}

fn create_private_folder(path: &Path) -> std::io::Result<()> {
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(path)
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    let mut file = file.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

pub fn client_path() -> Result<PathBuf> {
    settings_path("MERLIN_CLIENT_FILE", "client.json")
}

pub fn token_path() -> Result<PathBuf> {
    settings_path("MERLIN_TOKEN_FILE", "token.json")
}

/// A file in `~/.merlin`, unless the environment variable names another one.
fn settings_path(variable: &str, name: &str) -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(variable).filter(|path| !path.is_empty()) {
        return Ok(path.into());
    }
    std::env::home_dir()
        .map(|home| home.join(".merlin").join(name))
        .ok_or_else(|| Error::Configuration(format!("Set {variable}")))
}

/// Random text for `state` and the PKCE verifier, with over 240 bits of entropy.
fn random() -> String {
    let [a, b] = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()];
    format!("{}{}", a.simple(), b.simple())
}

pub fn authorization_url(
    client: &ClientConfig,
    redirect: &Url,
    state: &str,
    challenge: &str,
) -> Url {
    let mut url = Url::parse(AUTHORIZE).expect("valid address");
    url.query_pairs_mut().extend_pairs([
        ("client_id", client.client_id.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("response_type", "code"),
        ("scope", &SCOPES.join(" ")),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]);
    url
}

/// Reads the code from the address Google sent the browser to. Any request without the right
/// `state` is an `InvalidRequest`.
pub fn callback_code(request_target: &str, state: &str) -> Result<String> {
    let unrelated = || Error::InvalidRequest("Not a login callback".into());
    let url = Url::parse("http://127.0.0.1/")
        .and_then(|base| base.join(request_target))
        .map_err(|_| unrelated())?;
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if url.path() != "/" || value("state").as_deref() != Some(state) {
        return Err(unrelated());
    }
    value("code")
        .filter(|code| !code.is_empty())
        .ok_or_else(|| Error::Login("access was denied. Run merlin-login to try again.".into()))
}

async fn answer(stream: &mut TcpStream, state: &str) -> Option<Result<String>> {
    let mut request = Vec::new();
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        if request.len() > 16 * 1024 || stream.read_buf(&mut request).await.ok()? == 0 {
            return None;
        }
    }
    let request = String::from_utf8_lossy(&request);
    let mut line = request.lines().next()?.split(' ');
    let code = match (line.next(), line.next()) {
        (Some("GET"), Some(target)) => callback_code(target, state),
        _ => Err(Error::InvalidRequest("Not a login callback".into())),
    };
    let unrelated = matches!(code, Err(Error::InvalidRequest(_)));
    let (status, text) = if unrelated {
        (
            "400 Bad Request",
            "This isn't the login Merlin is waiting for.",
        )
    } else {
        (
            "200 OK",
            "Merlin got Google's answer. Go back to the terminal to see the result.",
        )
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    (!unrelated).then_some(code)
}

/// Waits for Google to send the browser back. Other requests are refused and ignored.
pub async fn wait_for_callback(
    listener: TcpListener,
    state: &str,
    timeout: Duration,
) -> Result<String> {
    let wait = async {
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let (mut stream, _) = accepted
                        .map_err(|_| Error::Login("couldn't receive the callback".into()))?;
                    let state = state.to_owned();
                    connections.spawn(async move { answer(&mut stream, &state).await });
                }
                Some(finished) = connections.join_next() => {
                    if let Ok(Some(code)) = finished {
                        return code;
                    }
                }
            }
        }
    };
    tokio::time::timeout(timeout, wait)
        .await
        .map_err(|_| Error::Login("nobody finished signing in before the time limit".into()))?
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: SecretString,
    #[serde(default)]
    expires_in: u64,
    refresh_token: Option<SecretString>,
    #[serde(default)]
    scope: String,
}

/// `None` means Google refused the grant.
async fn token_request(
    http: &Client,
    endpoint: &Url,
    client: &ClientConfig,
    mut form: Vec<(&str, &str)>,
) -> Result<Option<TokenResponse>> {
    form.push(("client_id", &client.client_id));
    if let Some(secret) = &client.client_secret {
        form.push(("client_secret", secret.expose_secret()));
    }
    // The original errors are dropped because they can quote the response.
    let response = http
        .post(endpoint.clone())
        .form(&form)
        .send()
        .await
        .map_err(|_| Error::Unavailable)?;
    let status = response.status();
    let body = response.bytes().await.map_err(|_| Error::Unavailable)?;
    match status {
        StatusCode::OK => Ok(Some(serde_json::from_slice(&body)?)),
        StatusCode::TOO_MANY_REQUESTS => Err(Error::RateLimited),
        status if status.is_server_error() => Err(Error::Unavailable),
        _ => {
            #[derive(Deserialize)]
            struct Refusal {
                error: String,
            }
            match serde_json::from_slice::<Refusal>(&body) {
                Ok(refusal) if refusal.error == "invalid_grant" => Ok(None),
                _ => Err(Error::Login(
                    "Google refused the app. Check the client file.".into(),
                )),
            }
        }
    }
}

/// Trades the callback's code for a login, and checks that every permission was granted.
pub async fn exchange(
    http: &Client,
    endpoint: &Url,
    client: &ClientConfig,
    code: &str,
    verifier: &str,
    redirect: &Url,
) -> Result<StoredToken> {
    let form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect.as_str()),
    ];
    let response = token_request(http, endpoint, client, form)
        .await?
        .ok_or_else(|| Error::Login("the sign-in expired. Run merlin-login again.".into()))?;
    let scopes: Vec<_> = response.scope.split_whitespace().map(Into::into).collect();
    check_scopes(&scopes)?;
    Ok(StoredToken {
        refresh_token: response
            .refresh_token
            .ok_or_else(|| Error::InvalidResponse("Google sent no refresh token".into()))?,
        scopes,
    })
}

/// Runs the whole login. `show` gets the address to open in a browser.
pub async fn login(
    client: &ClientConfig,
    endpoint: &Url,
    timeout: Duration,
    show: impl FnOnce(&Url),
) -> Result<StoredToken> {
    require_secure(endpoint)?;
    let unavailable = |_| Error::Login("couldn't open a local port".into());
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(unavailable)?;
    let port = listener.local_addr().map_err(unavailable)?.port();
    let redirect: Url = format!("http://127.0.0.1:{port}/")
        .parse()
        .expect("valid address");
    let (state, verifier) = (random(), random());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

    show(&authorization_url(client, &redirect, &state, &challenge));
    let code = wait_for_callback(listener, &state, timeout).await?;
    exchange(
        &http_client()?,
        endpoint,
        client,
        &code,
        &verifier,
        &redirect,
    )
    .await
}

/// Turns a saved login into short-lived access tokens, one refresh at a time.
pub struct RefreshingToken {
    http: Client,
    endpoint: Url,
    client: ClientConfig,
    token: StoredToken,
    current: Mutex<Option<(SecretString, Instant)>>,
}

impl RefreshingToken {
    pub fn new(endpoint: Url, client: ClientConfig, token: StoredToken) -> Result<Self> {
        require_secure(&endpoint)?;
        Ok(Self {
            http: http_client()?,
            endpoint,
            client,
            token,
            current: Mutex::new(None),
        })
    }
}

#[tonic::async_trait]
impl AccessToken for RefreshingToken {
    async fn bearer(&self) -> Result<SecretString> {
        let mut current = self.current.lock().await;
        if let Some((token, refresh_at)) = &*current
            && Instant::now() < *refresh_at
        {
            return Ok(token.clone());
        }
        let asked = Instant::now();
        let form = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", self.token.refresh_token.expose_secret()),
        ];
        let response = token_request(&self.http, &self.endpoint, &self.client, form)
            .await?
            .ok_or_else(|| {
                tracing::warn!("Google login expired. Run merlin-login.");
                Error::Unauthenticated
            })?;
        // Google's tokens last an hour, so anything longer is capped at a day.
        let lifetime = Duration::from_secs(response.expires_in.min(24 * 60 * 60));
        *current = Some((
            response.access_token.clone(),
            asked + lifetime.saturating_sub(EARLY),
        ));
        Ok(response.access_token)
    }
}
