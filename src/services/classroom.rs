use super::{
    class_of, list_page, matches_enum, matches_ref, reference, required, unsupported, validate,
    validate_enums,
};
use crate::{adapter::Adapter, mapping::classroom};
use lmspec::{
    classroom::v1::{classroom_service_server::ClassroomService, *},
    common::v1::ResourceKind as Kind,
};
use tonic::{Request, Response, Status};

#[derive(Clone)]
pub struct ClassroomRpc {
    adapter: Adapter,
}

impl ClassroomRpc {
    pub fn new(adapter: Adapter) -> Self {
        Self { adapter }
    }

    async fn assignments(&self, class: Option<&str>) -> Result<Vec<Assignment>, Status> {
        let rows = self
            .adapter
            .each_course(class, |source, course| async move {
                source.course_work(&course).await
            })
            .await?;
        rows.iter()
            .map(|row| Ok(classroom::assignment(&self.adapter.identity, row)?))
            .collect()
    }

    async fn student_assignments(
        &self,
        class: Option<&str>,
    ) -> Result<Vec<StudentAssignment>, Status> {
        Ok(self
            .adapter
            .submissions(class)
            .await?
            .iter()
            .map(|(work, row)| classroom::student_assignment(&self.adapter.identity, work, row))
            .collect())
    }

    async fn submissions(&self, class: Option<&str>) -> Result<Vec<Submission>, Status> {
        Ok(self
            .adapter
            .submissions(class)
            .await?
            .iter()
            .filter_map(|(_, row)| classroom::submission(&self.adapter.identity, row))
            .collect())
    }
}

