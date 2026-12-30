# Roadmap

Updated after the `2.1.0` release.

## Current state

- `isis-report-core 2.1.0`, `isis-report-pdf 2.1.0` and `isis-report-lib 2.1.0` are published on crates.io (the library also on docs.rs).
- GitHub release `v2.0.0` includes the CycloneDX SBOM and the CLI binaries for
  Linux x86_64, macOS arm64 and Windows x86_64; the `Docker` workflow publishes
  the GHCR image on the same tag, and the `Docs` workflow publishes the mdBook
  site to GitHub Pages.
- `2.0.0` implements the [2.0 plan](plan-2.0.md): the crate root is the curated
  contract (only `cli`, `inputs`, `pades`, `pdf_backend`, `signing`, `wasm` and
  `python` remain public modules) and the `Error` variants carry
  `Detail { message, field }`. See the [2.0 upgrade guide](upgrade-2.0.md).
- `1.3.0` completes the PDF/A family (every veraPDF flavour: 1a, 1b, 2a, 2b,
  2u, 3a, 3b, 3u, 4, 4e, 4f), extends the locale matrix to 20, adds the mdBook
  documentation site, contribution templates and a PDF-reader fuzz target, and
  hardens PDF/A-1 against transparency.
- `0.2.1` is **yanked**: its docs.rs build failed because DuckDB downloads a
  prebuilt library at build time; `0.2.2`, `0.3.0`, `0.4.0`, `0.5.0`, `0.6.0`,
  `0.6.1`, `0.6.2`, `0.8.0`, `0.9.0`, `0.10.0`, `0.11.0`, `1.0.0`, `1.1.0`, `1.2.0`, `1.3.0` and `2.0.0` supersede it. The
  `0.7.0` work shipped as part of `0.8.0` and was not published separately.
- Trusted Publishing (OIDC) is active; the long-lived crates.io token secret
  has been removed.
- Default branch: `main`; releases are tag-driven (`vX.Y.Z`).
- **619 Rust test entries**, including **11 doctests**; the Python suite has
  **38 files / 743 tests** mapped in the [parity audit](parity.md).
- Line coverage: **95.87%** locally with `--include-ignored` (`pdf_backend` 91.17%, `structure.rs` 94.21%, `inspect.rs` 97.65%, `pool.rs` 91.10%, `render.rs` 88.79%, `weasyprint.rs` 96.27%, `pades.rs` 93.92%, `fulgur_backend.rs` 99.62%, `python.rs` 98.95%; the previous CI reference with the optional veraPDF tests was 96.20%); the CI gate is 90%.
- Rustdoc: `#![warn(missing_docs)]` with **zero missing docs** under default and
  all features; doctests cover the builder, service and input adapters.
- CI: 14 jobs covering fmt, clippy, semver, fuzz compilation, Linux/Windows/macOS
  tests, a wasm32 build, MSRV, cargo-deny, full Chromium PDF e2e on all three
  platforms, performance budgets, the feature matrix, coverage, and
  workflow/Dockerfile linting. A separate `Docker` workflow builds and pushes
  the GHCR image on tags.
- Distribution: crate, GHCR image, composite GitHub Action, demo, gallery and
  PT-BR quickstart.

## Now

- `2.0.0` shipped the curated surface and typed errors (see the
  [2.0 plan](plan-2.0.md) and [upgrade guide](upgrade-2.0.md)), with the CLI
  binaries attached to the GitHub release.
- Post-2.0 evolutions on `main`: `diff`, `structure`, `skill`, `chart` CLI/MCP,
  Markdown/JSON/JSONL exports and Markdown input, treemap/funnel/bullet/box
  plot charts, reproducible XLSX and the MCP export tools.
- PDF/UA-2 hardening on `main`: merged-cell tables with `ColSpan`/`RowSpan`,
  list-item `LBody` wrapping, caption ordering, ParentTree-backed structure
  destinations and an edge-case veraPDF corpus.
- PAdES B-T: `sign_pdf_pades_with_timestamp` embeds the RFC 3161
  `signatureTimeStampToken` unsigned attribute.
- `1.2.0` shipped the PDF/UA-2 corpus hardening (`LBody` under `LI`, fallback `Figure` alt text), a counting-writer quota check that avoids a full JSON buffer, large HTML/text and concurrent PDF budgets, and `audit_pdf_fonts_with_password` for encrypted documents.
- `1.1.0` shipped PDF/UA-2 behind `--pdf-ua-2` (PDF 2.0 namespace,
  structure-tree repairs, structure destinations), PDF/A-1b with CIDSet
  streams, encrypted-PDF inspection (`isis-report inspect`) and sign/verify on
  encrypted documents. veraPDF accepts `1b`, `ua2` and the PDF/A-4e + UA-2
  combination. PDF/UA-1 stays the default. The gallery covers the new modes and
  the attachment, security and conformance paths have performance budgets.
