# Roadmap

Updated after the `0.10.0` release.

## Current state

- `isis-report-lib 0.10.0` is published on crates.io and docs.rs.
- GitHub release `v0.10.0` includes the CycloneDX SBOM.
- `0.10.0` is the release candidate for `1.0.0`; the public API is frozen and
  the only break was the `#[non_exhaustive]` sweep.
- `isis-report-lib 0.9.0` remains available; `0.2.1` is **yanked**: its docs.rs
  build failed because DuckDB downloads a prebuilt library at build time;
  `0.2.2`, `0.3.0`, `0.4.0`, `0.5.0`, `0.6.0`, `0.6.1`, `0.6.2`, `0.8.0`,
  `0.9.0` and `0.10.0` supersede it. The `0.7.0` work shipped as part of
  `0.8.0` and was not published separately.
- Trusted Publishing (OIDC) is active; the long-lived crates.io token secret
  has been removed.
- Default branch: `main`; releases are tag-driven (`vX.Y.Z`).
- **403 Rust test entries**, including **11 doctests**; the Python suite has
  **29 files / 452 tests** mapped in the [parity audit](parity.md).
- Line coverage: **95.10%** with `--include-ignored` (`pdf_backend` above 92%,
  `pdf_attachments` above 95%); the CI gate is 90%.
- Rustdoc: `#![warn(missing_docs)]` with **zero missing docs** under default and
  all features; doctests cover the builder, service and input adapters.
- CI: 13 jobs covering fmt, clippy, semver, fuzz compilation, Linux/Windows/macOS
  tests, MSRV, cargo-deny, full Chromium PDF e2e on all three platforms,
  performance budgets, the feature matrix and coverage.

## Now

- `0.10.0` shipped the public-contract freeze: `#[non_exhaustive]` on options
  and enums, support/stability/upgrade documentation, a 95.10% coverage target
  and a 90% CI gate. It is the release candidate, not a feature release.
- `0.9.0` shipped AES-256 encryption with user/owner passwords and
  permissions, environment-based CLI passwords, and fail-closed PDF/A/PDF/UA
  conflicts.
- `0.8.0` shipped PDF/A-4f (PDF 2.0 + embedded files) and the `0.7.0` work:
  clickable PDF/UA table-of-contents links plus attachment listing/extraction
  in the API and CLI.
- `0.6.2` shipped the coverage and parity work: `pdf_backend` line coverage is
  91.33%, the total is 92.59%, and the parity audit lists 348 Rust test entries.
- `0.6.1` shipped the conformance fixes found in `0.6.0`: the `pdfuaid` XMP
  extension schema, Chromium header/footer suppression and artifact wrapping
  for PDF/UA, accessible logo/chart markup and a text-only PDF/UA table of
  contents.
- `0.6.0` shipped PDF attachments: `PdfAttachment`, PDF/A-3b embedded files,
  regular PDF attachments, CLI `--attach` and veraPDF 3b validation.
- `0.5.0` shipped PDF/A-2b/3b: ICC sRGB output intent, PDF 1.7 and trailer
  IDs, `pdfaid` XMP, CLI `--pdf-a` and optional veraPDF validation.
- `0.4.0` shipped corporate PDF: Info/XMP metadata, PDF/UA tagging,
  accessible PDF/UA rendering, `audit_pdf_fonts`, CLI metadata flags and an
  optional veraPDF test.
- `0.3.0` shipped incremental I/O: reader-based inputs with early limits,
  writer-based CSV/text/XLSX exports, CLI stdin/stdout and 100k-row benchmarks.
- Keep CI green and monitor the `0.10.0` release on crates.io/docs.rs.

## Next

- Collect feedback from the `0.10.0` release candidate.
- Publish `1.0.0` as a version bump with no code changes once the candidate is
  stable.
- Keep total coverage above 95% and the gate at 90% while the APIs settle.
- Refresh the parity matrix test counts and keep `docs/parity.md` current.
- Keep the [release checklist](release.md) current after each release.

## Later or deferred

- **Encrypted-PDF reading:** `list_pdf_attachments` and `extract_pdf_attachment`
  fail closed on encrypted input, including PDFs produced by this crate.
  Decryption with a password is a candidate for `1.1`.
- **PDF/A-4 base/4e and PDF/UA-2:** incremental after `4f`; PDF/A-1b is high
  risk because Chromium emits PDF 1.7 with transparency.
- **Python logger filter:** Python installs a logging filter; Rust exposes the
  safe `log_value` helper and leaves logger setup to the application (N/A).
- **Pandas / arbitrary DB-API:** Python-only; Rust provides `from_rows`, Arrow,
  Polars, DuckDB and SQLite adapters.
- **API reference test:** Python checks a Markdown reference; Rust uses rustdoc
  and docs.rs.
- **Browser matrix:** PDF is Chromium-only by design; Firefox/WebKit are out of
  scope.
- **Additional locales:** the 13-locale matrix matches Babel; locales outside it
  use ICU4X/CLDR and may differ in edge cases.

## Ongoing

- Weekly `cargo-fuzz` workflow.
- `cargo-semver-checks` against the latest published crate.
- `cargo-deny`, MSRV 1.89 and multi-platform test jobs.
- Coverage and performance budgets on every push/PR.

## Links

- [Release checklist](release.md)
- [Support policy](../SUPPORT.md)
- [API stability](stability.md)
- [1.0 upgrade guide](upgrade-1.0.md)
- [0.2.0 plan (shipped)](roadmap-0.2.md)
- [0.2.1 docs.rs attempt](roadmap-0.2.1.md)
- [0.2.2 docs.rs fix (shipped)](roadmap-0.2.2.md)
- [0.3.0 plan: incremental I/O and scale (shipped)](roadmap-0.3.0.md)
- [0.4.0 plan: corporate PDF (shipped)](roadmap-0.4.0.md)
- [0.5.0 plan: PDF/A-2b/3b (shipped)](roadmap-0.5.0.md)
- [0.6.0 plan: PDF attachments (shipped)](roadmap-0.6.0.md)
- [0.6.1 plan: PDF/A + PDF/UA conformance fixes (shipped)](roadmap-0.6.1.md)
- [0.7.0 plan: PDF/UA links and attachment reading (shipped with 0.8.0)](roadmap-0.7.0.md)
- [0.8.0 plan: PDF/A-4f (shipped)](roadmap-0.8.0.md)
- [0.9.0 plan: AES-256 encryption and permissions (shipped)](roadmap-0.9.0.md)
- [0.10.0 plan: 1.0 release candidate (shipped)](roadmap-0.10.0.md)
- [Feature-gated input adapters](feature-gated-inputs.md)
- [Parity audit](parity.md)
- [Python migration guide](migration-python.md)
- [ADRs](adr/README.md)
- [Changelog](../CHANGELOG.md)

