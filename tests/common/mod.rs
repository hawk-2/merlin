use std::sync::Arc;

use merlin::{adapter::Adapter, config::Config, google::source::FixtureSource};

pub fn adapter() -> Adapter {
    let source = FixtureSource::from_json(include_str!("../../fixtures/classroom.json")).unwrap();
    Adapter::new(Config::fixture(), Arc::new(source)).unwrap()
}
