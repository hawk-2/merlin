use lmspec::{
    assessment::v1::{GradeStatus, PointsGrade, grade_value::Value},
    classroom::v1::{AssignmentKind, MaterialKind, ProgressStatus, SubmissionStatus},
    common::v1::{ResourceMetadata, content_block::Block},
};
use merlin::{
    error::Error,
    google::models::*,
    identity::Identity,
    mapping::{academic, assessment::grade, classroom::*, time::due},
};

fn identity() -> Identity {
    Identity::new("test-class").unwrap()
}

fn work() -> CourseWork {
    CourseWork {
        course_id: "101".into(),
        id: "1".into(),
        title: "Sample work".into(),
        max_points: Some(10.0),
        ..Default::default()
    }
}

/// History entries are one minute apart, in the order given.
fn sub(state: &str, history: &[&str]) -> StudentSubmission {
    StudentSubmission {
        course_id: "101".into(),
        course_work_id: "1".into(),
        id: "s1".into(),
        user_id: "900".into(),
        state: Some(state.into()),
        submission_history: history
            .iter()
            .enumerate()
            .map(|(minute, state)| HistoryEntry {
                state_history: Some(StateHistory {
                    state: Some((*state).into()),
                    state_timestamp: Some(format!("2026-12-22T00:{minute:02}:00Z")),
                }),
            })
            .collect(),
        ..Default::default()
    }
}

fn resource_id(metadata: &Option<ResourceMetadata>) -> &str {
    &metadata
        .as_ref()
        .unwrap()
        .r#ref
        .as_ref()
        .unwrap()
        .resource_id
}

#[test]
fn due_dates_are_utc_instants() {
    let date = Date {
        year: 2026,
        month: 12,
        day: 22,
    };
    let at = |time: Option<TimeOfDay>| due(Some(&date), time.as_ref()).unwrap().seconds;
    assert_eq!(at(Some(TimeOfDay::default())), 1_797_897_600); // 00:00 UTC
    assert_eq!(at(None), 1_797_897_600 + 23 * 3600 + 59 * 60); // 23:59 UTC
    assert!(due(None, None).is_none());
    let impossible = Date {
        year: 2026,
        month: 2,
        day: 30,
    };
    assert!(due(Some(&impossible), None).is_none());
    let midnight_twice = TimeOfDay {
        hours: 24,
        ..Default::default()
    };
    assert!(due(Some(&date), Some(&midnight_twice)).is_none());
}

#[test]
fn progress_follows_the_state_table() {
    use ProgressStatus::*;
    for (state, history, expected) in [
        ("NEW", vec![], NotStarted),
        ("CREATED", vec!["CREATED"], Unspecified),
        ("TURNED_IN", vec!["CREATED", "TURNED_IN"], Completed),
        (
            "RETURNED",
            vec!["CREATED", "TURNED_IN", "RETURNED"],
            Completed,
        ),
        ("RETURNED", vec!["CREATED", "RETURNED"], Unspecified),
        (
            "RETURNED",
            vec!["TURNED_IN", "RECLAIMED_BY_STUDENT", "RETURNED"],
            Unspecified,
        ),
        (
            "RETURNED",
            vec!["TURNED_IN", "RECLAIMED_BY_STUDENT", "TURNED_IN", "RETURNED"],
            Completed,
        ),
        (
            "RETURNED",
            vec!["TURNED_IN", "STUDENT_EDITED_AFTER_TURN_IN", "RETURNED"],
            Completed,
        ),
        ("RETURNED", vec![], Unspecified),
        (
            "RECLAIMED_BY_STUDENT",
            vec!["TURNED_IN", "RECLAIMED_BY_STUDENT"],
            InProgress,
        ),
        ("SOMETHING_NEW", vec![], Unspecified),
    ] {
        let item = student_assignment(&identity(), &work(), &sub(state, &history));
        assert_eq!(item.progress(), expected, "{state} {history:?}");
        assert_eq!(
            (item.missing, item.exempt, item.incomplete),
            (None, None, None)
        );
    }
}

#[test]
fn submission_status_follows_the_state_table() {
    use SubmissionStatus::*;
    assert!(submission(&identity(), &sub("NEW", &[])).is_none());
    for (state, expected) in [
        ("CREATED", Draft),
        ("TURNED_IN", Submitted),
        ("RETURNED", Returned),
        ("RECLAIMED_BY_STUDENT", Withdrawn),
        ("SOMETHING_NEW", Unspecified),
    ] {
        let item = submission(&identity(), &sub(state, &[])).unwrap();
        assert_eq!(item.status(), expected, "{state}");
    }
}

