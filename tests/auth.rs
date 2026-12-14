use std::{path::PathBuf, time::Duration};

use merlin::{
    error::Error,
    google::{auth::*, client::AccessToken},
};
use secrecy::ExposeSecret;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use url::Url;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_string_contains, method},
};

const CLIENT_JSON: &str = r#"{"installed":{
    "client_id":"sample-client","client_secret":"sample-client-secret",
    "auth_uri":"https://example.invalid/auth","token_uri":"https://example.invalid/token"}}"#;

/// A new folder under the system's temporary one, removed at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("merlin-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn client() -> ClientConfig {
    let folder = Folder::new();
    ClientConfig::load(&folder.write("client.json", CLIENT_JSON)).unwrap()
}

fn granted() -> String {
    SCOPES.join(" ")
}

fn login_response(scope: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "access_token": "sample-access", "refresh_token": "sample-refresh",
        "expires_in": 3599, "scope": scope, "token_type": "Bearer"
    }))
}

async fn token_server(response: ResponseTemplate) -> (MockServer, Url) {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(response)
        .mount(&server)
        .await;
    let endpoint = server.uri().parse().unwrap();
    (server, endpoint)
}

async fn log_in(response: ResponseTemplate) -> Result<StoredToken, Error> {
    let (_server, endpoint) = token_server(response).await;
    let redirect = "http://127.0.0.1:9004/".parse().unwrap();
    let http = reqwest::Client::new();
    exchange(&http, &endpoint, &client(), "code", "verifier", &redirect).await
}

#[test]
fn authorization_url_requests_offline_read_only_access() {
    let redirect = "http://127.0.0.1:9004/".parse().unwrap();
    let url = authorization_url(&client(), &redirect, "sample-state", "sample-challenge");
    assert!(
        url.as_str()
            .starts_with("https://accounts.google.com/o/oauth2/v2/auth?")
    );
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .1
            .into_owned()
    };
    for (name, expected) in [
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("response_type", "code"),
        ("client_id", "sample-client"),
        ("redirect_uri", "http://127.0.0.1:9004/"),
        ("state", "sample-state"),
        ("code_challenge", "sample-challenge"),
        ("code_challenge_method", "S256"),
    ] {
        assert_eq!(value(name), expected);
    }
    let mut scopes: Vec<_> = value("scope")
        .split(' ')
        .map(|scope| {
            scope
                .strip_prefix("https://www.googleapis.com/auth/")
                .unwrap()
                .to_owned()
        })
        .collect();
    scopes.sort();
    assert_eq!(
        scopes,
        [
            "classroom.announcements.readonly",
            "classroom.courses.readonly",
            "classroom.coursework.me.readonly",
            "classroom.courseworkmaterials.readonly",
            "classroom.profile.emails",
            "classroom.topics.readonly",
        ]
    );
    assert!(!url.as_str().contains("sample-client-secret"));
}

#[test]
fn callback_returns_the_code() {
    let target = "/?state=s1&code=4%2Fabc&scope=ignored";
    assert_eq!(callback_code(target, "s1").unwrap(), "4/abc");
}

#[test]
fn callback_rejects_a_wrong_state() {
    for target in ["/?state=other&code=abc", "/?code=abc", "/favicon.ico"] {
        assert!(matches!(
            callback_code(target, "s1"),
            Err(Error::InvalidRequest(_))
        ));
    }
}

#[test]
fn callback_reports_a_denied_login() {
    let error = callback_code("/?state=s1&error=access_denied", "s1").unwrap_err();
    assert!(matches!(error, Error::Login(_)));
}

async fn visit(address: std::net::SocketAddr, target: &str) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

#[tokio::test]
async fn login_ignores_requests_that_are_not_the_callback() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let waiting =
        tokio::spawn(
            async move { wait_for_callback(listener, "s1", Duration::from_secs(5)).await },
        );
    // Browsers open spare connections and leave them idle.
    let _idle = TcpStream::connect(address).await.unwrap();
    let refused = visit(address, "/?state=other&code=stolen").await;
    assert!(refused.starts_with("HTTP/1.1 400"));
    let accepted = visit(address, "/?state=s1&code=good").await;
    assert!(accepted.starts_with("HTTP/1.1 200"));
    assert!(!accepted.contains("good"));
    assert_eq!(waiting.await.unwrap().unwrap(), "good");
}

#[tokio::test]
async fn login_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let result = wait_for_callback(listener, "s1", Duration::from_millis(20)).await;
    assert!(matches!(result, Err(Error::Login(_))));
}

/// The verifier sent at the end has to match the challenge sent at the start.
#[tokio::test]
async fn a_whole_login_proves_who_started_it() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};

    let (server, endpoint) = token_server(login_response(&granted())).await;
    let (shown, address) = tokio::sync::oneshot::channel();
    let browser = tokio::spawn(async move {
        let url: Url = address.await.unwrap();
        let value = |name: &str| {
            let pair = url.query_pairs().find(|(key, _)| key == name);
            pair.unwrap().1.into_owned()
        };
        let redirect: Url = value("redirect_uri").parse().unwrap();
        let address = format!("127.0.0.1:{}", redirect.port().unwrap());
        visit(
            address.parse().unwrap(),
            &format!("/?state={}&code=sample-code", value("state")),
        )
        .await;
        value("code_challenge")
    });
    let token = login(&client(), &endpoint, Duration::from_secs(5), |url| {
        shown.send(url.clone()).unwrap();
    })
    .await;
    assert!(token.is_ok());

    let body = server.received_requests().await.unwrap().remove(0).body;
    let form: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(&body).into_owned().collect();
    assert_eq!(form["code"], "sample-code");
    assert_eq!(form["client_secret"], "sample-client-secret");
    assert!(form["code_verifier"].len() >= 43);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]));
    assert_eq!(challenge, browser.await.unwrap());
}

