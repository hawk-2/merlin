mod common;

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use common::adapter;
use lmspec::{
    academic::v1::academic_service_server::AcademicService,
    academic::v1::{academic_service_client::AcademicServiceClient, *},
    assessment::v1::assessment_service_server::AssessmentService,
    assessment::v1::{assessment_service_client::AssessmentServiceClient, *},
    classroom::v1::classroom_service_server::ClassroomService,
    classroom::v1::{classroom_service_client::ClassroomServiceClient, *},
    common::v1::{PageRequest, ResourceKind, ResourceMetadata, ResourceRef},
    provider::v1::provider_service_server::ProviderService,
    provider::v1::{provider_service_client::ProviderServiceClient, *},
};
use merlin::{
    adapter::Adapter,
    config::Config,
    error::Result as SourceResult,
    google::{
        models as google,
        source::{FixtureSource, Source},
    },
    services::{
        academic::AcademicRpc, assessment::AssessmentRpc, authenticated_router,
        classroom::ClassroomRpc, provider::ProviderRpc, router,
    },
};
use pretty_assertions::assert_eq;
use tokio::{net::TcpListener, sync::oneshot};
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{Code, Request};

const FIXTURE: &str = include_str!("../fixtures/classroom.json");

fn reference(metadata: &Option<ResourceMetadata>) -> ResourceRef {
    metadata.as_ref().unwrap().r#ref.clone().unwrap()
}

fn id(metadata: &Option<ResourceMetadata>) -> String {
    reference(metadata).resource_id
}

async fn assignments(adapter: &Adapter, query: ListAssignmentsRequest) -> ListAssignmentsResponse {
    ClassroomRpc::new(adapter.clone())
        .list_assignments(Request::new(query))
        .await
        .unwrap()
        .into_inner()
}

async fn progress(
    adapter: &Adapter,
    query: ListStudentAssignmentsRequest,
) -> Vec<StudentAssignment> {
    ClassroomRpc::new(adapter.clone())
        .list_student_assignments(Request::new(query))
        .await
        .unwrap()
        .into_inner()
        .student_assignments
}

