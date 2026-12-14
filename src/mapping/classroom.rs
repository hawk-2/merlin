use lmspec::{classroom::v1::*, common::v1::ResourceKind as Kind};
use prost_types::Timestamp;

use super::{
    assessment, content, metadata,
    time::{due, timestamp},
};
use crate::{
    error::{Error, Result},
    google::models::{self as google, CourseWork, CourseWorkMaterial, StudentSubmission},
    identity::{Identity, scoped},
};

fn published(state: Option<&str>) -> Option<bool> {
    state.map(|state| state == "PUBLISHED")
}

pub fn assignment(identity: &Identity, row: &CourseWork) -> Result<Assignment> {
    if row.title.trim().is_empty() {
        return Err(Error::InvalidResponse("Empty assignment title".into()));
    }
    let id = scoped(&row.course_id, &row.id);
    let due_at = due(row.due_date.as_ref(), row.due_time.as_ref());
    if row.due_date.is_some() && due_at.is_none() {
        tracing::warn!(assignment = %id, "Ignoring an impossible due date");
    }
    let maximum_points = row.max_points.filter(|points| *points >= 0.0);
    Ok(Assignment {
        metadata: Some(metadata(
            identity,
            Kind::Assignment,
            id,
            row.alternate_link.as_deref(),
            row.creation_time.as_deref(),
            row.update_time.as_deref(),
        )),
        section: Some(identity.reference(Kind::Section, &row.course_id)),
        title: row.title.clone(),
        instructions: content(row.description.as_deref(), &row.materials),
        // Google says how work is answered, not whether it's homework or an exam.
        kind: match row.work_type {
            Some(_) => AssignmentKind::Other,
            None => AssignmentKind::Unspecified,
        } as i32,
        provider_kind: row.work_type.clone(),
        publication: match published(row.state.as_deref()) {
            Some(true) => PublicationStatus::Published,
            _ => PublicationStatus::Unspecified,
        } as i32,
        due_at,
        grading_policy: maximum_points.map(|points| GradingPolicy {
            maximum_points: Some(points),
            ..Default::default()
        }),
        topic: topic_reference(identity, &row.course_id, row.topic_id.as_deref()),
        ..Default::default()
    })
}

fn topic_reference(
    identity: &Identity,
    course_id: &str,
    topic_id: Option<&str>,
) -> Option<lmspec::common::v1::ResourceRef> {
    topic_id.map(|id| identity.reference(Kind::Topic, scoped(course_id, id)))
}

/// State changes in the order Google recorded them. `None` if any has no timestamp.
fn history(row: &StudentSubmission) -> Option<Vec<(Timestamp, &str)>> {
    let mut entries = row
        .submission_history
        .iter()
        .filter_map(|entry| entry.state_history.as_ref())
        .map(|entry| {
            let at = timestamp(entry.state_timestamp.as_deref())?;
            Some((at, entry.state.as_deref().unwrap_or_default()))
        })
        .collect::<Option<Vec<_>>>()?;
    entries.sort_by_key(|(at, _)| (at.seconds, at.nanos));
    Some(entries)
}

/// When the student last turned the work in, unless they took it back afterward.
fn effective_turn_in(row: &StudentSubmission) -> Option<Timestamp> {
    history(row)?
        .into_iter()
        .fold(None, |turned_in, (at, state)| match state {
            "TURNED_IN" => Some(at),
            "RECLAIMED_BY_STUDENT" => None,
            _ => turned_in,
        })
}

fn latest(row: &StudentSubmission, state: &str) -> Option<Timestamp> {
    history(row)?
        .into_iter()
        .rfind(|(_, entry)| *entry == state)
        .map(|(at, _)| at)
}