#[tokio::test]
async fn exchange_names_a_declined_permission() {
    let scope = granted().replace(
        "https://www.googleapis.com/auth/classroom.announcements.readonly",
        "",
    );
    let error = log_in(login_response(&scope)).await.unwrap_err();
    let text = error.to_string();
    assert!(text.contains("classroom.announcements.readonly"), "{text}");
    assert!(!text.contains("classroom.topics.readonly"), "{text}");
}

#[tokio::test]
async fn exchange_hides_what_google_said() {
    let body = json!({"error": "invalid_grant", "error_description": "upstream-body-marker"});
    let refused = ResponseTemplate::new(400).set_body_json(body);
    let odd =
        ResponseTemplate::new(200).set_body_json(json!({"access_token": ["upstream-body-marker"]}));
    for response in [refused, odd] {
        let error = log_in(response).await.unwrap_err();
        assert!(!format!("{error:?} {error}").contains("upstream-body-marker"));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn token_file_is_private() {
    use std::os::unix::fs::PermissionsExt;

    let token = log_in(login_response(&granted())).await.unwrap();
    let folder = Folder::new();
    let existing = folder.write("token.json", "old");
    std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o644)).unwrap();
    let nested = folder.0.join("new-folder").join("token.json");
    for path in [&existing, &nested] {
        token.save(path).unwrap();
        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(StoredToken::load(path).is_ok());
    }
    let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode(nested.parent().unwrap()) & 0o777, 0o700);
    // No temporary files are left behind.
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 2);
}

#[test]
fn a_saved_login_missing_a_permission_is_refused() {
    let folder = Folder::new();
    let saved = json!({"refresh_token": "sample-refresh", "scopes": [SCOPES[0]]});
    let path = folder.write("token.json", &saved.to_string());
    assert!(matches!(StoredToken::load(&path), Err(Error::Login(_))));
}

#[test]
fn missing_files_say_what_to_do() {
    let path = std::path::Path::new("/nonexistent/merlin.json");
    let token = StoredToken::load(path).unwrap_err().to_string();
    assert!(token.contains("merlin-login"), "{token}");
    let client = ClientConfig::load(path).unwrap_err().to_string();
    assert!(client.contains("/nonexistent/merlin.json"), "{client}");
    let folder = Folder::new();
    let web = folder.write("client.json", r#"{"web":{"client_id":"sample-client"}}"#);
    let web = ClientConfig::load(&web).unwrap_err().to_string();
    assert!(web.contains("Desktop"), "{web}");
}

fn access(expires_in: u64) -> Value {
    json!({"access_token": "sample-access", "expires_in": expires_in, "token_type": "Bearer"})
}

async fn refreshing(endpoint: Url) -> RefreshingToken {
    let token = log_in(login_response(&granted())).await.unwrap();
    RefreshingToken::new(endpoint, client(), token).unwrap()
}

#[tokio::test]
async fn refreshes_once_for_concurrent_calls() {
    let server = MockServer::start().await;
    Mock::given(body_string_contains("grant_type=refresh_token"))
        .and(body_string_contains("refresh_token=sample-refresh"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(access(3599))
                .set_delay(Duration::from_millis(20)),
        )
        .expect(1)
        .mount(&server)
        .await;
    let token = refreshing(server.uri().parse().unwrap()).await;
    let calls = futures::future::join_all((0..8).map(|_| token.bearer())).await;
    for call in calls {
        assert_eq!(call.unwrap().expose_secret(), "sample-access");
    }
}

#[tokio::test]
async fn refreshes_again_shortly_before_expiry() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(access(59)))
        .expect(2)
        .mount(&server)
        .await;
    let token = refreshing(server.uri().parse().unwrap()).await;
    token.bearer().await.unwrap();
    token.bearer().await.unwrap();
}

#[tokio::test]
async fn revoked_login_is_unauthenticated() {
    let revoked = ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_grant"}));
    let (_server, endpoint) = token_server(revoked).await;
    let error = refreshing(endpoint).await.bearer().await.unwrap_err();
    assert!(matches!(error, Error::Unauthenticated));

    let (_server, endpoint) = token_server(ResponseTemplate::new(503)).await;
    let error = refreshing(endpoint).await.bearer().await.unwrap_err();
    assert!(matches!(error, Error::Unavailable));
}

#[tokio::test]
async fn debug_output_hides_secrets() {
    let token = log_in(login_response(&granted())).await.unwrap();
    let text = format!("{:?} {token:?}", client());
    assert!(!text.contains("sample-client-secret"), "{text}");
    assert!(!text.contains("sample-refresh"), "{text}");
}
