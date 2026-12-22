# Python to Rust parity audit

Reference: Python `tests/test_*.py` in
[`thepaneb/isis-report-lib`](https://github.com/thepaneb/isis-report-lib/tree/main/tests).

The Python suite has **38 test files / 743 test functions**. The Rust workspace
currently has **613 test entries** (including 11 doctests); the counts are not
directly comparable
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
| `test_accessibility.py` | 4 | `rendering::tests` (structure, heading levels, spanner headers, logo/chart labels and WCAG palette contrast) | Covered |
| `test_api_docs.py` | 1 | rustdoc/docs.rs; `cargo doc -D warnings`, crate-level quickstart | N/A |
| `test_artifacts.py` | 8 | `pdf_backend::tests` (artifact marking/wrapping of untagged page content and idempotence) | Covered |
| `test_charts.py` | 18 | `charts::tests`, `charts::extra_tests` | Covered |
| `test_cli.py` | 63 | `cli::tests`, `cli::extra_tests`, `tests/cli_e2e.rs` | Covered |
| `test_codes.py` | 3 | `codes::tests`, CLI `qr` and MCP `qr_code` tests (feature `barcode`) | Covered |
| `test_concurrency.py` | 1 | `tests/regressions/export_edges.rs` (CSV, reproducible XLSX and HTML agree across threads) | Covered |
| `test_crosstab.py` | 9 | `crosstab::tests`, `crosstab::extra_tests`, export/service tests | Covered |
| `test_demo.py` | 1 | `examples/quickstart`, README examples | N/A |
| `test_email.py` | 5 | `tests/regressions/email.rs` | Exact |
| `test_errors.py` | 7 | `error::tests` (constructors, kinds, fields) and service/CLI error paths; Python exception hierarchy and TypedDicts map to `ErrorKind` and option structs | Covered |
| `test_export.py` | 80 | `export::tests`, `export_edges`, parity XLSX tests, `expressiveness` | Covered |
| `test_expressiveness.py` | 8 | `tests/regressions/expressiveness.rs` | Exact |
| `test_footnotes.py` | 5 | `parity::footnotes`, `formatting`, `layout` | Covered |
| `test_formatting.py` | 50 | `formatting::tests`, `formatting::extra_tests`, locale matrix; `Formatter`/`formatter_for`, root `match_rule`/`sparkline_text` exports | Covered |
| `test_inputs.py` | 38 | `inputs::tests`, `inputs_edges`; `ExcelOptions` (sheet index, header row, limit, duplicate headers) and `XmlOptions` (coercion toggle, reader); pandas/DBAPI are N/A | Partial |
| `test_layout.py` | 40 | `layout::tests`, `layout_edges`, parity fixtures | Covered |
| `test_logging_utils.py` | 10 | `logging::tests` (`log_value` only) | Partial |
| `test_media.py` | 15 | `media::tests`, `media::extra_tests`, `regressions/media.rs` | Covered |
| `test_missing_data.py` | 5 | `parity::missing_data`, `layout_edges` | Covered |
| `test_pdf_backends.py` | 16 | `pdf_backend::tests` (backend resolution via `ISIS_REPORT_PDF_BACKEND`, fail-closed WeasyPrint shim validations, page/footer CSS and profile rejection); Python API Playwright/WeasyPrint stubs are N/A | Partial |
| `test_pdf_debug.py` | 13 | `pdf_backend::tests` (debug directory, size, artifacts, failure cleanup) | Covered |
| `test_pdf_e2e.py` | 15 | ignored `pdf_backend` e2e tests, `api_aliases` PDF tests | Covered |
| `test_pdf_optional.py` | 3 | Cargo feature gating replaces optional imports | N/A |
| `test_pdf_options.py` | 11 | `pdf_backend::tests`, `service::tests` | Covered |
| `test_pdf_metadata.py` | 77 | `pdf_backend::tests` (Info/XMP, PDF/A variants, encryption, font audit, signing) | Covered |
| `test_pdf_metadata_service.py` | 13 | `service::tests`, `pdf_backend::tests` | Covered |
| `test_pdf_pool.py` | 19 | `pdf_backend::tests` (pool reuse, limits, idle, recovery) | Covered |
| `test_properties.py` | 13 | `tests/regressions/properties.rs` | Exact |
| `test_report.py` | 8 | `report::tests` (builder, prepare-once exports, Markdown/JSON/JSONL exports, TOON/JSON/value, limits, PDF pipeline); Jupyter repr and context manager are Python-only | Covered |
| `test_rtl.py` | 3 | `parity::rtl`, `rendering::tests` | Covered |
| `test_security.py` | 18 | `regressions/security.rs`, rendering/email/signing/CLI permission tests | Covered |
| `test_service.py` | 96 | `service::tests`, `service_edges`, `api_aliases`, PDF/payload/export tests, component macros | Distributed |
| `test_signing.py` | 31 | `signing::tests`, `signing_edges`, CLI sign/verify tests | Covered |
| `test_sparkline.py` | 5 | `charts`, `formatting`, `expressiveness` | Covered |
| `test_text_export.py` | 7 | `text::tests`, `regressions/text_export.rs`, async aliases | Covered |
| `test_themes.py` | 5 | `themes::tests`, `rendering::tests` (HTML tokens and `accent_color`), `tests/regressions/export_edges.rs` (XLSX header brand fill) | Covered |
| `test_toon.py` | 19 | `toon::tests`, `toon_edges`, full example | Covered |

## Remaining differences

These are the concrete differences found by the audit; they are intentional or
tracked for later work.

1. **Python logger filter** - Python installs a logging filter that encodes
   values. Rust exposes the safe `log_value` helper, leaving logger installation
   to the application; the filter integration is N/A by design.
2. **Pandas / arbitrary DB-API** - Python-only. Rust provides `from_rows`,
   Arrow, Polars, DuckDB and SQLite adapters instead.
3. **API reference test** - Python checks a Markdown API reference; Rust uses
   rustdoc and docs.rs, verified with `cargo doc -D warnings`.

The Python suite grew to the current 38 files / 743 tests, covering PDF metadata and encrypted reading as well as HTML accessibility, PDF/UA artifacts, QR codes, pure-export concurrency, typed errors, the `Report` facade and report themes. The Rust suite now covers the same behaviour, including `audit_pdf_fonts_with_password` and `decrypt_pdf` for permission-only documents.

The crosstab HTML/CSV/XLSX path, the CLI PDF flag forwarding
(`--header-template`, `--footer-template`, `--allowed-hosts`, `--debug-dir`) and
the debug-artifact cleanup on render failure now have dedicated integration
tests. If trace finalization fails after a successful PDF, the PDF is still
returned and the failure is logged. The Chromium PDF e2e suite runs on Linux,
Windows and macOS.

The formatting matrix now covers 20 locales and matches Babel for numbers,
currency, percentages and dates, including the 4-digit grouping that CLDR
leaves ungrouped by default, the locale-specific currency symbols and
placement, and the Gregorian calendar (CLDR would use the Buddhist calendar
for `th-TH` and the Persian calendar for `fa-IR`).

The Rust suite is now at **613 entries**: the tests cover attachment limits and
encrypted reading, section validation, CLI error paths, formatting fallbacks,
payload defaults, signing failures, the post-2.0 exports and tools, and the new
chart kinds and themes.

## Differential fuzzing

`parity/differential.py --python-repo <checkout>` generates random payloads from
a seed, renders them with the Python reference and the Rust binary, and compares
HTML, CSV, plain text, Markdown, JSON and JSONL byte for byte (mismatches are
written to `target/differential/`). Thirty seeded cases across all six formats
are identical after the template alignment. The generator seeds one float into
each numeric aggregate column so both sides take the float path instead of
diverging on the Rust port's intentional exact `Decimal` aggregation.

Two differences are normalized because they come from the template engines, not
the templates: MiniJinja escapes `/` as `&#x2f;` and quotes as `&quot;`, while
Jinja2/markupsafe leaves `/` alone and uses `&#34;`. Both are valid HTML. Rows
that omit a layout key render as empty cells in both implementations, as locked
by `parity::missing_layout_key_renders_empty_like_python`.

## How to maintain this matrix

When adding or changing a Python test:

1. Add the corresponding Rust test in the closest module or `tests/regressions/`.
2. Update this table and run `python parity/update_parity_counts.py --python-repo <checkout> --check`
   to refresh the EN/PT counts and confirm every Python `tests/test_*.py` file has
   a matrix row.
3. For intentional differences, update the ADR and add a test that locks the
   Rust behavior.
4. Keep `cargo test --workspace --all-features` and the coverage gate green.

