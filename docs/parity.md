# Python to Rust parity audit

Reference: Python `tests/test_*.py` in
[`thepaneb/isis-report-lib`](https://github.com/thepaneb/isis-report-lib/tree/main/tests).

The Python suite has **29 test files / 452 test functions**. The Rust workspace
currently has **264 test entries**; the counts are not directly comparable
because several Python tests are parametrized or cover Python-only integrations,
while Rust groups related cases into larger tests.

Status legend:

- **Exact**: direct port with the same behavioral cases.
- **Covered**: behavior is exercised by one or more Rust tests, sometimes spread
  across modules.
- **Partial**: main paths are covered; Python-only or failure-path cases remain.
- **Distributed**: the Python file covers several subsystems; Rust tests are
  split by module.
- **N/A**: Python-specific behavior that does not apply to the Rust design.

## Matrix

| Python test file | Tests | Rust coverage | Status |
| --- | ---: | --- | --- |
| `test_api_docs.py` | 1 | rustdoc/docs.rs; `cargo doc -D warnings`, crate-level quickstart | N/A |
| `test_charts.py` | 8 | `charts::tests`, `charts::extra_tests` | Covered |
| `test_cli.py` | 37 | `cli::tests`, `cli::extra_tests`, `tests/cli_e2e.rs` | Covered |
| `test_crosstab.py` | 9 | `crosstab::tests`, `crosstab::extra_tests`, export/service tests | Covered |
| `test_demo.py` | 1 | `examples/quickstart`, README examples | N/A |
| `test_email.py` | 5 | `tests/regressions/email.rs` | Exact |
| `test_export.py` | 39 | `export::tests`, `export_edges`, parity XLSX tests, `expressiveness` | Covered |
| `test_expressiveness.py` | 8 | `tests/regressions/expressiveness.rs` | Exact |
| `test_footnotes.py` | 5 | `parity::footnotes`, `formatting`, `layout` | Covered |
| `test_formatting.py` | 32 | `formatting::tests`, `formatting::extra_tests`, locale matrix | Covered |
| `test_inputs.py` | 27 | `inputs::tests`, `inputs_edges`; pandas/DBAPI are N/A | Partial |
| `test_layout.py` | 27 | `layout::tests`, `layout_edges`, parity fixtures | Covered |
| `test_logging_utils.py` | 10 | `logging::tests` (`log_value` only) | Partial |
| `test_media.py` | 13 | `media::tests`, `media::extra_tests`, `regressions/media.rs` | Covered |
| `test_missing_data.py` | 5 | `parity::missing_data`, `layout_edges` | Covered |
| `test_pdf_backends.py` | 16 | `pdf_backend::tests`; Playwright/WeasyPrint stubs are N/A | Partial |
| `test_pdf_debug.py` | 13 | `pdf_backend::tests` (debug directory, size, artifacts) | Partial |
| `test_pdf_e2e.py` | 8 | ignored `pdf_backend` e2e tests, `api_aliases` PDF tests | Covered |
| `test_pdf_optional.py` | 3 | Cargo feature gating replaces optional imports | N/A |
| `test_pdf_options.py` | 6 | `pdf_backend::tests`, `service::tests` | Covered |
| `test_pdf_pool.py` | 19 | `pdf_backend::tests` (pool reuse, limits, idle, recovery) | Covered |
| `test_properties.py` | 5 | `tests/regressions/properties.rs` | Exact |
| `test_rtl.py` | 3 | `parity::rtl`, `rendering::tests` | Covered |
| `test_security.py` | 16 | `regressions/security.rs`, rendering/email/signing/CLI permission tests | Covered |
| `test_service.py` | 74 | `service::tests`, `service_edges`, `api_aliases`, PDF/payload/export tests | Distributed |
| `test_signing.py` | 31 | `signing::tests`, `signing_edges`, CLI sign/verify tests | Covered |
| `test_sparkline.py` | 5 | `charts`, `formatting`, `expressiveness` | Covered |
| `test_text_export.py` | 7 | `text::tests`, `regressions/text_export.rs`, async aliases | Covered |
| `test_toon.py` | 19 | `toon::tests`, `toon_edges`, full example | Covered |

## Remaining differences

These are the concrete differences found by the audit; they are intentional or
tracked for later work.

1. **Locale grouping (`pt-PT`, `es-ES`)** - Babel groups 4-digit numbers
   (`1 234,50`); ICU4X follows CLDR `minimumGroupingDigits=2` and prints
   `1234,50` until 5 digits. `pt-BR`/`en-US` remain exact. This is documented in
   [ADR 0003](adr/0003-locale-strategy.md) and locked by the new locale-matrix
   test.
2. **Python logger filter** - Python installs a logging filter that encodes
   values. Rust exposes the safe `log_value` helper, leaving logger installation
   to the application; the filter integration is N/A by design.
3. **PDF debug failure cleanup** - Rust covers directory validation, size
   limits, artifacts and profile cleanup. Some Python failure-path tests
   (context-close failure, trace-stop failure) are not ported one-to-one.
4. **CLI PDF flag forwarding** - `--header-template`, `--footer-template` and
   `--allowed-hosts` are covered at the PDF/service layer; the CLI forwarding is
   not exercised by a dedicated PDF CLI test.
5. **Pandas / arbitrary DB-API** - Python-only. Rust provides `from_rows`,
   Arrow, Polars, DuckDB and SQLite adapters instead.
6. **API reference test** - Python checks a Markdown API reference; Rust uses
   rustdoc and docs.rs, verified with `cargo doc -D warnings`.
7. **Crosstab integration** - Matrix/aggregation/validation are covered; the
   HTML/CSV/XLSX rendering paths are shared with the general export tests rather
   than crosstab-specific tests.
8. **PDF e2e platform** - The real Chrome e2e suite runs on Linux. Windows and
   macOS CI currently test the `cli` feature only; broader PDF platform coverage
   is a separate roadmap item.

## How to maintain this matrix

When adding or changing a Python test:

1. Add the corresponding Rust test in the closest module or `tests/regressions/`.
2. Update this table and the counts.
3. For intentional differences, update the ADR and add a test that locks the
   Rust behavior.
4. Keep `cargo test --workspace --all-features` and the coverage gate green.
