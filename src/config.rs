use chrono_tz::Tz;

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Fixture,
    Google,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub profile: Profile,
    pub instance_id: String,
    pub timezone: Tz,
}

impl Config {
    pub fn fixture() -> Self {
        Self {
            profile: Profile::Fixture,
            instance_id: "merlin-fixture".into(),
            timezone: Tz::America__New_York,
        }
    }

    pub fn google(timezone: &str) -> Result<Self> {
        Ok(Self {
            profile: Profile::Google,
            instance_id: "classroom.google.com".into(),
            timezone: timezone
                .parse()
                .map_err(|_| Error::Configuration("Invalid IANA timezone".into()))?,
        })
    }
}