#[tonic::async_trait]
impl ClassroomService for ClassroomRpc {
    async fn get_assignment(
        &self,
        request: Request<GetAssignmentRequest>,
    ) -> Result<Response<GetAssignmentResponse>, Status> {
        let request = request.into_inner();
        required(&self.adapter, request.r#ref.as_ref(), Kind::Assignment)?;
        let assignment = self
            .assignments(class_of(request.r#ref.as_ref()))
            .await?
            .into_iter()
            .find(|item| reference(&item.metadata) == request.r#ref.as_ref())
            .ok_or_else(|| Status::not_found("Resource not found"))?;
        Ok(Response::new(GetAssignmentResponse {
            assignment: Some(assignment),
        }))
    }

    async fn list_assignments(
        &self,
        request: Request<ListAssignmentsRequest>,
    ) -> Result<Response<ListAssignmentsResponse>, Status> {
        let mut query = request.into_inner();
        if !query.publication_statuses.is_empty() {
            return Err(Status::invalid_argument(
                "publication_statuses filter unsupported",
            ));
        }
        validate(&self.adapter, query.section.as_ref(), Kind::Section)?;
        validate(&self.adapter, query.topic.as_ref(), Kind::Topic)?;
        validate_enums::<AssignmentKind>(&query.kinds)?;
        let class = class_of(query.section.as_ref().or(query.topic.as_ref()));
        let mut items = self.assignments(class).await?;
        items.retain(|item| {
            matches_ref(query.section.as_ref(), item.section.as_ref())
                && matches_ref(query.topic.as_ref(), item.topic.as_ref())
                && matches_enum(&query.kinds, item.kind)
        });
        let (assignments, page) = list_page!(&self.adapter, "ListAssignments", query, items);
        Ok(Response::new(ListAssignmentsResponse {
            assignments,
            page: Some(page),
        }))
    }

    async fn get_student_assignment(
        &self,
        request: Request<GetStudentAssignmentRequest>,
    ) -> Result<Response<GetStudentAssignmentResponse>, Status> {
        let request = request.into_inner();
        required(&self.adapter, request.assignment.as_ref(), Kind::Assignment)?;
        validate(&self.adapter, request.student.as_ref(), Kind::User)?;
        // Google only returns the signed-in student's records.
        let item = self
            .student_assignments(class_of(request.assignment.as_ref()))
            .await?
            .into_iter()
            .find(|item| {
                item.assignment == request.assignment
                    && matches_ref(request.student.as_ref(), item.student.as_ref())
            })
            .ok_or_else(|| Status::not_found("Resource not found"))?;
        Ok(Response::new(GetStudentAssignmentResponse {
            student_assignment: Some(item),
        }))
    }

    async fn list_student_assignments(
        &self,
        request: Request<ListStudentAssignmentsRequest>,
    ) -> Result<Response<ListStudentAssignmentsResponse>, Status> {
        let mut query = request.into_inner();
        if query.missing.is_some() || query.exempt.is_some() {
            return Err(Status::invalid_argument(
                "missing and exempt filters unsupported",
            ));
        }
        validate(&self.adapter, query.student.as_ref(), Kind::User)?;
        validate(&self.adapter, query.section.as_ref(), Kind::Section)?;
        validate(&self.adapter, query.assignment.as_ref(), Kind::Assignment)?;
        validate_enums::<ProgressStatus>(&query.progress_statuses)?;
        let class = class_of(query.section.as_ref().or(query.assignment.as_ref()));
        let mut items = self.student_assignments(class).await?;
        items.retain(|item| {
            matches_ref(query.student.as_ref(), item.student.as_ref())
                && matches_ref(query.assignment.as_ref(), item.assignment.as_ref())
                && matches_enum(&query.progress_statuses, item.progress)
        });
        let (student_assignments, page) =
            list_page!(&self.adapter, "ListStudentAssignments", query, items);
        Ok(Response::new(ListStudentAssignmentsResponse {
            student_assignments,
            page: Some(page),
        }))
    }

    async fn get_submission(
        &self,
        request: Request<GetSubmissionRequest>,
    ) -> Result<Response<GetSubmissionResponse>, Status> {
        let request = request.into_inner();
        required(&self.adapter, request.r#ref.as_ref(), Kind::Submission)?;
        let submission = self
            .submissions(class_of(request.r#ref.as_ref()))
            .await?
            .into_iter()
            .find(|item| reference(&item.metadata) == request.r#ref.as_ref())
            .ok_or_else(|| Status::not_found("Resource not found"))?;
        Ok(Response::new(GetSubmissionResponse {
            submission: Some(submission),
        }))
    }

    async fn list_submissions(
        &self,
        request: Request<ListSubmissionsRequest>,
    ) -> Result<Response<ListSubmissionsResponse>, Status> {
        let mut query = request.into_inner();
        validate(&self.adapter, query.assignment.as_ref(), Kind::Assignment)?;
        validate(&self.adapter, query.author.as_ref(), Kind::User)?;
        validate_enums::<SubmissionStatus>(&query.statuses)?;
        let mut items = self
            .submissions(class_of(query.assignment.as_ref()))
            .await?;
        items.retain(|item| {
            matches_ref(query.assignment.as_ref(), item.assignment.as_ref())
                && matches_ref(query.author.as_ref(), item.author.as_ref())
                && matches_enum(&query.statuses, item.status)
        });
        let (submissions, page) = list_page!(&self.adapter, "ListSubmissions", query, items);
        Ok(Response::new(ListSubmissionsResponse {
            submissions,
            page: Some(page),
        }))
    }

    async fn list_topics(
        &self,
        request: Request<ListTopicsRequest>,
    ) -> Result<Response<ListTopicsResponse>, Status> {
        let mut query = request.into_inner();
        if query.parent.is_some() {
            return Err(Status::invalid_argument("parent filter unsupported"));
        }
        validate(&self.adapter, query.section.as_ref(), Kind::Section)?;
        let rows = self
            .adapter
            .each_course(
                class_of(query.section.as_ref()),
                |source, course| async move { source.topics(&course).await },
            )
            .await?;
        let items = rows
            .iter()
            .map(|row| classroom::topic(&self.adapter.identity, row))
            .collect::<crate::error::Result<Vec<_>>>()?;
        let (topics, page) = list_page!(&self.adapter, "ListTopics", query, items);
        Ok(Response::new(ListTopicsResponse {
            topics,
            page: Some(page),
        }))
    }

    async fn list_materials(
        &self,
        request: Request<ListMaterialsRequest>,
    ) -> Result<Response<ListMaterialsResponse>, Status> {
        let mut query = request.into_inner();
        validate(&self.adapter, query.section.as_ref(), Kind::Section)?;
        validate(&self.adapter, query.topic.as_ref(), Kind::Topic)?;
        validate_enums::<MaterialKind>(&query.kinds)?;
        let class = class_of(query.section.as_ref().or(query.topic.as_ref()));
        let rows = self
            .adapter
            .each_course(class, |source, course| async move {
                source.materials(&course).await
            })
            .await?;
        let mut items: Vec<_> = rows
            .iter()
            .map(|row| classroom::material(&self.adapter.identity, row))
            .collect();
        items.retain(|item| {
            matches_ref(query.topic.as_ref(), item.topic.as_ref())
                && matches_enum(&query.kinds, item.kind)
        });
        let (materials, page) = list_page!(&self.adapter, "ListMaterials", query, items);
        Ok(Response::new(ListMaterialsResponse {
            materials,
            page: Some(page),
        }))
    }

    async fn list_announcements(
        &self,
        request: Request<ListAnnouncementsRequest>,
    ) -> Result<Response<ListAnnouncementsResponse>, Status> {
        let mut query = request.into_inner();
        if query.organization.is_some() {
            return Err(Status::invalid_argument("organization filter unsupported"));
        }
        validate(&self.adapter, query.section.as_ref(), Kind::Section)?;
        let rows = self
            .adapter
            .each_course(
                class_of(query.section.as_ref()),
                |source, course| async move { source.announcements(&course).await },
            )
            .await?;
        let items: Vec<_> = rows
            .iter()
            .map(|row| classroom::announcement(&self.adapter.identity, row))
            .collect();
        let (announcements, page) = list_page!(&self.adapter, "ListAnnouncements", query, items);
        Ok(Response::new(ListAnnouncementsResponse {
            announcements,
            page: Some(page),
        }))
    }

    async fn create_assignment(
        &self,
        _: Request<CreateAssignmentRequest>,
    ) -> Result<Response<CreateAssignmentResponse>, Status> {
        unsupported!("CreateAssignment")
    }

    async fn update_assignment(
        &self,
        _: Request<UpdateAssignmentRequest>,
    ) -> Result<Response<UpdateAssignmentResponse>, Status> {
        unsupported!("UpdateAssignment")
    }

    async fn delete_assignment(
        &self,
        _: Request<DeleteAssignmentRequest>,
    ) -> Result<Response<DeleteAssignmentResponse>, Status> {
        unsupported!("DeleteAssignment")
    }

    async fn publish_assignment(
        &self,
        _: Request<PublishAssignmentRequest>,
    ) -> Result<Response<PublishAssignmentResponse>, Status> {
        unsupported!("PublishAssignment")
    }

    async fn update_student_progress(
        &self,
        _: Request<UpdateStudentProgressRequest>,
    ) -> Result<Response<UpdateStudentProgressResponse>, Status> {
        unsupported!("UpdateStudentProgress")
    }

    async fn create_submission(
        &self,
        _: Request<CreateSubmissionRequest>,
    ) -> Result<Response<CreateSubmissionResponse>, Status> {
        unsupported!("CreateSubmission")
    }

    async fn update_submission(
        &self,
        _: Request<UpdateSubmissionRequest>,
    ) -> Result<Response<UpdateSubmissionResponse>, Status> {
        unsupported!("UpdateSubmission")
    }

    async fn submit_submission(
        &self,
        _: Request<SubmitSubmissionRequest>,
    ) -> Result<Response<SubmitSubmissionResponse>, Status> {
        unsupported!("SubmitSubmission")
    }

    async fn withdraw_submission(
        &self,
        _: Request<WithdrawSubmissionRequest>,
    ) -> Result<Response<WithdrawSubmissionResponse>, Status> {
        unsupported!("WithdrawSubmission")
    }

    async fn list_discussions(
        &self,
        _: Request<ListDiscussionsRequest>,
    ) -> Result<Response<ListDiscussionsResponse>, Status> {
        unsupported!("ListDiscussions")
    }

    async fn list_discussion_posts(
        &self,
        _: Request<ListDiscussionPostsRequest>,
    ) -> Result<Response<ListDiscussionPostsResponse>, Status> {
        unsupported!("ListDiscussionPosts")
    }

    async fn create_discussion_post(
        &self,
        _: Request<CreateDiscussionPostRequest>,
    ) -> Result<Response<CreateDiscussionPostResponse>, Status> {
        unsupported!("CreateDiscussionPost")
    }
}
