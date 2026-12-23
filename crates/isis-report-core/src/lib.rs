//! Shared building blocks for `isis-report-lib` and `isis-report-pdf`.
//!
//! This crate holds the pieces both crates need without a dependency cycle:
//! the [`Value`] JSON-like data model and the safe [`logging`] helpers.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod limits;
pub mod logging;
pub mod meta;
pub mod pyops;
pub mod value;

pub use value::Value;
