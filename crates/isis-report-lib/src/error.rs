//! Error type shared by the public API.

use std::path::PathBuf;

/// Result alias used across the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// A validation failure with the field it refers to, when known.
///
/// The message is unchanged from the string payloads of 1.x, so `Display`
/// output stays identical; `field` adds structure for callers that want it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Detail {
    /// Human-readable message.
    pub message: String,
    /// Payload field or option name, when known.
    pub field: Option<String>,
}

impl Detail {
    /// Create a detail without a field.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: None,
        }
    }

    /// Create a detail for a specific field.
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field.into()),
        }
    }
}

impl std::fmt::Display for Detail {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

/// Everything the library can fail with.
///
/// Messages are intentionally about the contract (field names, shapes,
/// options), never about report values: payloads are untrusted input.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Invalid payload shape or values.
    #[error("{0}")]
    Payload(Detail),
    /// Layout building failure.
    #[error("{0}")]
    Layout(Detail),
    /// Invalid option or argument.
    #[error("{0}")]
    Option(Detail),
    /// Template resolution or rendering failure.
    #[error("Template error: {0}")]
    Template(Detail),
    /// PDF backend failure.
    #[error("PDF error: {0}")]
    Pdf(Detail),
    /// Signature or verification failure.
    #[error("Signature error: {0}")]
    Signature(Detail),
    /// The requested feature was compiled out.
    #[error("Feature disabled: {0}")]
    FeatureDisabled(&'static str),
    /// The configured template directory does not exist.
    #[error("Template directory not found: {0}")]
    TemplateDirNotFound(PathBuf),
    /// Filesystem error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON serialization/deserialization error.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// CSV parsing/serialization error.
    #[error("CSV error: {0}")]
    Csv(#[from] csv::Error),
    /// XLSX serialization error.
    #[cfg(feature = "xlsx")]
    #[error("XLSX error: {0}")]
    Xlsx(#[source] rust_xlsxwriter::XlsxError),
    /// Arrow adapter error.
    #[cfg(feature = "arrow")]
    #[error("Arrow error: {0}")]
    Arrow(#[source] Box<arrow::error::ArrowError>),
    /// Polars adapter error.
    #[cfg(feature = "polars")]
    #[error("Polars error: {0}")]
    Polars(#[source] Box<polars::prelude::PolarsError>),
    /// DuckDB adapter error.
    #[cfg(feature = "duckdb")]
    #[error("DuckDB error: {0}")]
    DuckDb(#[source] Box<duckdb::Error>),
    /// SQLite adapter error.
    #[cfg(feature = "sqlite")]
    #[error("SQLite error: {0}")]
    Sqlite(#[source] Box<rusqlite::Error>),
    /// Any other error with a ready message.
    #[error("{0}")]
    Message(String),
}

/// Coarse, matchable classification of [`Error`].
///
/// The variants carry free-form messages, so use the kind when reacting to a
/// family of failures (retry, fall back, report to the caller) instead of
/// matching message text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Invalid payload shape or values.
    Payload,
    /// Layout building failure.
    Layout,
    /// Invalid option or argument.
    Option,
    /// Template resolution or rendering failure.
    Template,
    /// PDF backend failure.
    Pdf,
    /// Signature or verification failure.
    Signature,
    /// The requested feature was compiled out.
    FeatureDisabled,
    /// The configured template directory does not exist.
    TemplateDirNotFound,
    /// Filesystem error.
    Io,
    /// JSON serialization/deserialization error.
    Json,
    /// CSV parsing/serialization error.
    Csv,
    /// XLSX serialization error.
    Xlsx,
    /// Arrow adapter error.
    Arrow,
    /// Polars adapter error.
    Polars,
    /// DuckDB adapter error.
    DuckDb,
    /// SQLite adapter error.
    Sqlite,
    /// Any other error with a ready message.
    Message,
}

#[cfg(feature = "xlsx")]
impl From<rust_xlsxwriter::XlsxError> for Error {
    fn from(error: rust_xlsxwriter::XlsxError) -> Self {
        Self::Xlsx(error)
    }
}

#[cfg(feature = "arrow")]
impl From<arrow::error::ArrowError> for Error {
    fn from(error: arrow::error::ArrowError) -> Self {
        Self::Arrow(Box::new(error))
    }
}

#[cfg(feature = "polars")]
impl From<polars::prelude::PolarsError> for Error {
    fn from(error: polars::prelude::PolarsError) -> Self {
        Self::Polars(Box::new(error))
    }
}

#[cfg(feature = "duckdb")]
impl From<duckdb::Error> for Error {
    fn from(error: duckdb::Error) -> Self {
        Self::DuckDb(Box::new(error))
    }
}

#[cfg(feature = "sqlite")]
impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(Box::new(error))
    }
}

impl Error {
    /// Coarse classification for callers that must react to a family of errors.
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Payload(_) => ErrorKind::Payload,
            Self::Layout(_) => ErrorKind::Layout,
            Self::Option(_) => ErrorKind::Option,
            Self::Template(_) => ErrorKind::Template,
            Self::Pdf(_) => ErrorKind::Pdf,
            Self::Signature(_) => ErrorKind::Signature,
            Self::FeatureDisabled(_) => ErrorKind::FeatureDisabled,
            Self::TemplateDirNotFound(_) => ErrorKind::TemplateDirNotFound,
            Self::Io(_) => ErrorKind::Io,
            Self::Json(_) => ErrorKind::Json,
            Self::Csv(_) => ErrorKind::Csv,
            #[cfg(feature = "xlsx")]
            Self::Xlsx(_) => ErrorKind::Xlsx,
            #[cfg(feature = "arrow")]
            Self::Arrow(_) => ErrorKind::Arrow,
            #[cfg(feature = "polars")]
            Self::Polars(_) => ErrorKind::Polars,
            #[cfg(feature = "duckdb")]
            Self::DuckDb(_) => ErrorKind::DuckDb,
            #[cfg(feature = "sqlite")]
            Self::Sqlite(_) => ErrorKind::Sqlite,
            Self::Message(_) => ErrorKind::Message,
        }
    }

    /// Create a payload error.
    pub fn payload(message: impl Into<String>) -> Self {
        Self::Payload(Detail::new(message))
    }

    /// Create a layout error.
    pub fn layout(message: impl Into<String>) -> Self {
        Self::Layout(Detail::new(message))
    }

    /// Create an option error.
    pub fn option(message: impl Into<String>) -> Self {
        Self::Option(Detail::new(message))
    }

    /// Create a template error.
    pub fn template(message: impl Into<String>) -> Self {
        Self::Template(Detail::new(message))
    }

    /// Create a PDF error.
    pub fn pdf(message: impl Into<String>) -> Self {
        Self::Pdf(Detail::new(message))
    }

    /// Create a signature error.
    pub fn signature(message: impl Into<String>) -> Self {
        Self::Signature(Detail::new(message))
    }

    /// Create a generic message error.
    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    /// Create a payload error for a specific field.
    pub fn payload_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Payload(Detail::field(field, message))
    }

    /// Create a layout error for a specific field.
    pub fn layout_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Layout(Detail::field(field, message))
    }

