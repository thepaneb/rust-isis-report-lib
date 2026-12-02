//! Compatibility facade for the Chromium/CDP PDF backend.
//!
//! The implementation lives inside `isis-report-lib` so the public crate can
//! be packaged without an unpublished dependency. This internal crate keeps
//! the historical `isis_report_pdf` import path for workspace consumers and
//! direct development.

pub use isis_report_lib::pdf_backend::*;
