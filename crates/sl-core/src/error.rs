//! Error type for the store.

/// Result alias used across `sl-core`.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Every error the store can return.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("{entity} not found: {id}")]
    NotFound { entity: &'static str, id: String },
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("invalid download state transition: {from} -> {to}")]
    InvalidTransition { from: String, to: String },
    #[error("invalid import bundle: {0}")]
    InvalidImport(String),
    #[error("database schema version {found} is newer than supported {supported}")]
    SchemaTooNew { found: i64, supported: i64 },
}

impl Error {
    /// Stable machine-readable code (used as `error.code` over IPC).
    pub fn code(&self) -> &'static str {
        match self {
            Error::Sqlite(_) => "sqlite",
            Error::Json(_) => "json",
            Error::Io(_) => "io",
            Error::NotFound { .. } => "notFound",
            Error::InvalidInput(_) => "invalidInput",
            Error::InvalidTransition { .. } => "invalidTransition",
            Error::InvalidImport(_) => "invalidImport",
            Error::SchemaTooNew { .. } => "schemaTooNew",
        }
    }

    pub(crate) fn not_found(entity: &'static str, id: impl Into<String>) -> Self {
        Error::NotFound { entity, id: id.into() }
    }
}
