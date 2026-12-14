use lmspec::{
    assessment::v1::{Grade, GradeStatus, GradeValue, PointsGrade, grade_value::Value},
    common::v1::ResourceKind as Kind,
};

use super::classroom::submission;
use crate::{
    google::models::{CourseWork, StudentSubmission},
    identity::{Identity, scoped},
};

/// Only `assignedGrade` counts. Classroom sets it when work is returned, so the student can
/// already see it.
pub fn grade(identity: &Identity, work: &CourseWork, row: &StudentSubmission) -> Option<Grade> {
    let earned = row.assigned_grade?;
    let assignment = scoped(&row.course_id, &row.course_work_id);
    Some(Grade {
        metadata: Some(identity.metadata(Kind::Grade, scoped(&assignment, &row.user_id))),
        student: Some(identity.reference(Kind::User, &row.user_id)),
        assignment: Some(identity.reference(Kind::Assignment, assignment)),
        submission: submission(identity, row).and_then(|submission| submission.metadata?.r#ref),
        section: Some(identity.reference(Kind::Section, &row.course_id)),
        status: GradeStatus::Published as i32,
        value: Some(GradeValue {
            value: Some(Value::Points(PointsGrade {
                earned,
                maximum: work.max_points.filter(|points| *points >= 0.0),
            })),
        }),
        ..Default::default()
    })
}
