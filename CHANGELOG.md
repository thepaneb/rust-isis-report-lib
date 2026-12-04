# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.0] - 2026-12-04

### Added

- Reader-based input adapters: `from_json_reader`, `from_jsonl_reader`,
  `from_toon_reader` and `from_csv_reader_with_options`.
- `ReadOptions` with early `max_rows`/`max_bytes` checks while CSV, JSONL,
  JSON and TOON inputs are consumed.
- Writer-based exports: `write_csv`, `write_workbook`, `Report::write_csv`,
  `Report::write_text` and `Report::write_xlsx`. The existing `render_csv`,
  `export_csv`, `export_text` and `export_xlsx` APIs keep their signatures and
  delegate to the new writers.
- CLI streaming: `--input -` reads stdin (with an explicit `--input-format`) and
  `--output -` writes CSV, text or HTML to stdout. PDF/XLSX still require a file
  path.
- A 100k-row Criterion benchmark (`large`) for JSONL/CSV readers and
  CSV/text/XLSX writers, plus 100k-row CSV/XLSX budgets in `perf_check`.

### Fixed

- Chromium's launch timeout is now 60 seconds, reducing flaky PDF startup
  failures on slow CI runners.

## [0.2.2] - 2026-12-04

### Fixed

- docs.rs builds again by keeping `polars` and `duckdb` out of its feature set.
  `libduckdb-sys` downloads a prebuilt DuckDB library during the build, but the
  docs.rs sandbox has no network.
- The Polars and DuckDB input adapters are documented manually in
  `docs/feature-gated-inputs.md`, linked from the crate docs, README and
  migration guide.

## [0.2.1] - 2026-12-04

### Changed

- Enabled `polars` and `duckdb` in the docs.rs feature set. The build failed
  because `libduckdb-sys` downloads a prebuilt library at build time and docs.rs
  has no network; the metadata was reverted in `0.2.2`.
- CI checks `cargo doc` with the docs.rs feature set and `-D warnings`.
- No public API changes; documentation-only patch.

## [0.2.0] - 2026-12-03

### Added

- Typed `Report` builder (`ReportBuilder`, `Report`) with `RenderOptions`,
  `CsvOptions`, `TextOptions` and `XlsxOptions`. `build()` validates the payload
  once and `render_html`, `export_csv`, `export_text`, `render_text`,
  `export_xlsx` and `export_pdf`/`export_pdf_async` reuse the prepared report.
  The existing free functions and Python aliases are unchanged.
- `row()` and `section()` only append to array values; combining them with a
  non-array `data()`/`sections()` fails at `build()` instead of silently
  wrapping the value.
- Chainable `Meta` setters (`with_title`, `with_subtitle`, `with_company`,
  `with_locale`, `with_currency`, `with_direction`, ...) and
  `From<IndexMap<String, Value>> for Value`.
- `#![warn(missing_docs)]` is enabled and every public item is documented, with
  zero missing-doc warnings under default and all features.
- Doctests for the builder, `ReportService`/`prepare_report` and the JSON/CSV/
  rows input adapters.

### Changed

- No public item is deprecated in this release. Python-compatible aliases and
  convenience APIs remain available until `1.0`.

## [0.1.1] - 2026-12-03

### Added

- Expanded coverage for Arrow/Polars/DuckDB/SQLite inputs, payload validation
  and meta helpers, service section/PDF paths, PDF page/option/debug helpers and
  signing envelopes; total line coverage is about 91.9%.
- A persistent roadmap (`docs/roadmap.md`) and refreshed parity test counts.
- A Python-to-Rust parity audit (`docs/parity.md`) mapping all 29 Python test
  files and a 13-locale formatting matrix that matches Babel, including 4-digit
  grouping for `pt-PT`/`es-ES`.
- Crosstab HTML/CSV/XLSX integration tests and an end-to-end CLI test for PDF
  header/footer templates, allowed hosts and debug artifacts.
- PDF debug artifacts are removed when rendering fails, and trace-finalization
  errors no longer discard a successfully generated PDF.
- The full Chromium PDF e2e suite now runs on Windows and macOS in addition to
  the Linux job.
- `cargo-fuzz` targets for TOON parsing, payload preparation, layout building,
  HTML rendering and signature verification, with corpus seeds and a scheduled
  fuzz workflow.
- Criterion benchmarks for shaping, HTML rendering, CSV/XLSX export and TOON
  parsing, plus a Chromium PDF benchmark.
- CLI unit coverage for default output paths, all export formats, JSONL/TOON/CSV
  inputs, locale/BOM/delimiter flags and signing error paths.
- Runnable examples for quickstart, input adapters, XLSX and signing, plus a
  compiling crate-level quickstart and expanded migration/README guidance.
- A `perf_check` smoke gate with Python-compatible workload and budgets in CI,
  alongside the Criterion benchmarks.

### Fixed

- Make the `log` dependency optional and enable it only with the `pdf` feature,
  removing the unused-dependency warning from the published manifest.
- Use the workspace `homepage` in the public crate metadata.
- Match Babel's 4-digit grouping for `pt-PT` and `es-ES` while keeping the
  locale's CLDR separators and decimal digits.

### Changed

- GitHub release titles now match the tag exactly (`vX.Y.Z`), without a crate
  name prefix.
- The `Release` workflow now generates the CycloneDX SBOM, creates the GitHub
  release from the changelog entry and uploads the SBOM automatically.
- Release publishing supports crates.io Trusted Publishing through the
  `CRATES_IO_TRUSTED_PUBLISHING` repository variable, with the API token as a
  fallback.
- CI now runs `cargo-semver-checks` against the latest published crate.

## [0.1.0] - 2026-12-03

Initial Rust port of the Python `isis-report-lib`.

### Added

- `Value`/`pyops` Python-compatible value semantics, strict payload validation,
  TOON parser and operator quotas.
- Layout engine with hierarchical groups, detail tables, aggregates, filters,
  sorting, running balances, conditions, footnotes and summary sides.
- Formatting with ICU4X locales, Babel-compatible `pt-BR`/`en-US` currency
  symbols, cell rules, color scales, sparklines and data bars.
- HTML rendering with minijinja templates, CSS-variable resolution, email CSS
  inlining, RTL, media/logo/watermark and optional custom templates.
- CSV, plain text and native XLSX exports (charts, data bars, native dates,
  notes, print setup and cell styles).
- Chromium/CDP PDF backend with a reusable worker pool, JavaScript disabled,
  service-worker bypass, deny-by-default network allowlist, page options,
  header/footer, outline/tagged output and debug artifacts.
- Optional external WeasyPrint shim with fail-closed option validation.
- HMAC-SHA256 and Ed25519 PDF signatures, keyring verification and CLI tools.
- Input adapters for JSON/JSONL/CSV/TOON, Arrow `RecordBatch`, Polars, DuckDB
  and SQLite.
- `isis-report` CLI with generate/render/schema/keygen/sign/verify commands.
- Python-generated golden parity fixtures (HTML/CSV/text/XLSX) and a regression
  suite for security, media, email, inputs, signing, layout, exports and CLI.
- GitHub Actions CI: fmt, clippy, tests on Linux/Windows/macOS, MSRV 1.89,
  cargo-deny, Chromium PDF e2e and an 85% line coverage gate with PDF included.
- Documentation: README, ADRs, Python-to-Rust migration guide and release
  checklist.

[Unreleased]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.2.2...v0.3.0
[0.2.2]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/thepaneb/rust-isis-report-lib/releases/tag/v0.1.0

