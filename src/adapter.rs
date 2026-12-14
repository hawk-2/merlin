use std::sync::Arc;

use chrono::Utc;
use prost_types::Timestamp;

use crate::{
    config::{Config, Profile},
    error::{Error, Result},
    google::source::Source,
    identity::Identity,
};

#[derive(Clone)]
pub struct Adapter {
    pub config: Arc<Config>,
    pub identity: Identity,
    pub connection_id: String,
    pub established_at: Timestamp,

    pub(crate) source: Arc<dyn Source>,
    pub(crate) page_key: uuid::Uuid,
}

impl Adapter {
    pub fn new(config: Config, source: Arc<dyn Source>) -> Result<Self> {
        if source.fixture() != (config.profile == Profile::Fixture) {
            return Err(Error::Configuration(
                "The data source doesn't match the configured profile".into(),
            ));
        }
        let identity = Identity::new(config.instance_id.clone())?;
        let now = Utc::now();

        Ok(Self {
            config: Arc::new(config),
            identity,
            connection_id: uuid::Uuid::new_v4().to_string(),
            established_at: Timestamp {
                seconds: now.timestamp(),
                nanos: now.timestamp_subsec_nanos() as i32,
            },
            source,
            page_key: uuid::Uuid::new_v4(),
        })
    }
}