#[test]
fn history_is_read_in_time_order() {
    let mut row = sub(
        "RETURNED",
        &["TURNED_IN", "RECLAIMED_BY_STUDENT", "RETURNED"],
    );
    row.submission_history.reverse();
    let item = student_assignment(&identity(), &work(), &row);
    assert_eq!(item.progress(), ProgressStatus::Unspecified);

    let mut row = sub("RETURNED", &["CREATED", "TURNED_IN", "RETURNED"]);
    row.submission_history[0]
        .state_history
        .as_mut()
        .unwrap()
        .state_timestamp = None;
    let item = student_assignment(&identity(), &work(), &row);
    assert_eq!(item.progress(), ProgressStatus::Unspecified);
}

#[test]
fn completion_time_is_the_turn_in_still_in_effect() {
    let completed = |state, history: &[&str]| {
        student_assignment(&identity(), &work(), &sub(state, history))
            .completed_at
            .map(|at| (at.seconds - 1_797_897_600) / 60)
    };
    let resubmitted = ["TURNED_IN", "RECLAIMED_BY_STUDENT", "TURNED_IN", "RETURNED"];
    assert_eq!(completed("RETURNED", &resubmitted), Some(2));
    assert_eq!(completed("RECLAIMED_BY_STUDENT", &resubmitted[..2]), None);
    assert_eq!(completed("TURNED_IN", &[]), None);
}

#[test]
fn late_keeps_false_and_absent_apart() {
    for late in [Some(false), Some(true), None] {
        let mut row = sub("TURNED_IN", &["TURNED_IN"]);
        row.late = late;
        assert_eq!(student_assignment(&identity(), &work(), &row).late, late);
        assert_eq!(submission(&identity(), &row).unwrap().late, late);
    }
}

#[test]
fn zero_is_a_grade_and_absent_is_not() {
    let mut row = sub("RETURNED", &["TURNED_IN", "RETURNED"]);
    assert!(grade(&identity(), &work(), &row).is_none());
    assert!(
        student_assignment(&identity(), &work(), &row)
            .grade
            .is_none()
    );
    row.assigned_grade = Some(0.0);
    let grade = grade(&identity(), &work(), &row).unwrap();
    assert_eq!(grade.status(), GradeStatus::Published);
    assert_eq!(
        grade.value.unwrap().value,
        Some(Value::Points(PointsGrade {
            earned: 0.0,
            maximum: Some(10.0)
        }))
    );
    assert_eq!(
        student_assignment(&identity(), &work(), &row).grade,
        grade.metadata.unwrap().r#ref
    );
}

#[test]
fn grades_keep_fractions_and_unknown_maximums() {
    let mut row = sub("RETURNED", &[]);
    row.assigned_grade = Some(9.5);
    let mut work = work();
    work.max_points = None;
    assert_eq!(
        grade(&identity(), &work, &row)
            .unwrap()
            .value
            .unwrap()
            .value,
        Some(Value::Points(PointsGrade {
            earned: 9.5,
            maximum: None
        }))
    );
}

#[test]
fn a_grade_stays_published_after_a_take_back() {
    let mut row = sub("RECLAIMED_BY_STUDENT", &[]);
    row.assigned_grade = Some(8.0);
    assert_eq!(
        grade(&identity(), &work(), &row).unwrap().status(),
        GradeStatus::Published
    );
}

#[test]
fn ids_include_the_class() {
    let row = {
        let mut row = sub("RETURNED", &[]);
        row.assigned_grade = Some(1.0);
        row
    };
    let progress = student_assignment(&identity(), &work(), &row);
    assert_eq!(resource_id(&progress.metadata), "101:1:900");
    assert_eq!(progress.assignment.unwrap().resource_id, "101:1");
    assert_eq!(progress.student.unwrap().resource_id, "900");
    assert_eq!(progress.latest_submission.unwrap().resource_id, "101:1:s1");
    let grade = grade(&identity(), &work(), &row).unwrap();
    assert_eq!(resource_id(&grade.metadata), "101:1:900");
    assert_eq!(grade.section.unwrap().resource_id, "101");
}

#[test]
fn email_is_never_exposed() {
    let user = academic::user(
        &identity(),
        &UserProfile {
            id: "900".into(),
            email_address: Some("sample.student@example.invalid".into()),
            ..Default::default()
        },
    );
    assert_eq!(resource_id(&user.metadata), "900");
    assert_eq!(user.email, None);
}

