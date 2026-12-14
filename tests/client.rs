use std::{sync::Arc, time::Duration};

use lmspec::classroom::v1::{ListAssignmentsRequest, classroom_service_server::ClassroomService};
use merlin::{
    adapter::Adapter,
    config::Config,
    error::{Error, Result},
    google::{
        client::{AccessToken, GoogleSource},
        source::Source,
    },
    services::classroom::ClassroomRpc,
};
use secrecy::SecretString;
use serde_json::{Value, json};
use tonic::{Code, Request};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path, query_param, query_param_is_missing},
};

const TOKEN: &str = "sample-bearer-value";
const MARKER: &str = "upstream-body-marker";

struct Fixed;

#[tonic::async_trait]
impl AccessToken for Fixed {
    async fn bearer(&self) -> Result<SecretString> {
        Ok(TOKEN.into())
    }
}

fn source(server: &MockServer) -> GoogleSource {
    GoogleSource::new(server.uri().parse().unwrap(), Arc::new(Fixed)).unwrap()
}

fn adapter(server: &MockServer) -> Adapter {
    let config = Config::google("America/New_York").unwrap();
    Adapter::new(config, Arc::new(source(server))).unwrap()
}

fn json_body(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn work(course: &str, id: &str) -> Value {
    json!({"courseId": course, "id": id, "title": format!("Work {id}")})
}

async fn two_courses(server: &MockServer) {
    Mock::given(path("/v1/courses"))
        .and(query_param("studentId", "me"))
        .and(query_param("courseStates", "ACTIVE"))
        .respond_with(json_body(json!({"courses": [
            {"id": "101", "name": "Sample Biology"},
            {"id": "102", "name": "Sample History"}
        ]})))
        .mount(server)
        .await;
}

async fn list(server: &MockServer) -> std::result::Result<usize, tonic::Status> {
    ClassroomRpc::new(adapter(server))
        .list_assignments(Request::new(ListAssignmentsRequest::default()))
        .await
        .map(|list| list.into_inner().assignments.len())
}

#[tokio::test]
async fn reads_each_kind_of_record_from_its_own_address() {
    let server = MockServer::start().await;
    two_courses(&server).await;
    for (address, body) in [
        ("/v1/userProfiles/me", json!({"id": "900"})),
        (
            "/v1/courses/101/courseWork",
            json!({"courseWork": [work("101", "1")]}),
        ),
        (
            "/v1/courses/101/topics",
            json!({"topic": [{"courseId": "101", "topicId": "10", "name": "Cells"}]}),
        ),
        (
            "/v1/courses/101/courseWorkMaterials",
            json!({"courseWorkMaterial": [{"courseId": "101", "id": "20"}]}),
        ),
        (
            "/v1/courses/101/announcements",
            json!({"announcements": [{"courseId": "101", "id": "30"}]}),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(address))
            .and(header("authorization", format!("Bearer {TOKEN}")))
            .respond_with(json_body(body))
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(path("/v1/courses/101/courseWork/-/studentSubmissions"))
        .and(query_param("userId", "me"))
        .respond_with(json_body(json!({"studentSubmissions": [
            {"courseId": "101", "courseWorkId": "1", "id": "s1", "userId": "900"}
        ]})))
        .expect(1)
        .mount(&server)
        .await;

    let source = source(&server);
    assert_eq!(source.current_user().await.unwrap().id, "900");
    assert_eq!(source.courses().await.unwrap().len(), 2);
    assert_eq!(source.course_work("101").await.unwrap()[0].id, "1");
    assert_eq!(source.submissions("101").await.unwrap()[0].id, "s1");
    assert_eq!(source.topics("101").await.unwrap()[0].topic_id, "10");
    assert_eq!(source.materials("101").await.unwrap()[0].id, "20");
    assert_eq!(source.announcements("101").await.unwrap()[0].id, "30");
    assert!(!source.fixture());
}

#[tokio::test]
async fn follows_page_tokens_to_the_end() {
    let server = MockServer::start().await;
    let address = || path("/v1/courses/101/courseWork");
    Mock::given(address())
        .and(query_param_is_missing("pageToken"))
        .respond_with(json_body(
            json!({"courseWork": [work("101", "1")], "nextPageToken": "next"}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(address())
        .and(query_param("pageToken", "next"))
        .respond_with(json_body(json!({"courseWork": [work("101", "2")]})))
        .expect(1)
        .mount(&server)
        .await;
    let rows = source(&server).course_work("101").await.unwrap();
    assert_eq!(rows.len(), 2);
}

#[tokio::test]
async fn stops_on_a_repeated_page_token() {
    let server = MockServer::start().await;
    Mock::given(path("/v1/courses/101/courseWork"))
        .respond_with(json_body(json!({"nextPageToken": "again"})))
        .expect(2)
        .mount(&server)
        .await;
    let error = source(&server).course_work("101").await.unwrap_err();
    assert!(matches!(error, Error::InvalidResponse(_)));
}

#[tokio::test]
async fn an_empty_list_is_not_an_error() {
    let server = MockServer::start().await;
    Mock::given(path("/v1/courses/101/topics"))
        .respond_with(json_body(json!({})))
        .mount(&server)
        .await;
    assert!(source(&server).topics("101").await.unwrap().is_empty());
}

#[tokio::test]
async fn repeated_items_across_pages_appear_once() {
    let server = MockServer::start().await;
    let address = || path("/v1/courses/101/courseWork");
    Mock::given(address())
        .and(query_param_is_missing("pageToken"))
        .respond_with(json_body(
            json!({"courseWork": [work("101", "1")], "nextPageToken": "next"}),
        ))
        .mount(&server)
        .await;
    Mock::given(address())
        .and(query_param("pageToken", "next"))
        .respond_with(json_body(
            json!({"courseWork": [work("101", "1"), work("101", "2")]}),
        ))
        .mount(&server)
        .await;
    let rows = source(&server).course_work("101").await.unwrap();
    let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["1", "2"]);
}

/// Google only promises that submission IDs are unique within one assignment.
#[tokio::test]
async fn submissions_with_the_same_id_in_two_assignments_are_kept() {
    let server = MockServer::start().await;
    let row =
        |work: &str| json!({"courseId": "101", "courseWorkId": work, "id": "s1", "userId": "900"});
    Mock::given(path("/v1/courses/101/courseWork/-/studentSubmissions"))
        .respond_with(json_body(
            json!({"studentSubmissions": [row("1"), row("2"), row("2")]}),
        ))
        .mount(&server)
        .await;
    assert_eq!(source(&server).submissions("101").await.unwrap().len(), 2);
}

async fn error_for(response: ResponseTemplate) -> Error {
    let server = MockServer::start().await;
    Mock::given(path("/v1/courses/101/courseWork"))
        .respond_with(response)
        .mount(&server)
        .await;
    source(&server).course_work("101").await.unwrap_err()
}

#[tokio::test]
async fn maps_http_status() {
    let error = |code| error_for(ResponseTemplate::new(code));
    assert!(matches!(error(401).await, Error::Unauthenticated));
    assert!(matches!(error(403).await, Error::PermissionDenied));
    assert!(matches!(error(404).await, Error::NotFound));
    assert!(matches!(error(429).await, Error::RateLimited));
    assert!(matches!(error(503).await, Error::Unavailable));
    // Redirects could carry the credential somewhere else, so they aren't followed.
    let redirect = ResponseTemplate::new(302).insert_header("location", "https://example.invalid");
    assert!(matches!(
        error_for(redirect).await,
        Error::InvalidResponse(_)
    ));
}

#[tokio::test]
async fn errors_are_sanitized() {
    let mut errors = Vec::new();
    for code in [400, 401, 403, 404, 429, 503] {
        let body = json!({"error": {"message": MARKER}});
        errors.push(error_for(ResponseTemplate::new(code).set_body_json(body)).await);
    }
    // Wrong types, which serde would otherwise quote.
    errors.push(error_for(json_body(json!({"courseWork": MARKER}))).await);
    errors.push(
        error_for(json_body(
            json!({"courseWork": [{"courseId": "101", "id": "1", "maxPoints": MARKER}]}),
        ))
        .await,
    );
    errors.push(error_for(ResponseTemplate::new(200).set_body_string(MARKER)).await);
    // Nothing is listening here.
    let closed = GoogleSource::new("http://127.0.0.1:9/".parse().unwrap(), Arc::new(Fixed))
        .unwrap()
        .course_work(MARKER)
        .await
        .unwrap_err();
    assert!(matches!(closed, Error::Unavailable));
    errors.push(closed);

    for error in errors {
        let text = format!("{error:?} {error}");
        let status = format!("{:?}", tonic::Status::from(error));
        for secret in [TOKEN, MARKER] {
            assert!(!text.contains(secret), "{text}");
            assert!(!status.contains(secret), "{status}");
        }
    }
}

#[test]
fn credentials_are_only_sent_over_https_or_loopback() {
    for (base, allowed) in [
        ("https://classroom.googleapis.com/", true),
        ("http://127.0.0.1:9/", true),
        ("http://classroom.googleapis.com/", false),
    ] {
        let source = GoogleSource::new(base.parse().unwrap(), Arc::new(Fixed));
        assert_eq!(source.is_ok(), allowed, "{base}");
    }
}

#[tokio::test]
async fn one_refused_course_fails_the_list() {
    let server = MockServer::start().await;
    two_courses(&server).await;
    Mock::given(path("/v1/courses/101/courseWork"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    Mock::given(path("/v1/courses/102/courseWork"))
        .respond_with(json_body(json!({"courseWork": [work("102", "1")]})))
        .mount(&server)
        .await;
    assert_eq!(
        list(&server).await.unwrap_err().code(),
        Code::PermissionDenied
    );

    // The other class can still be read on its own.
    let adapter = adapter(&server);
    let query = ListAssignmentsRequest {
        section: Some(
            adapter
                .identity
                .reference(lmspec::common::v1::ResourceKind::Section, "102"),
        ),
        ..Default::default()
    };
    let only = ClassroomRpc::new(adapter)
        .list_assignments(Request::new(query))
        .await
        .unwrap();
    assert_eq!(only.into_inner().assignments.len(), 1);
}

#[tokio::test]
async fn all_courses_refused_is_permission_denied() {
    let server = MockServer::start().await;
    two_courses(&server).await;
    for course in ["101", "102"] {
        Mock::given(path(format!("/v1/courses/{course}/courseWork")))
            .respond_with(ResponseTemplate::new(403))
            .mount(&server)
            .await;
    }
    assert_eq!(
        list(&server).await.unwrap_err().code(),
        Code::PermissionDenied
    );
}

#[tokio::test]
async fn the_reported_error_does_not_depend_on_timing() {
    for slow in ["101", "102"] {
        let server = MockServer::start().await;
        two_courses(&server).await;
        for (course, code) in [("101", 403), ("102", 503)] {
            let delay = if course == slow { 60 } else { 0 };
            Mock::given(path(format!("/v1/courses/{course}/courseWork")))
                .respond_with(ResponseTemplate::new(code).set_delay(Duration::from_millis(delay)))
                .mount(&server)
                .await;
        }
        assert_eq!(
            list(&server).await.unwrap_err().code(),
            Code::PermissionDenied,
            "slow class {slow}"
        );
    }
}
