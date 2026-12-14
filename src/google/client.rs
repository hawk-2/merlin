use std::{collections::HashSet, sync::Arc, time::Duration};

use reqwest::{StatusCode, redirect::Policy};
use secrecy::{ExposeSecret, SecretString};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use url::{Host, Url};

use super::{
    models::{
        Announcement, Course, CourseWork, CourseWorkMaterial, StudentSubmission, Topic, UserProfile,
    },
    source::Source,
};
use crate::{
    error::{Error, Result},
    identity::scoped,
};

pub const API: &str = "https://classroom.googleapis.com/";

/// Supplies the credential for each request, refreshing it when needed.
#[tonic::async_trait]
pub trait AccessToken: Send + Sync {
    async fn bearer(&self) -> Result<SecretString>;
}

/// Reads a student's data from Google's Classroom REST API.
pub struct GoogleSource {
    http: reqwest::Client,
    base: Url,
    token: Arc<dyn AccessToken>,
}

/// An HTTP client for requests that carry credentials.
pub(crate) fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(Policy::none())
        .build()
        .map_err(|_| Error::Configuration("Could not set up the HTTP client".into()))
}

pub(crate) fn require_secure(url: &Url) -> Result<()> {
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    };
    if url.scheme() == "https" || (url.scheme() == "http" && loopback) {
        return Ok(());
    }
    Err(Error::Configuration("Expected an HTTPS address".into()))
}

impl GoogleSource {
    pub fn new(base: Url, token: Arc<dyn AccessToken>) -> Result<Self> {
        require_secure(&base)?;
        Ok(Self {
            http: http_client()?,
            base,
            token,
        })
    }

    /// `path` is split on `/`, so IDs can't add segments of their own.
    async fn get(&self, path: &[&str], query: &[(&str, &str)]) -> Result<Vec<u8>> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| Error::Configuration("Expected an HTTPS address".into()))?
            .pop_if_empty()
            .push("v1")
            .extend(path);
        // The original errors are dropped because they can quote the address or the response.
        let response = self
            .http
            .get(url)
            .query(query)
            .bearer_auth(self.token.bearer().await?.expose_secret())
            .send()
            .await
            .map_err(|_| Error::Unavailable)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => {
                tracing::warn!("Google refused the login. Run merlin-login.");
                return Err(Error::Unauthenticated);
            }
            StatusCode::FORBIDDEN => return Err(Error::PermissionDenied),
            StatusCode::NOT_FOUND => return Err(Error::NotFound),
            StatusCode::TOO_MANY_REQUESTS => return Err(Error::RateLimited),
            status if status.is_server_error() => return Err(Error::Unavailable),
            status => {
                return Err(Error::InvalidResponse(format!(
                    "Google answered with HTTP {}",
                    status.as_u16()
                )));
            }
        }
        let body = response.bytes().await.map_err(|_| Error::Unavailable)?;
        Ok(body.into())
    }

    /// Reads every page of a list. `id` finds repeated items, which are dropped.
    async fn list<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
        field: &str,
        id: impl Fn(&T) -> String,
    ) -> Result<Vec<T>> {
        let mut items = Vec::new();
        let mut seen_items = HashSet::new();
        let mut seen_tokens = HashSet::new();
        let mut token: Option<String> = None;
        loop {
            let mut query = query.to_vec();
            if let Some(token) = &token {
                query.push(("pageToken", token));
            }
            let mut page: Map<String, Value> =
                serde_json::from_slice(&self.get(path, &query).await?)?;
            // Google leaves out empty lists.
            if let Some(rows) = page.remove(field) {
                let rows: Vec<T> = serde_json::from_value(rows)?;
                items.extend(rows.into_iter().filter(|row| seen_items.insert(id(row))));
            }
            let next = match page.remove("nextPageToken") {
                Some(Value::String(next)) if !next.is_empty() => next,
                _ => return Ok(items),
            };
            if !seen_tokens.insert(next.clone()) {
                return Err(Error::InvalidResponse("Repeated page token".into()));
            }
            token = Some(next);
        }
    }
}

#[tonic::async_trait]
impl Source for GoogleSource {
    async fn current_user(&self) -> Result<UserProfile> {
        let body = self.get(&["userProfiles", "me"], &[]).await?;
        Ok(serde_json::from_slice(&body)?)
    }

    async fn courses(&self) -> Result<Vec<Course>> {
        let query = [("studentId", "me"), ("courseStates", "ACTIVE")];
        self.list(&["courses"], &query, "courses", |row: &Course| {
            row.id.clone()
        })
        .await
    }

    async fn course_work(&self, course_id: &str) -> Result<Vec<CourseWork>> {
        let path = ["courses", course_id, "courseWork"];
        self.list(&path, &[], "courseWork", |row: &CourseWork| row.id.clone())
            .await
    }

    async fn submissions(&self, course_id: &str) -> Result<Vec<StudentSubmission>> {
        // "-" means every assignment in the class.
        let path = [
            "courses",
            course_id,
            "courseWork",
            "-",
            "studentSubmissions",
        ];
        self.list(
            &path,
            &[("userId", "me")],
            "studentSubmissions",
            // Submission IDs are only unique within an assignment.
            |row: &StudentSubmission| scoped(&row.course_work_id, &row.id),
        )
        .await
    }

    async fn topics(&self, course_id: &str) -> Result<Vec<Topic>> {
        let path = ["courses", course_id, "topics"];
        self.list(&path, &[], "topic", |row: &Topic| row.topic_id.clone())
            .await
    }

    async fn materials(&self, course_id: &str) -> Result<Vec<CourseWorkMaterial>> {
        let path = ["courses", course_id, "courseWorkMaterials"];
        self.list(
            &path,
            &[],
            "courseWorkMaterial",
            |row: &CourseWorkMaterial| row.id.clone(),
        )
        .await
    }

    async fn announcements(&self, course_id: &str) -> Result<Vec<Announcement>> {
        let path = ["courses", course_id, "announcements"];
        self.list(&path, &[], "announcements", |row: &Announcement| {
            row.id.clone()
        })
        .await
    }
}
