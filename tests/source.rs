use merlin::google::source::{FixtureSource, Source};

#[tokio::test]
async fn fixture_scopes_records_to_their_course() {
    let source = FixtureSource::from_json(include_str!("../fixtures/classroom.json")).unwrap();
    assert_eq!(source.courses().await.unwrap().len(), 2);
    for course in ["101", "102"] {
        let work = source.course_work(course).await.unwrap();
        assert!(work.iter().any(|w| w.id == "1"));
        assert!(work.iter().all(|w| w.course_id == course));
    }
    assert!(source.course_work("999").await.unwrap().is_empty());
}

#[test]
fn rejects_ids_that_break_the_format() {
    let valid = include_str!("../fixtures/classroom.json");
    for (good, bad) in [
        (r#""id": "101""#, r#""id": """#),
        (r#""id": "1""#, r#""id": "1:2""#),
        (r#""topicId": "10""#, r#""topicId": "1:0""#),
        (r#""courseWorkId": "1""#, r#""courseWorkId": " ""#),
    ] {
        let broken = valid.replacen(good, bad, 1);
        assert_ne!(broken, valid, "{good} is not in the fixture");
        assert!(FixtureSource::from_json(&broken).is_err(), "accepted {bad}");
    }
}

#[test]
fn the_profile_must_match_the_source() {
    use merlin::{adapter::Adapter, config::Config};
    use std::sync::Arc;

    let source =
        || Arc::new(FixtureSource::from_json(include_str!("../fixtures/classroom.json")).unwrap());
    assert!(Adapter::new(Config::fixture(), source()).is_ok());
    let google = Config::google("America/New_York").unwrap();
    assert!(Adapter::new(google, source()).is_err());
    assert!(Config::google("Nowhere/Special").is_err());
}
