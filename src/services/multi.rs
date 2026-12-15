use crate::google::{
    client::{API, AccessToken, GoogleSource},
    source::FixtureSource,
};
use crate::{adapter::Adapter, config::Config};
use lmspec::common::v1::authorization_package::Credential;
use sha2::{Digest, Sha256};
use std::{convert::Infallible, sync::Arc};
use tonic::{
    Status,
    body::Body,
    codegen::http::{Request, Response},
};
use tower::{Service, ServiceExt};
struct OneCall(secrecy::SecretString);
#[tonic::async_trait]
impl AccessToken for OneCall {
    async fn bearer(&self) -> crate::error::Result<secrecy::SecretString> {
        Ok(self.0.clone())
    }
}

fn for_call(
    config: Config,
    fixture: bool,
    header: Option<&[u8]>,
    salt: uuid::Uuid,
) -> anyhow::Result<tonic::service::Routes> {
    let credential = if let Some(raw) = header {
        let auth =
            lmspec::authorization::decode(raw).ok_or_else(|| anyhow::anyhow!("Invalid package"))?;
        anyhow::ensure!(auth.instance_id == config.instance_id, "Wrong instance");
        auth.credential
    } else {
        None
    };
    let mut adapter = match credential {
        None if fixture => fixture_adapter(config, String::new())?,
        Some(Credential::FixtureSubject(subject)) if fixture && subject.len() <= 80 => {
            fixture_adapter(config, subject)?
        }
        Some(Credential::GoogleAccessToken(value)) if !fixture => {
            let client = GoogleSource::new(API.parse()?, Arc::new(OneCall(value.into())))?;
            Adapter::new(config, Arc::new(client))?
        }
        _ => anyhow::bail!("Wrong credential"),
    };
    // Stable within a process for continuation requests, without retaining a credential registry.
    let key = Sha256::new()
        .chain_update(salt.as_bytes())
        .chain_update(header.unwrap_or_default())
        .finalize();
    adapter.page_key = uuid::Uuid::from_slice(&key[..16])?;
    adapter.connection_id = uuid::Uuid::from_slice(&key[16..])?.to_string();
    Ok(super::build_routes(adapter, |_| Ok(()))?.prepare())
}
fn fixture_adapter(config: Config, subject: String) -> anyhow::Result<Adapter> {
    let mut data: serde_json::Value =
        serde_json::from_str(include_str!("../../fixtures/classroom.json"))?;
    if !subject.is_empty() {
        data["courses"][0]["name"] = subject.into();
    }
    Ok(Adapter::new(
        config,
        Arc::new(FixtureSource::from_json(&data.to_string())?),
    )?)
}

pub fn service(
    config: Config,
    fixture: bool,
) -> impl Service<Request<Body>, Response = Response<Body>, Error = Infallible, Future: Send>
+ Send
+ Clone
+ 'static {
    let salt = uuid::Uuid::new_v4();
    tower::service_fn(move |mut req: Request<Body>| {
        let mut headers = req.headers().get_all("authorization").iter();
        let raw = headers.next().map(|h| h.as_bytes());
        let routes = if headers.next().is_some() {
            None
        } else {
            for_call(config.clone(), fixture, raw, salt).ok()
        };
        req.headers_mut().remove("authorization");
        async move {
            match routes {
                Some(routes) => routes.oneshot(req).await,
                None => Ok(Status::unauthenticated("Invalid LMSpec authorization").into_http()),
            }
        }
    })
}
