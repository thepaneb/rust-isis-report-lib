# ADR 0001: Workspace layout and publishing

- Status: accepted
- Date: 2026-12-02

## Context

The project is a Rust port of the Python `isis-report-lib`. It must expose a
single crate that users can publish and depend on, while the Chromium/CDP PDF
backend pulls a large dependency tree (`chromiumoxide`, Tokio, Reqwest). The
backend was initially a separate crate, but `cargo publish` rejects path
dependencies without a published version.

## Decision

- Keep a Cargo workspace with two members:
  - `crates/isis-report-lib`: the public crate (`isis-report-lib`, lib
    `isis_report_lib`, binary `isis-report`).
  - `crates/isis-report-pdf`: a compatibility facade with `publish = false`.
- Implement the PDF backend inside the public crate in
  `src/pdf_backend.rs`, gated by the `pdf` feature.
- Publish only `isis-report-lib`. The facade depends on a versioned, path-based
  `isis-report-lib` so it keeps working inside the workspace.
- Set the workspace MSRV to Rust 1.89 (required by the `zip` version used by
  `rust_xlsxwriter`).

## Consequences

- A single `cargo publish -p isis-report-lib` ships the library, CLI and PDF
  backend.
- PDF dependencies remain optional; non-PDF users do not pay for Chromium.
- The facade is useful for existing workspace consumers but is not published.
- The MSRV is checked in CI with `cargo check -p isis-report-lib --features cli`.