#[tokio::test]
async fn identifies_the_provider() {
    let info = ProviderRpc::new(adapter())
        .get_provider_info(Request::new(GetProviderInfoRequest {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(info.provider.unwrap().id, "google-classroom");
    assert_eq!(info.adapter.unwrap().name, "Merlin");

    let instance = ProviderRpc::new(adapter())
        .get_connection_info(Request::new(GetConnectionInfoRequest {}))
        .await
        .unwrap()
        .into_inner()
        .connection
        .unwrap()
        .instance
        .unwrap();
    assert_eq!(instance.id, "merlin-fixture");
    assert_eq!(instance.timezone.as_deref(), Some("America/New_York"));
}

#[tokio::test]
async fn capabilities_match_the_table() {
    let expected: &[(&str, &[&str])] = &[
        ("academic.v1.AcademicService/GetCourse", &[]),
        ("academic.v1.AcademicService/GetCurrentUser", &[]),
        ("academic.v1.AcademicService/GetSection", &[]),
        ("academic.v1.AcademicService/ListCourses", &[]),
        ("academic.v1.AcademicService/ListSections", &["course"]),
        ("assessment.v1.AssessmentService/GetGrade", &[]),
        (
            "assessment.v1.AssessmentService/ListGrades",
            &["student", "assignment", "section", "statuses"],
        ),
        ("classroom.v1.ClassroomService/GetAssignment", &[]),
        ("classroom.v1.ClassroomService/GetStudentAssignment", &[]),
        ("classroom.v1.ClassroomService/GetSubmission", &[]),
        (
            "classroom.v1.ClassroomService/ListAnnouncements",
            &["section"],
        ),
        (
            "classroom.v1.ClassroomService/ListAssignments",
            &["section", "topic", "kinds"],
        ),
        (
            "classroom.v1.ClassroomService/ListMaterials",
            &["section", "topic", "kinds"],
        ),
        (
            "classroom.v1.ClassroomService/ListStudentAssignments",
            &["student", "section", "assignment", "progress_statuses"],
        ),
        (
            "classroom.v1.ClassroomService/ListSubmissions",
            &["assignment", "author", "statuses"],
        ),
        ("classroom.v1.ClassroomService/ListTopics", &["section"]),
        ("provider.v1.ProviderService/GetCapabilities", &[]),
        ("provider.v1.ProviderService/GetConnectionInfo", &[]),
        ("provider.v1.ProviderService/GetProviderInfo", &[]),
    ];
    let methods = ProviderRpc::new(adapter())
        .get_capabilities(Request::new(GetCapabilitiesRequest::default()))
        .await
        .unwrap()
        .into_inner()
        .capabilities
        .unwrap()
        .methods;
    assert!(!methods.iter().any(|m| m.method.contains("TaskService")));
    let mut supported: Vec<_> = methods
        .iter()
        .filter(|m| m.support() != SupportLevel::Unsupported)
        .map(|m| {
            let filters = m.supported_filters.clone().unwrap_or_default().paths;
            (m.method.clone(), filters)
        })
        .collect();
    supported.sort();
    let expected: Vec<_> = expected
        .iter()
        .map(|(method, filters)| {
            let filters = filters.iter().map(|f| f.to_string()).collect::<Vec<_>>();
            (format!("lmspec.{method}"), filters)
        })
        .collect();
    assert_eq!(supported, expected);
}

#[tokio::test]
async fn same_item_id_in_two_courses_stays_separate() {
    let list = assignments(&adapter(), Default::default())
        .await
        .assignments;
    let ids: BTreeSet<_> = list.iter().map(|item| id(&item.metadata)).collect();
    assert!(ids.contains("101:1") && ids.contains("102:1"));
    assert_eq!(ids.len(), 10);
}

#[tokio::test]
async fn kestrel_can_join_progress_to_assignments() {
    let adapter = adapter();
    let known: Vec<_> = assignments(&adapter, Default::default())
        .await
        .assignments
        .iter()
        .map(|item| reference(&item.metadata))
        .collect();
    let user = AcademicRpc::new(adapter.clone())
        .get_current_user(Request::new(GetCurrentUserRequest {}))
        .await
        .unwrap()
        .into_inner()
        .user
        .unwrap();
    assert_eq!(user.display_name, "Sample Student");
    let items = progress(&adapter, Default::default()).await;
    assert_eq!(items.len(), 9);
    for item in items {
        assert!(known.contains(&item.assignment.unwrap()));
        assert_eq!(item.student.unwrap(), reference(&user.metadata));
    }
}

#[tokio::test]
async fn supported_filters_narrow_the_list() {
    let adapter = adapter();
    let refer = |kind, id: &str| Some(adapter.identity.reference(kind, id));
    let ids = |list: ListAssignmentsResponse| -> Vec<_> {
        list.assignments
            .iter()
            .map(|item| id(&item.metadata))
            .collect()
    };

    let query = ListAssignmentsRequest {
        section: refer(ResourceKind::Section, "102"),
        ..Default::default()
    };
    assert_eq!(
        ids(assignments(&adapter, query).await),
        ["102:1", "102:2", "102:3"]
    );
    let query = ListAssignmentsRequest {
        topic: refer(ResourceKind::Topic, "101:10"),
        ..Default::default()
    };
    assert_eq!(ids(assignments(&adapter, query).await), ["101:1", "101:2"]);
    let query = ListAssignmentsRequest {
        section: refer(ResourceKind::Section, "102"),
        topic: refer(ResourceKind::Topic, "101:10"),
        ..Default::default()
    };
    assert!(assignments(&adapter, query).await.assignments.is_empty());

    let query = ListStudentAssignmentsRequest {
        progress_statuses: vec![ProgressStatus::Completed as i32],
        ..Default::default()
    };
    let completed: Vec<_> = progress(&adapter, query)
        .await
        .iter()
        .map(|item| item.assignment.clone().unwrap().resource_id)
        .collect();
    assert_eq!(completed, ["101:3", "101:4", "102:2"]);

    let query = ListGradesRequest {
        section: refer(ResourceKind::Section, "101"),
        ..Default::default()
    };
    let grades = AssessmentRpc::new(adapter.clone())
        .list_grades(Request::new(query))
        .await
        .unwrap()
        .into_inner()
        .grades;
    assert_eq!(grades.len(), 2);
}

#[tokio::test]
async fn rejects_filters_it_cannot_honor() {
    let rpc = ClassroomRpc::new(adapter());
    let missing = rpc
        .list_student_assignments(Request::new(ListStudentAssignmentsRequest {
            missing: Some(true),
            ..Default::default()
        }))
        .await
        .unwrap_err();
    assert_eq!(missing.code(), Code::InvalidArgument);
    let publication = rpc
        .list_assignments(Request::new(ListAssignmentsRequest {
            publication_statuses: vec![PublicationStatus::Published as i32],
            ..Default::default()
        }))
        .await
        .unwrap_err();
    assert_eq!(publication.code(), Code::InvalidArgument);
}

async fn pages(adapter: &Adapter, size: u32) -> Vec<Vec<String>> {
    let mut pages = Vec::new();
    let mut token = None;
    loop {
        let list = assignments(
            adapter,
            ListAssignmentsRequest {
                page: Some(PageRequest {
                    allow_partial_results: None,
                    page_size: Some(size),
                    page_token: token,
                }),
                ..Default::default()
            },
        )
        .await;
        pages.push(
            list.assignments
                .iter()
                .map(|item| id(&item.metadata))
                .collect(),
        );
        token = list.page.unwrap().next_page_token;
        if token.is_none() {
            return pages;
        }
    }
}

#[tokio::test]
async fn pages_without_gaps_or_repeats() {
    let pages = pages(&adapter(), 2).await;
    assert_eq!(pages.len(), 5);
    let seen = pages.concat();
    let unique: BTreeSet<_> = seen.iter().collect();
    assert_eq!((seen.len(), unique.len()), (10, 10));
}

/// The fixture, optionally with one slow class or posing as live data.
struct Wrapped {
    inner: FixtureSource,
    slow: &'static str,
    live: bool,
}

#[tonic::async_trait]
impl Source for Wrapped {
    async fn current_user(&self) -> SourceResult<google::UserProfile> {
        self.inner.current_user().await
    }
    async fn courses(&self) -> SourceResult<Vec<google::Course>> {
        self.inner.courses().await
    }
    async fn course_work(&self, course: &str) -> SourceResult<Vec<google::CourseWork>> {
        if course == self.slow {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        self.inner.course_work(course).await
    }
    async fn submissions(&self, course: &str) -> SourceResult<Vec<google::StudentSubmission>> {
        self.inner.submissions(course).await
    }
    async fn topics(&self, course: &str) -> SourceResult<Vec<google::Topic>> {
        self.inner.topics(course).await
    }
    async fn materials(&self, course: &str) -> SourceResult<Vec<google::CourseWorkMaterial>> {
        self.inner.materials(course).await
    }
    async fn announcements(&self, course: &str) -> SourceResult<Vec<google::Announcement>> {
        self.inner.announcements(course).await
    }
    fn fixture(&self) -> bool {
        !self.live
    }
}

#[tokio::test]
async fn fetch_order_does_not_change_pages() {
    let slow = |class| {
        let source = Wrapped {
            inner: FixtureSource::from_json(FIXTURE).unwrap(),
            slow: class,
            live: false,
        };
        Adapter::new(Config::fixture(), Arc::new(source)).unwrap()
    };
    assert_eq!(pages(&slow("101"), 3).await, pages(&slow("102"), 3).await);
}

#[tokio::test]
async fn cursors_only_work_where_they_were_issued() {
    let adapter = adapter();
    let page = |token: Option<String>| {
        Some(PageRequest {
            allow_partial_results: None,
            page_size: Some(1),
            page_token: token,
        })
    };
    let query = |token| ListAssignmentsRequest {
        page: page(token),
        ..Default::default()
    };
    let token = assignments(&adapter, query(None))
        .await
        .page
        .unwrap()
        .next_page_token;
    assert!(token.is_some());
    let rpc = ClassroomRpc::new(adapter.clone());
    assert!(
        rpc.list_assignments(Request::new(query(token.clone())))
            .await
            .is_ok()
    );

    let mut filtered = query(token.clone());
    filtered.section = Some(adapter.identity.reference(ResourceKind::Section, "101"));
    let other_filter = rpc.list_assignments(Request::new(filtered)).await;
    let other_method = rpc
        .list_student_assignments(Request::new(ListStudentAssignmentsRequest {
            page: page(token.clone()),
            ..Default::default()
        }))
        .await;
    let other_sign_in = ClassroomRpc::new(common::adapter())
        .list_assignments(Request::new(query(token)))
        .await;
    for code in [
        other_filter.unwrap_err().code(),
        other_method.unwrap_err().code(),
        other_sign_in.unwrap_err().code(),
    ] {
        assert_eq!(code, Code::InvalidArgument);
    }
}

#[tokio::test]
async fn no_classes_is_an_empty_list() {
    let source = FixtureSource::from_json(
        r#"{"user":{"id":"900"},"courses":[],"courseWork":[],"submissions":[],
            "topics":[],"materials":[],"announcements":[]}"#,
    )
    .unwrap();
    let adapter = Adapter::new(Config::fixture(), Arc::new(source)).unwrap();
    let academic = AcademicRpc::new(adapter.clone());
    let classroom = ClassroomRpc::new(adapter.clone());
    let assessment = AssessmentRpc::new(adapter);
    macro_rules! total {
        ($service:ident.$method:ident) => {
            $service
                .$method(Request::new(Default::default()))
                .await
                .unwrap()
                .into_inner()
                .page
                .unwrap()
                .total_size
        };
    }
    for total in [
        total!(academic.list_courses),
        total!(academic.list_sections),
        total!(classroom.list_assignments),
        total!(classroom.list_student_assignments),
        total!(classroom.list_submissions),
        total!(classroom.list_topics),
        total!(classroom.list_materials),
        total!(classroom.list_announcements),
        total!(assessment.list_grades),
    ] {
        assert_eq!(total, Some(0));
    }
}

#[tokio::test]
async fn records_for_unlisted_assignments_are_skipped() {
    let mut data: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let work = data["courseWork"].as_array_mut().unwrap();
    work.retain(|row| !(row["courseId"] == "101" && row["id"] == "4"));
    let source = FixtureSource::from_json(&data.to_string()).unwrap();
    let adapter = Adapter::new(Config::fixture(), Arc::new(source)).unwrap();
    assert_eq!(progress(&adapter, Default::default()).await.len(), 8);
}

#[tokio::test]
async fn get_methods_find_one_resource() {
    let adapter = adapter();
    let refer = |kind, id: &str| Some(adapter.identity.reference(kind, id));
    let academic = AcademicRpc::new(adapter.clone());
    let classroom = ClassroomRpc::new(adapter.clone());

    let course = academic
        .get_course(Request::new(GetCourseRequest {
            r#ref: refer(ResourceKind::Course, "102"),
        }))
        .await
        .unwrap()
        .into_inner()
        .course;
    assert_eq!(course.unwrap().title, "Sample History");
    let section = academic
        .get_section(Request::new(GetSectionRequest {
            r#ref: refer(ResourceKind::Section, "101"),
        }))
        .await
        .unwrap()
        .into_inner()
        .section;
    assert_eq!(section.unwrap().room.as_deref(), Some("301"));
    let assignment = classroom
        .get_assignment(Request::new(GetAssignmentRequest {
            r#ref: refer(ResourceKind::Assignment, "102:2"),
        }))
        .await
        .unwrap()
        .into_inner()
        .assignment;
    assert_eq!(assignment.unwrap().title, "Map annotation");
    let absent = classroom
        .get_assignment(Request::new(GetAssignmentRequest {
            r#ref: refer(ResourceKind::Assignment, "102:99"),
        }))
        .await
        .unwrap_err();
    assert_eq!(absent.code(), Code::NotFound);

    // Leaving out the student means the signed-in one.
    for student in [None, refer(ResourceKind::User, "900")] {
        let item = classroom
            .get_student_assignment(Request::new(GetStudentAssignmentRequest {
                assignment: refer(ResourceKind::Assignment, "101:3"),
                student,
            }))
            .await
            .unwrap()
            .into_inner()
            .student_assignment
            .unwrap();
        assert_eq!(item.progress(), ProgressStatus::Completed);
        assert_eq!(item.late, Some(false));
    }
    let submission = classroom
        .get_submission(Request::new(GetSubmissionRequest {
            r#ref: refer(ResourceKind::Submission, "101:6:s6"),
        }))
        .await
        .unwrap()
        .into_inner()
        .submission;
    assert_eq!(submission.unwrap().status(), SubmissionStatus::Withdrawn);
    let grade = AssessmentRpc::new(adapter.clone())
        .get_grade(Request::new(GetGradeRequest {
            r#ref: refer(ResourceKind::Grade, "101:5:900"),
        }))
        .await
        .unwrap()
        .into_inner()
        .grade;
    assert_eq!(grade.unwrap().status(), GradeStatus::Published);
}

#[tokio::test]
async fn writes_are_unimplemented() {
    let status = ClassroomRpc::new(adapter())
        .update_student_progress(Request::new(UpdateStudentProgressRequest::default()))
        .await
        .unwrap_err();
    assert_eq!(status.code(), Code::Unimplemented);
}

fn live() -> Adapter {
    let source = Wrapped {
        inner: FixtureSource::from_json(FIXTURE).unwrap(),
        slow: "",
        live: true,
    };
    Adapter::new(
        Config::google("America/New_York").unwrap(),
        Arc::new(source),
    )
    .unwrap()
}

async fn serve(router: tonic::transport::server::Router) -> (String, oneshot::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (shutdown, stop) = oneshot::channel();
    tokio::spawn(
        router.serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
            let _ = stop.await;
        }),
    );
    (endpoint, shutdown)
}

#[tokio::test]
async fn the_google_profile_needs_a_credential() {
    let fixture = Arc::new(FixtureSource::from_json(FIXTURE).unwrap());
    assert!(Adapter::new(Config::google("America/New_York").unwrap(), fixture).is_err());
    assert!(router(live()).is_err());
    assert!(authenticated_router(live(), "a".repeat(31).into()).is_err());

    let credential = "a".repeat(32);
    let (endpoint, _shutdown) =
        serve(authenticated_router(live(), credential.clone().into()).unwrap()).await;
    let mut client = AcademicServiceClient::connect(endpoint).await.unwrap();
    let call = |authorization: Option<String>| {
        let mut request = Request::new(ListCoursesRequest::default());
        if let Some(value) = authorization {
            request
                .metadata_mut()
                .insert("authorization", value.parse().unwrap());
        }
        request
    };
    for refused in [None, Some(format!("Bearer {}", "b".repeat(32)))] {
        let status = client.list_courses(call(refused)).await.unwrap_err();
        assert_eq!(status.code(), Code::Unauthenticated);
    }
    let allowed = call(Some(format!("Bearer {credential}")));
    assert_eq!(
        client
            .list_courses(allowed)
            .await
            .unwrap()
            .into_inner()
            .courses
            .len(),
        2
    );
}

#[tokio::test]
async fn round_trips_over_a_real_connection() {
    let (endpoint, _shutdown) = serve(router(adapter()).unwrap()).await;
    let mut provider = ProviderServiceClient::connect(endpoint.clone())
        .await
        .unwrap();
    let mut academic = AcademicServiceClient::connect(endpoint.clone())
        .await
        .unwrap();
    let mut classroom = ClassroomServiceClient::connect(endpoint.clone())
        .await
        .unwrap();
    let mut assessment = AssessmentServiceClient::connect(endpoint).await.unwrap();
    macro_rules! count {
        ($client:ident.$method:ident, $field:ident) => {
            $client
                .$method(Request::new(Default::default()))
                .await
                .unwrap()
                .into_inner()
                .$field
                .len()
        };
    }
    assert!(
        provider
            .get_capabilities(GetCapabilitiesRequest::default())
            .await
            .is_ok()
    );
    assert_eq!(count!(academic.list_courses, courses), 2);
    assert_eq!(count!(academic.list_sections, sections), 2);
    assert_eq!(count!(classroom.list_assignments, assignments), 10);
    assert_eq!(
        count!(classroom.list_student_assignments, student_assignments),
        9
    );
    assert_eq!(count!(classroom.list_submissions, submissions), 7);
    assert_eq!(count!(classroom.list_topics, topics), 2);
    assert_eq!(count!(classroom.list_materials, materials), 1);
    assert_eq!(count!(classroom.list_announcements, announcements), 1);
    assert_eq!(count!(assessment.list_grades, grades), 3);
}
