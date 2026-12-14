use lmspec::provider::v1::{provider_service_server::ProviderService, *};

use tonic::{Request, Response, Status};

use crate::{adapter::Adapter, config::Profile, identity::PROVIDER_ID};

#[derive(Clone)]
pub struct ProviderRpc {
    adapter: Adapter,
}

impl ProviderRpc {
    pub fn new(adapter: Adapter) -> Self {
        Self { adapter }
    }
}

const PROVIDER: &str = "lmspec.provider.v1.ProviderService";

struct Method {
    name: &'static str,
    filters: &'static [&'static str],
}

const fn read(name: &'static str, filters: &'static [&'static str]) -> Method {
    Method { name, filters }
}

/// Supported methods. Everything else these services define is unsupported.
const SERVICES: &[(&str, &[Method], &[&str])] = &[
    (
        PROVIDER,
        &[
            read("GetProviderInfo", &[]),
            read("GetConnectionInfo", &[]),
            read("GetCapabilities", &[]),
        ],
        &[],
    ),
    (
        "lmspec.academic.v1.AcademicService",
        &[
            read("GetCurrentUser", &[]),
            read("GetCourse", &[]),
            read("ListCourses", &[]),
            read("GetSection", &[]),
            read("ListSections", &["course"]),
        ],
        &[
            "GetOrganization",
            "ListOrganizations",
            "GetUser",
            "GetTerm",
            "ListTerms",
            "GetEnrollment",
            "ListEnrollments",
        ],
    ),
    (
        "lmspec.classroom.v1.ClassroomService",
        &[
            read("GetAssignment", &[]),
            read("ListAssignments", &["section", "topic", "kinds"]),
            read("GetStudentAssignment", &[]),
            read(
                "ListStudentAssignments",
                &["student", "section", "assignment", "progress_statuses"],
            ),
            read("GetSubmission", &[]),
            read("ListSubmissions", &["assignment", "author", "statuses"]),
            read("ListTopics", &["section"]),
            read("ListMaterials", &["section", "topic", "kinds"]),
            read("ListAnnouncements", &["section"]),
        ],
        &[
            "CreateAssignment",
            "UpdateAssignment",
            "DeleteAssignment",
            "PublishAssignment",
            "UpdateStudentProgress",
            "CreateSubmission",
            "UpdateSubmission",
            "SubmitSubmission",
            "WithdrawSubmission",
            "ListDiscussions",
            "ListDiscussionPosts",
            "CreateDiscussionPost",
        ],
    ),
    (
        "lmspec.assessment.v1.AssessmentService",
        &[
            read("GetGrade", &[]),
            read(
                "ListGrades",
                &["student", "assignment", "section", "statuses"],
            ),
        ],
        &[
            "CreateGrade",
            "UpdateGrade",
            "PublishGrade",
            "GetRubric",
            "ListRubrics",
        ],
    ),
];

pub(crate) fn service_names() -> impl Iterator<Item = &'static str> {
    SERVICES.iter().map(|(name, ..)| *name)
}

fn capability(name: String, profile: Profile) -> MethodCapability {
    let found = name.split_once('/').and_then(|(service, method)| {
        let (service, methods, _) = SERVICES.iter().find(|(name, ..)| *name == service)?;
        Some((*service, methods.iter().find(|m| m.name == method)?))
    });
    let Some((service, method)) = found else {
        return MethodCapability {
            method: name,
            support: SupportLevel::Unsupported as i32,
            ..Default::default()
        };
    };
    let local = service == PROVIDER;
    let list = method.name.starts_with("List");
    MethodCapability {
        method: name,
        support: if local {
            SupportLevel::Full
        } else {
            SupportLevel::Partial
        } as i32,
        // Google can still refuse a class after login.
        authorization: if local || profile == Profile::Fixture {
            AuthorizationStatus::Allowed
        } else {
            AuthorizationStatus::Conditional
        } as i32,
        supported_filters: list.then(|| prost_types::FieldMask {
            paths: method.filters.iter().map(|f| (*f).to_owned()).collect(),
        }),
        maximum_page_size: list.then_some(crate::pagination::MAX_PAGE_SIZE as u32),
        limitation: (!local).then(|| {
            match profile {
                Profile::Fixture => "Synthetic fixture data only",
                Profile::Google => {
                    "Active classes where the signed-in user is a student. Read only."
                }
            }
            .to_owned()
        }),
        ..Default::default()
    }
}

#[tonic::async_trait]
impl ProviderService for ProviderRpc {
    async fn get_provider_info(
        &self,
        _: Request<GetProviderInfoRequest>,
    ) -> Result<Response<GetProviderInfoResponse>, Status> {
        Ok(Response::new(GetProviderInfoResponse {
            provider: Some(Provider {
                id: PROVIDER_ID.into(),
                display_name: "Google Classroom".into(),
                homepage_url: Some("https://classroom.google.com".into()),
                ..Default::default()
            }),
            adapter: Some(AdapterInfo {
                name: "Merlin".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                protocol_versions: vec![ProtocolVersion {
                    major: 1,
                    minor: 0,
                    patch: 0,
                }],
                implementation_url: Some(env!("CARGO_PKG_REPOSITORY").into()),
                ..Default::default()
            }),
        }))
    }

    async fn get_connection_info(
        &self,
        _: Request<GetConnectionInfoRequest>,
    ) -> Result<Response<GetConnectionInfoResponse>, Status> {
        let config = &self.adapter.config;
        Ok(Response::new(GetConnectionInfoResponse {
            connection: Some(ConnectionInfo {
                id: self.adapter.connection_id.clone(),
                instance: Some(ProviderInstance {
                    id: config.instance_id.clone(),
                    provider_id: PROVIDER_ID.into(),
                    base_url: (config.profile == Profile::Google)
                        .then(|| "https://classroom.google.com".into()),
                    timezone: Some(config.timezone.to_string()),
                    ..Default::default()
                }),
                status: ConnectionStatus::Active as i32,
                established_at: Some(self.adapter.established_at),
                expires_at: None,
            }),
        }))
    }

    async fn get_capabilities(
        &self,
        request: Request<GetCapabilitiesRequest>,
    ) -> Result<Response<GetCapabilitiesResponse>, Status> {
        let request = request.into_inner();
        if request.scope.is_some() {
            return Err(Status::unimplemented(
                "Resource-scoped capabilities not implemented",
            ));
        }
        let requested = if request.methods.is_empty() {
            SERVICES
                .iter()
                .flat_map(|(service, supported, unsupported)| {
                    supported
                        .iter()
                        .map(|method| method.name)
                        .chain(unsupported.iter().copied())
                        .map(move |method| format!("{service}/{method}"))
                })
                .collect()
        } else {
            request.methods
        };
        let methods = requested
            .into_iter()
            .map(|name| capability(name, self.adapter.config.profile))
            .collect();
        Ok(Response::new(GetCapabilitiesResponse {
            capabilities: Some(CapabilitySet {
                scope: None,
                methods,
            }),
        }))
    }
}
