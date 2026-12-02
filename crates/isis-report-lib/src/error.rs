//! Error type shared by the public API.

use std::path::PathBuf;

/// Result alias used across the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything the library can fail with.
///
/// Messages are intentionally about the contract (field names, shapes,
/// options), never about report values: payloads are untrusted input.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Payload(String),
    #[error("{0}")]
    Layout(String),
    #[error("{0}")]
    Option(String),
    #[error("Template error: {0}")]
    Template(String),
    #[error("PDF error: {0}")]
    Pdf(String),
    #[error("Signature error: {0}")]
    Signature(String),
    #[error("Feature disabled: {0}")]
    FeatureDisabled(&'static str),
    #[error("Template directory not found: {0}")]
    TemplateDirNotFound(PathBuf),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("CSV error: {0}")]
    Csv(#[from] csv::Error),
    #[error("{0}")]
    Message(String),
}

#[cfg(feature = "xlsx")]
impl From<rust_xlsxwriter::XlsxError> for Error {
    fn from(error: rust_xlsxwriter::XlsxError) -> Self {
        Self::Message(format!("XLSX error: {error}"))
    }
}

#[cfg(feature = "arrow")]
impl From<arrow::error::ArrowError> for Error {
    fn from(error: arrow::error::ArrowError) -> Self {
        Self::option(format!("Arrow error: {error}"))
    }
}

#[cfg(feature = "polars")]
impl From<polars::prelude::PolarsError> for Error {
    fn from(error: polars::prelude::PolarsError) -> Self {
        Self::option(format!("Polars error: {error}"))
    }
}

#[cfg(feature = "duckdb")]
impl From<duckdb::Error> for Error {
    fn from(error: duckdb::Error) -> Self {
        Self::option(format!("DuckDB error: {error}"))
    }
}

#[cfg(feature = "sqlite")]
impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::option(format!("SQLite error: {error}"))
    }
}

impl Error {
    pub fn payload(message: impl Into<String>) -> Self {
        Self::Payload(message.into())
    }

    pub fn layout(message: impl Into<String>) -> Self {
        Self::Layout(message.into())
    }

    pub fn option(message: impl Into<String>) -> Self {
        Self::Option(message.into())
    }

    pub fn template(message: impl Into<String>) -> Self {
        Self::Template(message.into())
    }

    pub fn pdf(message: impl Into<String>) -> Self {
        Self::Pdf(message.into())
    }

    pub fn signature(message: impl Into<String>) -> Self {
        Self::Signature(message.into())
    }

    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}
