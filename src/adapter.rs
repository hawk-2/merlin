use std::{collections::HashMap, future::Future, sync::Arc};

use chrono::Utc;
use futures::{StreamExt, stream};
use prost_types::Timestamp;

use crate::{
    config::{Config, Profile},
    error::{Error, Result},
    google::{
        models::{CourseWork, StudentSubmission},
        source::Source,
    },
    identity::Identity,
};

/// How many classes are read at the same time.
const CONCURRENT_CLASSES: usize = 8;

#[derive(Clone)]
pub struct Adapter {
    pub config: Arc<Config>,
    pub identity: Identity,
    pub connection_id: String,
    pub established_at: Timestamp,

    pub(crate) source: Arc<dyn Source>,
    pub(crate) page_key: uuid::Uuid,
}

impl Adapter {
    pub fn new(config: Config, source: Arc<dyn Source>) -> Result<Self> {
        if source.fixture() != (config.profile == Profile::Fixture) {
            return Err(Error::Configuration(
                "The data source doesn't match the configured profile".into(),
            ));
        }
        let identity = Identity::new(config.instance_id.clone())?;
        let now = Utc::now();

        Ok(Self {
            config: Arc::new(config),
            identity,
            connection_id: uuid::Uuid::new_v4().to_string(),
            established_at: Timestamp {
                seconds: now.timestamp(),
                nanos: now.timestamp_subsec_nanos() as i32,
            },
            source,
            page_key: uuid::Uuid::new_v4(),
        })
    }

    /// Reads every class, or only the one named. Any failure fails the whole read, because
    /// LMSpec can't mark a list as incomplete.
    pub async fn each_course<T, F, Fut>(&self, only: Option<&str>, fetch: F) -> Result<Vec<T>>
    where
        F: Fn(Arc<dyn Source>, String) -> Fut,
        Fut: Future<Output = Result<Vec<T>>>,
    {
        let courses = self.source.courses().await?;
        let reads: Vec<_> = courses
            .into_iter()
            .filter(|course| only.is_none_or(|id| id == course.id))
            .map(|course| {
                let rows = fetch(self.source.clone(), course.id.clone());
                async move { (course.id, rows.await) }
            })
            .collect();
        let mut classes: Vec<(String, Result<Vec<T>>)> = stream::iter(reads)
            .buffer_unordered(CONCURRENT_CLASSES)
            .collect()
            .await;
        // Sorting makes the reported error the same whichever class answers first.
        classes.sort_by(|a, b| a.0.cmp(&b.0));
        for (course, rows) in &classes {
            if let Err(error) = rows {
                tracing::warn!(%course, %error, "Could not read a class");
            }
        }
        let mut items = Vec::new();
        for (_, rows) in classes {
            items.extend(rows?);
        }
        Ok(items)
    }

    /// The student's submissions, each with the assignment it belongs to.
    pub(crate) async fn submissions(
        &self,
        only: Option<&str>,
    ) -> Result<Vec<(CourseWork, StudentSubmission)>> {
        self.each_course(only, |source, course| async move {
            // Submissions come first so that work posted in between still has its assignment.
            let rows = source.submissions(&course).await?;
            let work: HashMap<_, _> = source
                .course_work(&course)
                .await?
                .into_iter()
                .map(|work| (work.id.clone(), work))
                .collect();
            Ok(rows
                .into_iter()
                .filter_map(|row| match work.get(&row.course_work_id) {
                    Some(work) => Some((work.clone(), row)),
                    None => {
                        tracing::warn!(
                            course = %row.course_id,
                            assignment = %row.course_work_id,
                            "Skipping a submission for an assignment Google doesn't list"
                        );
                        None
                    }
                })
                .collect())
        })
        .await
    }
}
