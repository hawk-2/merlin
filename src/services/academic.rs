use super::{list_page, matches_ref, reference, required, unsupported, validate};
use crate::{adapter::Adapter, mapping::academic};
use lmspec::{
    academic::v1::{academic_service_server::AcademicService, *},
    common::v1::ResourceKind as Kind,
};
use tonic::{Request, Response, Status};

#[derive(Clone)]
pub struct AcademicRpc {
    adapter: Adapter,
}

impl AcademicRpc {
    pub fn new(adapter: Adapter) -> Self {
        Self { adapter }
    }

    async fn courses(&self) -> Result<Vec<Course>, Status> {
        let rows = self.adapter.source.courses().await?;
        rows.iter()
            .map(|row| Ok(academic::course(&self.adapter.identity, row)?))
            .collect()
    }

    async fn sections(&self) -> Result<Vec<Section>, Status> {
        let rows = self.adapter.source.courses().await?;
        rows.iter()
            .map(|row| Ok(academic::section(&self.adapter.identity, row)?))
            .collect()
    }
}

#[tonic::async_trait]
impl AcademicService for AcademicRpc {
    async fn get_current_user(
        &self,
        _: Request<GetCurrentUserRequest>,
    ) -> Result<Response<GetCurrentUserResponse>, Status> {
        let row = self.adapter.source.current_user().await?;
        Ok(Response::new(GetCurrentUserResponse {
            user: Some(academic::user(&self.adapter.identity, &row)),
        }))
    }

    async fn get_course(
        &self,
        request: Request<GetCourseRequest>,
    ) -> Result<Response<GetCourseResponse>, Status> {
        let request = request.into_inner();
        required(&self.adapter, request.r#ref.as_ref(), Kind::Course)?;
        let course = self
            .courses()
            .await?
            .into_iter()
            .find(|item| reference(&item.metadata) == request.r#ref.as_ref())
            .ok_or_else(|| Status::not_found("Resource not found"))?;
        Ok(Response::new(GetCourseResponse {
            course: Some(course),
        }))
    }

    async fn list_courses(
        &self,
        request: Request<ListCoursesRequest>,
    ) -> Result<Response<ListCoursesResponse>, Status> {
        let mut query = request.into_inner();
        if query.organization.is_some() {
            return Err(Status::invalid_argument("organization filter unsupported"));
        }
        let items = self.courses().await?;
        let (courses, page) = list_page!(&self.adapter, "ListCourses", query, items);
        Ok(Response::new(ListCoursesResponse {
            courses,
            page: Some(page),
        }))
    }

    async fn get_section(
        &self,
        request: Request<GetSectionRequest>,
    ) -> Result<Response<GetSectionResponse>, Status> {
        let request = request.into_inner();
        required(&self.adapter, request.r#ref.as_ref(), Kind::Section)?;
        let section = self
            .sections()
            .await?
            .into_iter()
            .find(|item| reference(&item.metadata) == request.r#ref.as_ref())
            .ok_or_else(|| Status::not_found("Resource not found"))?;
        Ok(Response::new(GetSectionResponse {
            section: Some(section),
        }))
    }

    async fn list_sections(
        &self,
        request: Request<ListSectionsRequest>,
    ) -> Result<Response<ListSectionsResponse>, Status> {
        let mut query = request.into_inner();
        if query.term.is_some() || query.organization.is_some() || query.archived.is_some() {
            return Err(Status::invalid_argument(
                "term, organization and archived filters unsupported",
            ));
        }
        validate(&self.adapter, query.course.as_ref(), Kind::Course)?;
        let mut items = self.sections().await?;
        items.retain(|item| matches_ref(query.course.as_ref(), item.course.as_ref()));
        let (sections, page) = list_page!(&self.adapter, "ListSections", query, items);
        Ok(Response::new(ListSectionsResponse {
            sections,
            page: Some(page),
        }))
    }

    async fn get_organization(
        &self,
        _: Request<GetOrganizationRequest>,
    ) -> Result<Response<GetOrganizationResponse>, Status> {
        unsupported!("GetOrganization")
    }

    async fn list_organizations(
        &self,
        _: Request<ListOrganizationsRequest>,
    ) -> Result<Response<ListOrganizationsResponse>, Status> {
        unsupported!("ListOrganizations")
    }

    async fn get_user(
        &self,
        _: Request<GetUserRequest>,
    ) -> Result<Response<GetUserResponse>, Status> {
        unsupported!("GetUser")
    }

    async fn get_term(
        &self,
        _: Request<GetTermRequest>,
    ) -> Result<Response<GetTermResponse>, Status> {
        unsupported!("GetTerm")
    }

    async fn list_terms(
        &self,
        _: Request<ListTermsRequest>,
    ) -> Result<Response<ListTermsResponse>, Status> {
        unsupported!("ListTerms")
    }

    async fn get_enrollment(
        &self,
        _: Request<GetEnrollmentRequest>,
    ) -> Result<Response<GetEnrollmentResponse>, Status> {
        unsupported!("GetEnrollment")
    }

    async fn list_enrollments(
        &self,
        _: Request<ListEnrollmentsRequest>,
    ) -> Result<Response<ListEnrollmentsResponse>, Status> {
        unsupported!("ListEnrollments")
    }
}