- `1.0.0` shipped the first stable release: no code changes since `0.11.0`, with the semver, support, MSRV, feature and deprecation policies now in effect.
- `0.11.0` shipped encrypted-PDF reading (`*_with_password`, `decrypt_pdf`,
  CLI `--password-env`), PDF/A-4 base/4e, the PDF/UA-2 spike, a PT-BR
  quickstart, a gallery, a demo, a Docker image, a GitHub Action, attachment
  performance budgets and a larger test suite.
- `0.10.0` shipped the public-contract freeze: `#[non_exhaustive]` on options
  and enums, support/stability/upgrade documentation and a 90% CI gate.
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
- Keep CI green and monitor the `2.0.0` release on crates.io/docs.rs.

## Next

- Collect feedback on `2.0` and plan the next minor.
- Keep hardening PDF/UA-2 against real customer documents.
- Keep total coverage above 95% and the gate at 90%.
- Refresh the parity matrix statuses when a Python test changes; the counts are
  refreshed by `parity/update_parity_counts.py` (enforced in CI).
- Keep the [release checklist](release.md) current after each release.

### Architecture

- The workspace is split into `isis-report-core` (value model, metadata,
  limits), `isis-report-pdf` (backends and conformance post-processing) and
  `isis-report-lib`; the three crates must be published in that order. See
  [ADR 0009](adr/0009-workspace-split.md).
- The 2.0 `*_field` migration is complete across production paths and examples;
  only the `error.rs` tests that exercise the legacy convenience constructors
  call them directly.

### Python parity

- Contribute the missing PDF/A, PDF/UA-2, attachment and encryption support
  upstream to fulgur instead of writing an own engine (the
  [spike](spike-pure-rust-html-pdf.md) compares the options); the WeasyPrint
  shim stays as the external fallback.

### Product and strategy

- Publish the wasm JS package (npm): the metadata and build script are ready in
  `playground/` (`package.json`, `build.sh`, `smoke.js`).

### Performance and determinism

- Close the fulgur conformance gap (board pack/RTL/long/media/notes pass veraPDF UA-1, and board pack passes PDF/A-2a/2b/3b and PDF/UA-2 after shared post-processing; fulgur's own UA validator is bypassed because it rejects valid optional headings; attachments and encryption use the shared post-processing) and adopt it as the official alternative backend.

### Documentation and community

- Keep the PT-BR translation current for new pages.

## Later or deferred

- **Python logger filter:** Python installs a logging filter; Rust exposes the
  safe `log_value` helper and leaves logger setup to the application (N/A).
- **Pandas / arbitrary DB-API:** Python-only; Rust provides `from_rows`, Arrow,
  Polars, DuckDB and SQLite adapters.
- **API reference test:** Python checks a Markdown reference; Rust uses rustdoc
  and docs.rs.
- **Browser matrix:** PDF is Chromium-only by design; Firefox/WebKit are out of
  scope.
- **Additional locales:** the 20-locale matrix matches Babel; other locales use
  ICU4X/CLDR and may differ in edge cases.

## Ongoing

- Weekly `cargo-fuzz` workflow.
- `cargo-semver-checks` against the latest published crate.
- `cargo-deny`, MSRV 1.89 and multi-platform test jobs.
- Coverage and performance budgets on every push/PR.

## Links

- [Documentation site](https://thepaneb.github.io/rust-isis-report-lib/book/)
- [Release checklist](release.md)
- [Support policy](support.md)
- [PDF conformance](pdf-conformance.md)
- [Performance](performance.md)
- [API stability](stability.md)
- [1.0 upgrade guide](upgrade-1.0.md)
- [Quickstart (PT-BR)](quickstart-pt-br.md)
- [Gallery](gallery.md)
- [Demo board pack](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/README.md)
- [PDF/UA-2 spike](spike-pdf-ua-2.md)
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
- [0.11.0 plan: encrypted reading, PDF/A-4 base/4e, docs and scale (shipped)](roadmap-0.11.0.md)
- [Feature-gated input adapters](feature-gated-inputs.md)
- [Parity audit](parity.md)
- [Python migration guide](migration-python.md)
- [Migration toolbox](migration-toolbox.md)
- [JasperReports migration](jasper-migration.md)
- [ADRs](adr/index.md)
- [Changelog](https://github.com/thepaneb/rust-isis-report-lib/blob/main/CHANGELOG.md)
