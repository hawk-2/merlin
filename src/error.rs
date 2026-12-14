use thiserror::Error;
use tonic::Status;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Invalid configuration: {0}")]
    Configuration(String),

    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    #[error("Google login: {0}")]
    Login(String),

    #[error("Authentication required")]
    Unauthenticated,

    #[error("Permission denied")]
    PermissionDenied,

    #[error("Resource not found")]
    NotFound,

    #[error("Unsupported operation: {0}")]
    Unsupported(String),

    #[error("Upstream unavailable")]
    Unavailable,

    #[error("Invalid upstream response: {0}")]
    InvalidResponse(String),

    #[error("Upstream rate limit exceeded")]
    RateLimited,
}

/// Serde messages can quote the input, so only the position is kept.
impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Error::InvalidResponse(format!(
            "Unexpected JSON at line {} column {}",
            error.line(),
            error.column()
        ))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<Error> for Status {
    fn from(error: Error) -> Self {
        match error {
            Error::Configuration(_) => Status::internal("Invalid adapter configuration"),

            Error::InvalidRequest(msg) => Status::invalid_argument(msg),

            Error::Unauthenticated | Error::Login(_) => {
                Status::unauthenticated("Authentication required")
            }

            Error::PermissionDenied => Status::permission_denied("Permission denied"),

            Error::NotFound => Status::not_found("Resource not found"),

            Error::Unsupported(msg) => Status::unimplemented(msg),

            Error::RateLimited => Status::resource_exhausted("Upstream rate limit"),

            Error::Unavailable => Status::unavailable("Upstream unavailable"),

            Error::InvalidResponse(_) => Status::data_loss("Invalid upstream response"),
        }
    }
}
