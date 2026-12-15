//! Consolidated regression suite (one test binary to keep link times bounded).

#![cfg(not(target_arch = "wasm32"))]

#[path = "regressions/api_aliases.rs"]
mod api_aliases;
#[path = "regressions/email.rs"]
mod email;
#[path = "regressions/export_edges.rs"]
mod export_edges;
#[path = "regressions/expressiveness.rs"]
mod expressiveness;
#[path = "regressions/inputs_edges.rs"]
mod inputs_edges;
#[path = "regressions/layout_edges.rs"]
mod layout_edges;
#[path = "regressions/media.rs"]
mod media;
#[path = "regressions/properties.rs"]
mod properties;
#[path = "regressions/security.rs"]
mod security;
#[path = "regressions/service_edges.rs"]
mod service_edges;
#[path = "regressions/signing_edges.rs"]
mod signing_edges;
#[path = "regressions/text_export.rs"]
mod text_export;
#[path = "regressions/toon_edges.rs"]
mod toon_edges;