pub fn student_assignment(
    identity: &Identity,
    work: &CourseWork,
    row: &StudentSubmission,
) -> StudentAssignment {
    let turn_in = effective_turn_in(row);
    let progress = match row.state.as_deref() {
        Some("NEW") => ProgressStatus::NotStarted,
        Some("TURNED_IN") => ProgressStatus::Completed,
        Some("RETURNED") if turn_in.is_some() => ProgressStatus::Completed,
        Some("RECLAIMED_BY_STUDENT") => ProgressStatus::InProgress,
        _ => ProgressStatus::Unspecified,
    };
    let assignment = scoped(&row.course_id, &row.course_work_id);
    StudentAssignment {
        metadata: Some(
            identity.metadata(Kind::StudentAssignment, scoped(&assignment, &row.user_id)),
        ),
        assignment: Some(identity.reference(Kind::Assignment, &assignment)),
        student: Some(identity.reference(Kind::User, &row.user_id)),
        progress: progress as i32,
        effective_due_at: due(work.due_date.as_ref(), work.due_time.as_ref()),
        late: row.late,
        latest_submission: submission(identity, row)
            .and_then(|submission| submission.metadata?.r#ref),
        grade: assessment::grade(identity, work, row).and_then(|grade| grade.metadata?.r#ref),
        completed_at: turn_in.filter(|_| progress == ProgressStatus::Completed),
        ..Default::default()
    }
}

/// `None` until the student has opened the work, because Google creates a record for everyone.
pub fn submission(identity: &Identity, row: &StudentSubmission) -> Option<Submission> {
    let status = match row.state.as_deref() {
        Some("NEW") => return None,
        Some("CREATED") => SubmissionStatus::Draft,
        Some("TURNED_IN") => SubmissionStatus::Submitted,
        Some("RETURNED") => SubmissionStatus::Returned,
        Some("RECLAIMED_BY_STUDENT") => SubmissionStatus::Withdrawn,
        _ => SubmissionStatus::Unspecified,
    };
    let assignment = scoped(&row.course_id, &row.course_work_id);
    Some(Submission {
        metadata: Some(metadata(
            identity,
            Kind::Submission,
            scoped(&assignment, &row.id),
            row.alternate_link.as_deref(),
            row.creation_time.as_deref(),
            row.update_time.as_deref(),
        )),
        assignment: Some(identity.reference(Kind::Assignment, assignment)),
        author: Some(identity.reference(Kind::User, &row.user_id)),
        status: status as i32,
        submitted_at: latest(row, "TURNED_IN"),
        returned_at: latest(row, "RETURNED"),
        late: row.late,
        ..Default::default()
    })
}

pub fn topic(identity: &Identity, row: &google::Topic) -> Result<Topic> {
    if row.name.trim().is_empty() {
        return Err(Error::InvalidResponse("Empty topic name".into()));
    }
    Ok(Topic {
        metadata: Some(metadata(
            identity,
            Kind::Topic,
            scoped(&row.course_id, &row.topic_id),
            None,
            None,
            row.update_time.as_deref(),
        )),
        section: Some(identity.reference(Kind::Section, &row.course_id)),
        title: row.name.clone(),
        ..Default::default()
    })
}

pub fn material(identity: &Identity, row: &CourseWorkMaterial) -> Material {
    let kind = match row.materials.as_slice() {
        [only] if only.link.is_some() => MaterialKind::Link,
        [only] if only.youtube_video.is_some() => MaterialKind::Video,
        _ => MaterialKind::Unspecified,
    };
    Material {
        metadata: Some(metadata(
            identity,
            Kind::Material,
            scoped(&row.course_id, &row.id),
            row.alternate_link.as_deref(),
            row.creation_time.as_deref(),
            row.update_time.as_deref(),
        )),
        section: Some(identity.reference(Kind::Section, &row.course_id)),
        title: row.title.clone(),
        content: content(row.description.as_deref(), &row.materials),
        kind: kind as i32,
        topic: topic_reference(identity, &row.course_id, row.topic_id.as_deref()),
        published: published(row.state.as_deref()),
        ..Default::default()
    }
}

pub fn announcement(identity: &Identity, row: &google::Announcement) -> Announcement {
    Announcement {
        metadata: Some(metadata(
            identity,
            Kind::Announcement,
            scoped(&row.course_id, &row.id),
            row.alternate_link.as_deref(),
            row.creation_time.as_deref(),
            row.update_time.as_deref(),
        )),
        section: Some(identity.reference(Kind::Section, &row.course_id)),
        content: content(row.text.as_deref(), &row.materials),
        published: published(row.state.as_deref()),
        ..Default::default()
    }
}
