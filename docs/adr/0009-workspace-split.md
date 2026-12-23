# ADR 0009: Core, PDF and library crates

- Status: accepted
- Date: 2026-12-23
- Supersedes: [ADR 0001](0001-workspace-and-publishing.md)

## Context

ADR 0001 kept the PDF backend inside `isis-report-lib` and left
`isis-report-pdf` as an unpublished facade, because `cargo publish` rejects a
path dependency without a published version. Moving Chromium into the PDF
crate requires `isis-report-lib` to depend on it, which is only possible if the
PDF crate does not depend back on the library. The PDF backend used `Value`,
`Meta`, `Limits`, `pyops` and the logging helpers from the library, so that was
a dependency cycle.

## Decision

- Split the shared, dependency-free pieces into `isis-report-core`:
  `Value`, `pyops`, logging, `Meta`, `Limits` and the limits parser.
- Move the PDF vocabulary (`pdf.rs`), the backends (`pdf_backend/*`, including
  the Chromium pool, WeasyPrint shim and fulgur), the conformance
  post-processing and the attachment helpers into `isis-report-pdf`.
- `isis-report-pdf` depends on `isis-report-core` only (plus PDF-specific
  third-party crates). `isis-report-lib` depends on both and re-exports the PDF
  types under `pdf_backend` and the crate root, so public paths do not change.
- Keep the workspace version in lockstep and publish in dependency order:
  `isis-report-core`, `isis-report-pdf`, then `isis-report-lib`. The `Release`
  workflow does this.

## Consequences

- The PDF backend can evolve independently and the `PdfRenderer` port is the
  only coupling point.
- Three crates must be published per release, in order; a mistake leaves a
  half-published version.
- `isis-report-pdf` keeps a dev-dependency on `isis-report-lib` for the
  cross-crate integration tests (Cargo permits dev-dependency cycles).
- The public surface is unchanged from the library user's point of view.