#[test]
fn classes_become_a_course_and_a_section() {
    let row = Course {
        id: "101".into(),
        name: "Sample Biology".into(),
        section: Some("Period 2".into()),
        room: Some("301".into()),
        course_state: Some("ACTIVE".into()),
        ..Default::default()
    };
    assert_eq!(
        academic::course(&identity(), &row).unwrap().title,
        "Sample Biology"
    );
    let section = academic::section(&identity(), &row).unwrap();
    assert_eq!(section.title, "Sample Biology");
    assert_eq!(section.code.as_deref(), Some("Period 2"));
    assert_eq!(section.room.as_deref(), Some("301"));
    assert_eq!(section.archived, Some(false));
    assert_eq!(section.course.unwrap().resource_id, "101");
}

#[test]
fn empty_titles_are_invalid() {
    let course = Course {
        id: "101".into(),
        name: " ".into(),
        ..Default::default()
    };
    let mut untitled = work();
    untitled.title.clear();
    let topic_row = Topic {
        course_id: "101".into(),
        topic_id: "10".into(),
        ..Default::default()
    };
    let errors = [
        academic::course(&identity(), &course).err(),
        academic::section(&identity(), &course).err(),
        assignment(&identity(), &untitled).err(),
        topic(&identity(), &topic_row).err(),
    ];
    for error in errors {
        assert!(matches!(error, Some(Error::InvalidResponse(_))));
    }
}

#[test]
fn assignment_kind_keeps_what_google_said() {
    let mut row = work();
    let item = assignment(&identity(), &row).unwrap();
    assert_eq!(item.kind(), AssignmentKind::Unspecified);
    assert_eq!(item.provider_kind, None);
    row.work_type = Some("SHORT_ANSWER_QUESTION".into());
    let item = assignment(&identity(), &row).unwrap();
    assert_eq!(item.kind(), AssignmentKind::Other);
    assert_eq!(item.provider_kind.as_deref(), Some("SHORT_ANSWER_QUESTION"));
    assert_eq!(item.grading_policy.unwrap().maximum_points, Some(10.0));
}

fn link(url: &str) -> Attachment {
    Attachment {
        link: Some(Link {
            url: Some(url.into()),
            title: Some("Sample link".into()),
        }),
        ..Default::default()
    }
}

#[test]
fn only_https_attachments_become_links() {
    let mut row = work();
    row.materials = vec![
        link("http://example.invalid/a"),
        link("javascript:alert(1)"),
        link("https://user:pass@example.invalid/b"),
    ];
    assert!(
        assignment(&identity(), &row)
            .unwrap()
            .instructions
            .is_none()
    );

    row.description = Some("Read this.".into());
    row.materials.push(link("https://example.invalid/c"));
    let blocks = assignment(&identity(), &row)
        .unwrap()
        .instructions
        .unwrap()
        .blocks;
    assert_eq!(blocks.len(), 2);
    let Some(Block::Link(link)) = &blocks[1].block else {
        panic!("expected a link");
    };
    assert_eq!(link.url, "https://example.invalid/c");
}

#[test]
fn material_kind_comes_from_a_single_attachment() {
    let video = Attachment {
        youtube_video: Some(YouTubeVideo {
            alternate_link: Some("https://example.invalid/video".into()),
            title: None,
        }),
        ..Default::default()
    };
    let web = link("https://example.invalid/page");
    for (materials, expected) in [
        (vec![web.clone()], MaterialKind::Link),
        (vec![video.clone()], MaterialKind::Video),
        (vec![web, video], MaterialKind::Unspecified),
        (vec![], MaterialKind::Unspecified),
    ] {
        let row = CourseWorkMaterial {
            course_id: "101".into(),
            id: "20".into(),
            materials,
            ..Default::default()
        };
        assert_eq!(material(&identity(), &row).kind(), expected);
    }
}

#[test]
fn gems_and_notebooks_become_links() {
    let mut row = work();
    row.materials = serde_json::from_value(serde_json::json!([
        {"gem": {"id": "g", "title": "Tutor", "url": "https://example.invalid/gem"}},
        {"notebook": {"id": "n", "title": "Notes", "url": "https://example.invalid/notebook"}}
    ]))
    .unwrap();
    let assignment = assignment(&identity(), &row).unwrap();
    let links: Vec<_> = assignment
        .instructions
        .unwrap()
        .blocks
        .into_iter()
        .filter_map(|block| match block.block {
            Some(Block::Link(link)) => Some((link.title.unwrap(), link.url)),
            _ => None,
        })
        .collect();
    assert_eq!(
        links,
        [
            ("Tutor".into(), "https://example.invalid/gem".into()),
            ("Notes".into(), "https://example.invalid/notebook".into()),
        ]
    );
}
