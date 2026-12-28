use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum CoreError {
    #[error("Could not access the catalog: {0}")]
    Catalog(String),
    #[error("Invalid {field}: {message}")]
    InvalidPath {
        field: &'static str,
        message: String,
    },
    #[error("Could not access {field}: {message}")]
    PathAccess {
        field: &'static str,
        message: String,
    },
    #[error("Invalid import: {0}")]
    InvalidImport(String),
    #[error("Import not found: {0}")]
    ImportNotFound(String),
    #[error("Could not complete the import: {0}")]
    ImportIo(String),
    #[error("Filesystem operation failed: {0}")]
    Io(String),
    #[error("Deployment stopped: {0}")]
    Deployment(String),
    #[error("Git source request failed: {0}")]
    Github(String),
    #[error("Moonpool update failed: {0}")]
    Update(String),
}

impl From<rusqlite::Error> for CoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Catalog(error.to_string())
    }
}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<zip::result::ZipError> for CoreError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::InvalidImport(error.to_string())
    }
}
