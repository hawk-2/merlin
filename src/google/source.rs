use serde::Deserialize;

use super::models::{
    Announcement, Course, CourseWork, CourseWorkMaterial, StudentSubmission, Topic, UserProfile,
};
use crate::error::Result;

/// Where Google Classroom records come from. Every method covers one signed-in student.
#[tonic::async_trait]
pub trait Source: Send + Sync {
    async fn current_user(&self) -> Result<UserProfile>;
    async fn courses(&self) -> Result<Vec<Course>>;
    async fn course_work(&self, course_id: &str) -> Result<Vec<CourseWork>>;
    async fn submissions(&self, course_id: &str) -> Result<Vec<StudentSubmission>>;
    async fn topics(&self, course_id: &str) -> Result<Vec<Topic>>;
    async fn materials(&self, course_id: &str) -> Result<Vec<CourseWorkMaterial>>;
    async fn announcements(&self, course_id: &str) -> Result<Vec<Announcement>>;

    /// True only for synthetic data.
    fn fixture(&self) -> bool {
        false
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixtureSource {
    user: UserProfile,
    courses: Vec<Course>,
    course_work: Vec<CourseWork>,
    submissions: Vec<StudentSubmission>,
    topics: Vec<Topic>,
    materials: Vec<CourseWorkMaterial>,
    announcements: Vec<Announcement>,
}

impl FixtureSource {
    pub fn from_json(json: &str) -> Result<Self> {
        Ok(serde_json::from_str(json)?)
    }
}

fn in_course<T: Clone>(rows: &[T], course_id: &str, of: impl Fn(&T) -> &str) -> Vec<T> {
    rows.iter()
        .filter(|row| of(row) == course_id)
        .cloned()
        .collect()
}

#[tonic::async_trait]
impl Source for FixtureSource {
    async fn current_user(&self) -> Result<UserProfile> {
        Ok(self.user.clone())
    }

    async fn courses(&self) -> Result<Vec<Course>> {
        Ok(self.courses.clone())
    }

    async fn course_work(&self, course_id: &str) -> Result<Vec<CourseWork>> {
        Ok(in_course(&self.course_work, course_id, |row| {
            &row.course_id
        }))
    }

    async fn submissions(&self, course_id: &str) -> Result<Vec<StudentSubmission>> {
        Ok(in_course(&self.submissions, course_id, |row| {
            &row.course_id
        }))
    }

    async fn topics(&self, course_id: &str) -> Result<Vec<Topic>> {
        Ok(in_course(&self.topics, course_id, |row| &row.course_id))
    }

    async fn materials(&self, course_id: &str) -> Result<Vec<CourseWorkMaterial>> {
        Ok(in_course(&self.materials, course_id, |row| &row.course_id))
    }

    async fn announcements(&self, course_id: &str) -> Result<Vec<Announcement>> {
        Ok(in_course(&self.announcements, course_id, |row| {
            &row.course_id
        }))
    }

    fn fixture(&self) -> bool {
        true
    }
}
