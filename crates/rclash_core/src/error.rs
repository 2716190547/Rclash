use thiserror::Error;

/// Canonical error type shared across `rclash_core`, `rclash_backend`, and `rclash_app`.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("unauthorized: core endpoint requires a valid secret (401)")]
    Unauthorized,

    #[error("http error {status}: {body}")]
    HttpStatus { status: u16, body: String },

    #[error("{0}")]
    InterruptedDownload(String),

    #[error("{message}")]
    SubscriptionDns {
        message: String,
        can_retry_encrypted: bool,
    },

    #[error("transport error: {0}")]
    Transport(String),

    #[error("serialization error: {0}")]
    Serialization(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("unsupported operation: {0}")]
    Unsupported(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("Rclash update package is missing or corrupt")]
    InvalidUpdatePackage,

    #[error("script sandbox error: {0}")]
    ScriptSandbox(String),

    #[error("import error: {0}")]
    Import(String),

    #[error("collision detected: {0}")]
    Collision(String),

    #[error("privilege error: {0}")]
    Privilege(String),
}
