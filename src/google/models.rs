//! The parts of Google Classroom's JSON that the adapter reads.
//!
//! States and types stay as strings so a value Google adds later can't break parsing.

use serde::{Deserialize, Deserializer, de::Error as _};

/// IDs are joined with `:` to build LMSpec resource IDs, so they can't contain one.
fn id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let id = String::deserialize(deserializer)?;
    if id.trim().is_empty() || id.contains(':') {
        return Err(D::Error::custom("malformed Google ID"));
    }
    Ok(id)
}

fn optional_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    id(deserializer).map(Some)
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfile {
    #[serde(deserialize_with = "id")]
    pub id: String,
    pub name: Option<Name>,
    pub email_address: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Name {
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub full_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    #[serde(deserialize_with = "id")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub section: Option<String>,
    pub room: Option<String>,
    pub description: Option<String>,
    pub course_state: Option<String>,
    pub alternate_link: Option<String>,
    pub creation_time: Option<String>,
    pub update_time: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseWork {
    #[serde(deserialize_with = "id")]
    pub course_id: String,
    #[serde(deserialize_with = "id")]
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub description: Option<String>,
    #[serde(default)]
    pub materials: Vec<Attachment>,
    pub state: Option<String>,
    pub work_type: Option<String>,
    pub due_date: Option<Date>,
    pub due_time: Option<TimeOfDay>,
    pub max_points: Option<f64>,
    #[serde(default, deserialize_with = "optional_id")]
    pub topic_id: Option<String>,
    pub alternate_link: Option<String>,
    pub creation_time: Option<String>,
    pub update_time: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// Google leaves out zero fields, so `{}` is midnight.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TimeOfDay {
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub nanos: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub drive_file: Option<SharedDriveFile>,
    pub youtube_video: Option<YouTubeVideo>,
    pub link: Option<Link>,
    pub form: Option<Form>,
    /// A Gemini Gem.
    pub gem: Option<Link>,
    /// A NotebookLM notebook.
    pub notebook: Option<Link>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedDriveFile {
    pub drive_file: Option<DriveFile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveFile {
    pub title: Option<String>,
    pub alternate_link: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeVideo {
    pub title: Option<String>,
    pub alternate_link: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Link {
    pub url: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    pub form_url: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudentSubmission {
    #[serde(deserialize_with = "id")]
    pub course_id: String,
    #[serde(deserialize_with = "id")]
    pub course_work_id: String,
    #[serde(deserialize_with = "id")]
    pub id: String,
    #[serde(deserialize_with = "id")]
    pub user_id: String,
    pub state: Option<String>,
    pub late: Option<bool>,
    pub assigned_grade: Option<f64>,
    #[serde(default)]
    pub submission_history: Vec<HistoryEntry>,
    pub alternate_link: Option<String>,
    pub creation_time: Option<String>,
    pub update_time: Option<String>,
}

/// Grade changes are also listed here, without a `stateHistory`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub state_history: Option<StateHistory>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateHistory {
    pub state: Option<String>,
    pub state_timestamp: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Topic {
    #[serde(deserialize_with = "id")]
    pub course_id: String,
    #[serde(deserialize_with = "id")]
    pub topic_id: String,
    #[serde(default)]
    pub name: String,
    pub update_time: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseWorkMaterial {
    #[serde(deserialize_with = "id")]
    pub course_id: String,
    #[serde(deserialize_with = "id")]
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub description: Option<String>,
    #[serde(default)]
    pub materials: Vec<Attachment>,
    pub state: Option<String>,
    #[serde(default, deserialize_with = "optional_id")]
    pub topic_id: Option<String>,
    pub alternate_link: Option<String>,
    pub creation_time: Option<String>,
    pub update_time: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    #[serde(deserialize_with = "id")]
    pub course_id: String,
    #[serde(deserialize_with = "id")]
    pub id: String,
    pub text: Option<String>,
    #[serde(default)]
    pub materials: Vec<Attachment>,
    pub state: Option<String>,
    pub alternate_link: Option<String>,
    pub creation_time: Option<String>,
    pub update_time: Option<String>,
}
