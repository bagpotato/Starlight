//! Error type for browser detection and import.

/// Result alias used across `sl-import`.
pub type Result<T> = std::result::Result<T, ImportError>;

/// Errors returned by `sl-import`.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("store: {0}")]
    Store(#[from] sl_core::Error),
    #[error("private profile: {0}")]
    PrivateProfile(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid profile: {0}")]
    InvalidProfile(String),
    #[error("import cancelled")]
    Cancelled,
}

impl ImportError {
    /// Stable machine-readable error code (used over IPC).
    pub fn code(&self) -> &'static str {
        match self {
            ImportError::Io(_) => "io",
            ImportError::Sqlite(_) => "sqlite",
            ImportError::Json(_) => "json",
            ImportError::Store(e) => e.code(),
            ImportError::PrivateProfile(_) => "privateProfile",
            ImportError::NotFound(_) => "notFound",
            ImportError::InvalidProfile(_) => "invalidProfile",
            ImportError::Cancelled => "cancelled",
        }
    }
}