    /// Create an option error for a specific option.
    pub fn option_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Option(Detail::field(field, message))
    }

    /// Create a template error for a specific template.
    pub fn template_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Template(Detail::field(field, message))
    }

    /// Create a signature error for a specific input.
    pub fn signature_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Signature(Detail::field(field, message))
    }

    /// Create a PDF error for a specific input.
    pub fn pdf_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Pdf(Detail::field(field, message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(feature = "xlsx", feature = "arrow"))]
    use std::error::Error as _;

    #[test]
    fn constructors_and_display_cover_every_variant() {
        assert_eq!(Error::payload("p").to_string(), "p");
        assert_eq!(Error::layout("l").to_string(), "l");
        assert_eq!(Error::option("o").to_string(), "o");
        assert_eq!(Error::template("t").to_string(), "Template error: t");
        assert_eq!(Error::pdf("p").to_string(), "PDF error: p");
        assert_eq!(Error::signature("s").to_string(), "Signature error: s");
        assert_eq!(Error::message("m").to_string(), "m");
        assert_eq!(Error::FeatureDisabled("x").to_string(), "Feature disabled: x");
        assert!(Error::TemplateDirNotFound(PathBuf::from("/tmp/x")).to_string().contains("/tmp/x"));

        let io = Error::from(std::io::Error::other("io"));
        assert!(io.to_string().contains("I/O error"));
        let json = Error::from(serde_json::from_str::<serde_json::Value>("{").unwrap_err());
        assert!(json.to_string().contains("JSON error"));
        let mut csv = csv::Reader::from_reader("a,b\n1\n".as_bytes());
        assert!(csv.records().any(|record| record.is_err()));

        #[cfg(feature = "xlsx")]
        {
            let error = Error::from(rust_xlsxwriter::XlsxError::RowColumnLimitError);
            assert!(error.to_string().contains("XLSX error"));
            assert_eq!(error.kind(), ErrorKind::Xlsx);
            assert!(error.source().is_some());
        }
        #[cfg(feature = "arrow")]
        {
            let error = Error::from(arrow::error::ArrowError::ComputeError("x".into()));
            assert!(error.to_string().contains("Arrow error"));
            assert_eq!(error.kind(), ErrorKind::Arrow);
            assert!(error.source().is_some_and(|source| source.to_string().contains('x')));
        }
        #[cfg(feature = "polars")]
        {
            let error = Error::from(polars::prelude::PolarsError::ComputeError("x".into()));
            assert!(error.to_string().contains("Polars error"));
            assert_eq!(error.kind(), ErrorKind::Polars);
        }
    }

    #[test]
    fn kind_classifies_every_family() {
        assert_eq!(Error::payload("x").kind(), ErrorKind::Payload);
        assert_eq!(Error::layout("x").kind(), ErrorKind::Layout);
        assert_eq!(Error::option("x").kind(), ErrorKind::Option);
        assert_eq!(Error::template("x").kind(), ErrorKind::Template);
        assert_eq!(Error::pdf("x").kind(), ErrorKind::Pdf);
        assert_eq!(Error::signature("x").kind(), ErrorKind::Signature);
        assert_eq!(Error::message("x").kind(), ErrorKind::Message);
        assert_eq!(Error::FeatureDisabled("x").kind(), ErrorKind::FeatureDisabled);
        assert_eq!(
            Error::TemplateDirNotFound(PathBuf::from("x")).kind(),
            ErrorKind::TemplateDirNotFound
        );
        assert_eq!(Error::from(std::io::Error::other("x")).kind(), ErrorKind::Io);
        assert_eq!(
            Error::from(serde_json::from_str::<serde_json::Value>("{").unwrap_err()).kind(),
            ErrorKind::Json
        );
    }
    #[test]
    fn details_carry_the_field() {
        let error = Error::payload_field("meta.title", "must be a string");
        assert_eq!(error.to_string(), "must be a string");
        assert_eq!(error.kind(), ErrorKind::Payload);
        match error {
            Error::Payload(detail) => {
                assert_eq!(detail.field.as_deref(), Some("meta.title"));
                assert_eq!(detail.message, "must be a string");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(Error::payload("plain").to_string(), "plain");
        let error = Error::layout_field("groups", "bad shape");
        assert_eq!(error.to_string(), "bad shape");
        match error {
            Error::Layout(detail) => assert_eq!(detail.field.as_deref(), Some("groups")),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(Error::option_field("page", "invalid").kind(), ErrorKind::Option);
        assert_eq!(Error::pdf_field("pdf", "bad").kind(), ErrorKind::Pdf);
        assert_eq!(Error::pdf_field("pdf", "bad").to_string(), "PDF error: bad");
        match Error::template_field("tpl", "bad") {
            Error::Template(detail) => assert_eq!(detail.field.as_deref(), Some("tpl")),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(Error::template_field("tpl", "bad").kind(), ErrorKind::Template);
        match Error::signature_field("sig", "bad") {
            Error::Signature(detail) => assert_eq!(detail.field.as_deref(), Some("sig")),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(Error::signature_field("sig", "bad").kind(), ErrorKind::Signature);
        match Error::pdf_field("pdf", "bad") {
            Error::Pdf(detail) => assert_eq!(detail.field.as_deref(), Some("pdf")),
            other => panic!("unexpected {other:?}"),
        }
        let mut csv = csv::Reader::from_reader("a,b\n1\n".as_bytes());
        let error = csv.records().find_map(|record| record.err()).unwrap();
        assert_eq!(Error::from(error).kind(), ErrorKind::Csv);
        #[cfg(feature = "duckdb")]
        assert_eq!(Error::from(duckdb::Error::InvalidQuery).kind(), ErrorKind::DuckDb);
        #[cfg(feature = "sqlite")]
        assert_eq!(Error::from(rusqlite::Error::InvalidQuery).kind(), ErrorKind::Sqlite);
    }
}
