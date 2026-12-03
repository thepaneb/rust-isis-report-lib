# ADR 0007: Testing and Python parity

- Status: accepted
- Date: 2026-12-02

## Context

The Python library is the behavioral reference. Porting its tests one by one is
useful, but string equality is too strict for HTML whitespace and too weak for
XLSX/PDF. Tests must run on Linux, Windows and macOS, while Chromium is not
always available and the full Polars/DuckDB/Arrow stack is expensive to build.

## Decision

- Generate golden fixtures from the Python library into `parity/golden/`:
  payload, HTML, CSV and text for `simple`, `nested`, `sections`, `formatting`,
  `rtl`, `missing` and `footnotes`.
- Compare HTML after whitespace normalization; compare CSV/text exactly.
- For XLSX, parse the archive and compare cells/notes/styles/number formats
  semantically against openpyxl-generated expectations (values, bold/italic,
  fill, font color, top border, sheet names), plus freeze panes, autofilter,
  print titles, native charts and dates.
- For PDF, assert structure/text/page boxes with `lopdf` and artifact/debug
  behavior with real Chrome; keep these tests `#[ignore]` and run them in a
  dedicated CI job.
- Consolidate regression tests into `tests/regressions.rs` (one binary) plus
  `parity.rs` and `cli_e2e.rs` to keep link times bounded. Include property tests
  with `proptest` and CLI tests that spawn the real binary.
- Run `fmt`, `clippy -D warnings`, `cargo-deny`, MSRV 1.89, all-feature tests on
  Linux, `cli` tests on Windows/macOS, and PDF e2e with Chrome in CI.

## Consequences

- Failures point to a specific fixture/cell/PDF property instead of a giant
  byte diff.
- PDF tests remain optional locally but are mandatory in CI.
- The Python fixtures are the source of truth when behavior is ambiguous.
