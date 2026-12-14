use lmspec::{
    academic::v1::{Course, Section, User},
    common::v1::{ResourceKind as Kind, ResourceMetadata},
};

use super::{content, metadata};
use crate::{
    error::{Error, Result},
    google::models::{self as google, UserProfile},
    identity::Identity,
};

/// The email address is left out on purpose. It's only fetched because Google's profile
/// lookup needs a scope that includes it.
pub fn user(identity: &Identity, row: &UserProfile) -> User {
    let name = row.name.clone().unwrap_or_default();
    User {
        metadata: Some(identity.metadata(Kind::User, &row.id)),
        display_name: name.full_name.unwrap_or_default(),
        given_name: name.given_name,
        family_name: name.family_name,
        ..Default::default()
    }
}

fn class_metadata(
    identity: &Identity,
    kind: Kind,
    row: &google::Course,
) -> Result<ResourceMetadata> {
    if row.name.trim().is_empty() {
        return Err(Error::InvalidResponse("Empty class name".into()));
    }
    Ok(metadata(
        identity,
        kind,
        row.id.clone(),
        row.alternate_link.as_deref(),
        row.creation_time.as_deref(),
        row.update_time.as_deref(),
    ))
}

pub fn course(identity: &Identity, row: &google::Course) -> Result<Course> {
    Ok(Course {
        metadata: Some(class_metadata(identity, Kind::Course, row)?),
        title: row.name.clone(),
        description: content(row.description.as_deref(), &[]),
        ..Default::default()
    })
}

pub fn section(identity: &Identity, row: &google::Course) -> Result<Section> {
    Ok(Section {
        metadata: Some(class_metadata(identity, Kind::Section, row)?),
        course: Some(identity.reference(Kind::Course, &row.id)),
        title: row.name.clone(),
        code: row.section.clone(),
        room: row.room.clone(),
        archived: row.course_state.as_deref().map(|state| state == "ARCHIVED"),
        ..Default::default()
    })
}
