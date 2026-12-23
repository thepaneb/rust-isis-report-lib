//! PDF backends for `isis-report-lib`.
//!
//! The crate owns the PDF vocabulary and renderer port ([`pdf`]), the Chromium/
//! CDP backend (with its worker pool), the WeasyPrint shim and the experimental
//! fulgur backend, plus the lopdf-based conformance post-processing (PDF/A,
//! PDF/UA, metadata) and attachment helpers.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub(crate) use isis_report_core::{logging, value};

pub mod pdf;
pub mod pdf_backend;

mod pdf_attachments;

pub use pdf_attachments::*;
pub use pdf_backend::*;
