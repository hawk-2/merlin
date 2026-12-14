use lmspec::common::v1::ResourceKind;
use merlin::{
    error::Error,
    identity::{Identity, scoped},
};

#[test]
fn identity_roundtrip() {
    let identity = Identity::new("test-class").unwrap();
    let reference = identity.reference(ResourceKind::Assignment, "101:1");

    assert_eq!(reference.provider_id, "google-classroom");
    assert_eq!(reference.instance_id, "test-class");
    assert_eq!(reference.resource_id, "101:1");
    assert_eq!(
        identity
            .validate(&reference, ResourceKind::Assignment)
            .unwrap(),
        "101:1",
    );
}

#[test]
fn scoped_ids_preserve_component_boundaries() {
    assert_eq!(scoped("12", "3"), "12:3");
    assert_ne!(scoped("12", "3"), scoped("1", "23"));
    assert_ne!(scoped("12", "3"), scoped("3", "12"));
}

#[test]
fn rejects_references_with_the_wrong_shape() {
    use ResourceKind::*;
    let identity = Identity::new("test-class").unwrap();
    let rejected = |reference, kind| {
        matches!(
            identity.validate(&reference, kind),
            Err(Error::InvalidRequest(_))
        )
    };

    for id in ["", "101", "101:1:2", "101:", ":1", "101: "] {
        assert!(
            rejected(identity.reference(Assignment, id), Assignment),
            "{id:?}"
        );
    }
    assert!(rejected(identity.reference(Course, "101:1"), Course));
    assert!(rejected(identity.reference(Grade, "101:1"), Grade));
    assert!(
        identity
            .validate(&identity.reference(Grade, "101:1:900"), Grade)
            .is_ok()
    );

    assert!(rejected(identity.reference(Topic, "101:1"), Assignment));
    let other = Identity::new("other-class").unwrap();
    assert!(rejected(other.reference(Assignment, "101:1"), Assignment));
    let mut reference = identity.reference(Assignment, "101:1");
    reference.provider_id = "blackbaud".into();
    assert!(rejected(reference, Assignment));
}
