# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [2.1.0] - 2026-12-23

### Added
- XML input (`xml` feature: `from_xml`, `from_xml_str`): records from the root's children, `@attribute` fields, DOCTYPE/entity rejection and the default size cap.
- Themes: `meta.theme` accepts a built-in name (`default`, `mono`, `forest`,
  `sunset`, `ocean`, `slate`, `midnight`) or a token object (brand color, strips, header contrast, font),
  applied through `normalize_theme`; partial token objects merge over the default tokens, and `meta.accent_color` still wins.
- XLSX header branding now follows `meta.theme` (`theme_tokens.brand_color`), falling back to `#0A2F46`, matching the Python workbook.
- `meta.style` is validated and normalized during payload preparation (`header`/`title`/`subtitle`/`summary` accept `#rgb`/`#rrggbb` colors and boolean `bold`/`italic`); XLSX workbooks apply it to header rows, title rows, subtitle rows and Summary data rows, with the header background falling back to the theme brand color.
- Reusable template components: the crate bundles `components.jinja` with the Python-compatible `cover`, `signature_block`, `disclaimer` and `kpi_grid` macros for custom templates (`template_dir`), with autoescaped values and locale-aware `fmt` formatting.
- Row-level style rules: `$row_rules` on a layout level match a row and apply `color`/`background`/`bold`/`italic` to the HTML table rows and the XLSX cells (`normalize_row_rules`, `match_row_rule`, `row_style`).
- Field `tooltip` (static text) and `tooltip_field` (another field's value) render as `title` attributes on the HTML detail cells.
- Field `spark_native`: sparkline columns are written as real Excel sparklines (with hidden helper columns) instead of block art.
- The `mcp` feature: `isis-report-mcp`, a stdio MCP server exposing `render_html`, `render_text`, `generate_csv`, `generate_markdown`, `generate_json`, `generate_jsonl`, `render_chart` and `payload_schema` (`handle`/`serve` are also usable in-process).
- Treemap, funnel and bullet charts (`kind: "treemap"`/`"funnel"`/`"bullet"`, `treemap_chart`/`funnel_chart`/`bullet_chart`): squarified inline-SVG tiles, stage trapezoids and measure bars with qualitative ranges and targets, with labels, values, tooltips and accessible names, extending the `chart` section beyond the reference's eleven kinds.
- Box plot charts (`kind: "boxplot"`/`"box"`, `box_plot_chart`): per-group medians, quartiles, whiskers and outliers as inline SVG, accepting flat series or lists of groups.
- Histogram charts (`kind: "histogram"`, `histogram_chart`): numeric bins (auto `ceil(sqrt(n))` or explicit `bins`), frequency bars with tooltips, axis bounds and accessible names as inline SVG.
- Reproducible XLSX output: `XlsxOptions::with_reproducible`, `build_workbook_with_options`/`write_workbook_with_options`, `generate_xlsx_with_options` (and `_from_toon`) and CLI `--reproducible` fix the document timestamps to 1970-01-01T00:00:00Z for byte-stable workbooks.
- XLSX option parity: `XlsxOptions` gains `excel_table` (Excel table wrapper with unique headers), `totals_formula` (`SUBTOTAL` formulas in total rows), `merge_title` (merged title/subtitle across columns) and `native_sparklines` (real Excel sparklines for every sparkline column), plus the matching `with_*` builders and CLI `--excel-table`/`--totals-formula`/`--merge-title`/`--native-sparklines`; normalized layout fields keep `aggregate`.
- Markdown input (`from_markdown`, `from_markdown_str`, `from_markdown_reader`/`from_markdown_reader_with_options`, and CLI `--input-format markdown` or `.md`/`.markdown` files): reads the nth GitHub-flavored table with trimmed cells, escaped pipes, duplicate/empty header handling and light type coercion.
- Markdown, JSON and JSON Lines dataset exports (`generate_markdown`, `generate_json`, `generate_jsonl` plus `render_markdown`/`render_json`/`render_jsonl`, and CLI `--format markdown|json|jsonl`), matching the reference outputs.
- `isis-report chart <spec.json>` renders any chart spec (from a file or stdin) to SVG (with `--output`), and the MCP server exposes a `render_chart` tool.
- `isis-report qr <value>` (alias `barcode`) generates a QR code as SVG with `--scale`, `--border`, `--dark`, `--light`, `--error` (`l`/`m`/`q`/`h`) and `--output` (`-` reads the value from stdin); the MCP server exposes `qr_code` when built with the `barcode` feature, and the `cli` feature now enables `barcode`.
- `isis-report structure <pdf>` dumps the PDF structure tree (roles, alt text, MCIDs) as text or JSON (`inspect_pdf_structure`/`structure_text`).
- `isis-report diff <left> <right>`: compares the rendered HTML, CSV, text, Markdown, JSON or JSONL of two payloads with a line-based unified diff (exit 0 when identical, 1 when different).
- `isis-report serve <input>`: a localhost HTML preview (re-rendered per request,
  with `--open` and a `--watch` auto-reload) and `isis-report init [directory]`,
  which scaffolds `payload.json`, `templates/report.jinja` and a README.
- `isis-report init --from <data.csv|data.parquet|data.xlsx>` infers `payload.json` from a real data file (title from the filename, flat layout with labels/format masks and up to `--sample-rows` rows, default 5); `--sheet` selects an Excel sheet and `--delimiter` the CSV delimiter. Parquet and Excel input require the `parquet`/`excel` features.
- Parquet output (`write_parquet`, `generate_parquet` and CLI `--format parquet`; feature `parquet`): writes one collected table (default first, selectable by key) with inferred Arrow columns.
- `agent_skill()` and `isis-report skill [--output FILE]` print the bundled agent skill (`SKILL.md`), embedded in the crate under `assets/skills/isis-report/SKILL.md`.
- Public `THEMES` (built-in theme names and token pairs) and `DEFAULT_LIMITS` constants, plus the `agenerate_many_with` Python-compatible alias.
- Field options `hide_if_missing` (omit header entries whose key is absent from the row, e.g. a column present only in some records) and `markdown` (render a safe Markdown subset — `**bold**`, `*italic*`, `` `code` `` — in HTML cells while CSV/XLSX/text stay plain), validated as booleans in `format_field`.
- Formatting parity: field option `rounding` (`half_even`, `half_up`, `half_down`, `up`, `down`, `ceiling`, `floor`) applies Babel-compatible rounding to numbers, percentages, currency and literal number patterns (which now use the locale's group/decimal separators); `decimal: true` forces exact `Decimal` aggregates and running balances (explicit `false` keeps floats), validated in `format_field`.
- Custom format masks: `register_mask(name, formatter)` (built-in names cannot be overridden; re-registering a custom name replaces it) and `available_masks()` expose custom `format_mask` handlers taking `(value, field)` for every output; Python entry-point plugins remain Python-only.
- `isis-report validate <input>` (with `--json`, input formats, delimiter and quota flags, plus `--template-dir`/`--template-name`) validates the payload and selected template and returns one consolidated JSON report with the payload summary, effective limits, template variables/unknown variables and errors; the MCP `validate_payload` tool accepts optional `template_name`, `template_dir`, `max_rows` and `max_bytes` arguments and returns the same report.
- MCP `diff_payloads` tool compares two JSON payloads in html/csv/text/markdown/json/jsonl and returns the unified diff or `identical`, reusing the CLI diff engine.
- Native XLSX charts now cover `area`, `scatter`, `radar` and `stacked` (stacked bar/column); series `color` applies to line/scatter/radar (line stroke) and bar/column/area/stacked (solid fill), `x_title`/`y_title` set axis titles, `width`/`height` size the chart, `style` selects an Excel style (1–48) and `legend: false` hides the legend.
- `parity/differential.py` also compares Markdown, JSON and JSONL outputs byte for byte with the Python reference (all six formats by default), and JSON Lines output now uses the reference's `", "`/`": "` separators.
- HTML template drift aligned with the Python reference (`.table-caption` styles and macro whitespace), so all six differential formats are byte-identical across 30 seeded cases.
- The MCP server exposes `export_xlsx` and `write_parquet` (base64-encoded binary outputs, listed when built with the `xlsx`/`parquet` features).
- MCP resources and prompts: `resources/list`/`resources/read` expose `isis-report://skill` (`SKILL.md`) and `isis-report://payload-schema`, `prompts/list`/`prompts/get` expose `render_report`, and `initialize` advertises the `resources` and `prompts` capabilities.
- WASM bindings and playground: `generateMarkdown`, `generateJson` and `generateJsonl` join the browser exports, with buttons in the playground page and coverage in the Node smoke test.
- PyO3 bindings: `isis_report_rs` adds `generate_markdown`, `generate_json`, `generate_jsonl` and `write_parquet(payload_json, table=None)` (Parquet bytes, `parquet` feature).
- Python parity for the `Report` facade and formatting helpers: `Report::export_markdown`, `export_json` and `export_jsonl` reuse the prepared report state; `Formatter`/`formatter_for` bind locale, currency and the `field.markdown` HTML subset like the Python helper; `match_rule` and `sparkline_text` are re-exported from the crate root.
- Excel input parity: `ExcelOptions`/`ExcelSheet` with `from_excel_with_options` and `from_excel_reader_with_options` support sheet selection by name or zero-based index, 1-based `header_row`, row `limit`, duplicate header suffixes (`Name (2)`) and blank header names (`column_N`), matching the Python workbook builder.
- XML input parity: `XmlOptions` with `from_xml_with_options`, `from_xml_str_with_options`, `from_xml_reader` and `from_xml_reader_with_options` add the `coerce` toggle and reader/file-like sources while keeping DOCTYPE/entity rejection and the payload size cap.
- PDF backend parity: `PdfOptions::resolve_backend`/`ISIS_REPORT_PDF_BACKEND` select a backend when none is set explicitly (invalid values fail closed), `with_weasyprint_footer_left` carries the localized service footer, the WeasyPrint shim rejects `prefer_css_page_size`, `print_background=false`, metadata/attachments/encryption and writes the shared page/footer CSS, and footer labels now cover es/fr/de/it/nl.
- Fulgur PDF/UA-1: the fulgur backend now applies the shared PDF/UA metadata/artifact post-processing and defers UA validation to that post-processing (fulgur's own validator rejected some valid report structures such as empty optional headings). The board pack, RTL, long table, media and notes cases render and pass veraPDF ua1.
- Fulgur PDF/A and PDF/UA-2: the fulgur backend now allows PDF/A and PDF/UA-2 profiles through the shared lopdf post-processing (board pack passed veraPDF 2a/2b/3b and ua2). UA-2 structure repair now also wraps `Span` elements directly under `Document`/`Div` in `P`, fixing a fulgur structure case; attachments and encryption remain fail-closed.
- PDF/UA-2 hardening: structure repairs group any non-`Lbl`/`LBody` list-item child (`P`, `L`, `Link`, ...) into a single `LBody`, pad table rows using `ColSpan`/`RowSpan` grid occupancy (including spanner headers), move mid-table `Caption` elements to the first child, compute text positions with the content-stream graphics/text matrices, and resolve structure destinations through the page `ParentTree` and outline `/SE` while converting outline `GoTo` actions. Added an edge-case veraPDF `ua2` corpus (merged cells, nested lists, captions, internal links) and a Chromium test that TOC links and outlines target heading elements.

### Changed
- Workspace split: the shared value model, `pyops`, logging, `Meta` and `Limits` moved to `isis-report-core`, and the PDF vocabulary, Chromium/fulgur/WeasyPrint backends, conformance post-processing and attachment helpers moved to `isis-report-pdf` (which depends only on the core crate). `isis-report-lib` depends on both and re-exports the same public paths; the three crates are published in dependency order by the `Release` workflow. See [ADR 0009](docs/adr/0009-workspace-split.md).
- Architecture refinement: the PDF backend capability matrix is now code (`PdfBackend::capabilities()` returning the public `PdfBackendCapabilities`) and a single request validator applies it to Chromium, fulgur and WeasyPrint; fulgur and Chromium share the same tagged/post-processing pipeline; the tabular projection (`Table`/`Column`/`SummaryRow`/`collect_tables`) moved to an internal `tabular` module so the service no longer depends on the export adapter, and the service was split into `prepare` and `validation` submodules. MCP dispatch is split into per-method handlers and the CLI shares one payload-loading helper. ADR-0008 records the layered model and the PDF conformance pipeline, with an architecture guardrail test.
- PAdES B-T timestamping: `sign_pdf_pades_with_timestamp` now computes the RFC 3161 message imprint over the PAdES signature value, requests a timestamp token and embeds it in the CMS `signatureTimeStampToken` (1.2.840.113549.1.9.16.2.14) unsigned attribute; `underskrift` 0.1 only creates the B-B signature and ignores its own `pades_level`/`tsa_url` options, so the wrapper performs that step itself while keeping `/ByteRange` unchanged. Invalid keys or TSA URLs fail closed with typed signature field errors, and the `pades-timestamp` feature enables `cms`/`der`/`x509-cert`.
- Error field hygiene: all remaining production and example `Error::payload`/`layout`/`option`/`template`/`pdf`/`signature` call sites now use the corresponding `*_field` constructors, so validation reports and programmatic errors carry the offending field for charts, QR codes, crosstabs, formatting, layout, payload validation, media, PAdES signing, MCP tools and CLI options. The legacy convenience constructors remain covered by the `error.rs` unit tests.
- Test coverage: added regression tests for PDF structure-tree links/destinations/tables/outlines/figures/text positions, PDF/UA-2 list/table/caption repairs and destination targeting, inspection encryption/deep-tree/text edges and pool worker shutdown/timeout/channel edges (PDF `structure.rs` 94.21%, `inspect.rs` 97.65%, `pool.rs` 91.10%, `render.rs` 88.79%, `weasyprint.rs` 96.27%, `pades.rs` 93.92%, `fulgur_backend.rs` 99.62%), PyO3 extension exports/error paths (`python.rs` 98.95%), the `isis-report-mcp` binary stdio/error paths, CLI dispatch and PDF option validation/init helpers (`cli.rs` 92.47%), PAdES PKCS#12 identity signing, CMS signature-timestamp rewriting, malformed CMS/ByteRange handling and timestamp option paths, WeasyPrint external-command success/failure/missing-output handling, debug directory validation and outbound host-list rejection cases, tests for API/TOON wrappers and diff fallbacks, Markdown/JSON/Parquet/XLSX exports, formatting wrappers and validation edges, layout ordering/aggregation/running-balance paths, Excel/XML/Arrow/Polars/DuckDB inputs, chart specs and error paths, PDF/A CIDSet helpers, MCP stdio/tool errors and CLI lint/chart/init/completions paths. Local line coverage with `--include-ignored` rose from 92.69% to 95.87% (without optional veraPDF binaries), and the workspace now records 611 Rust test entries.
- Performance and benchmarks: `perf_check` and the criterion `pipeline` benchmark now cover Markdown, JSON, JSON Lines, payload validation and QR generation, with 100k-row Markdown/JSON/JSONL budgets and tightened budgets for QR (0.25 s) and large JSON-family exports (10 s). Markdown and JSON-family renderers stream or borrow into preallocated/reused buffers, `Value` serializes directly, locale normalization and ICU decimal formatters are cached, custom-mask lookup skips locking when empty, and QR SVG generation writes into a preallocated buffer; outputs stay byte-identical to the Python reference.

### Documentation
- Refreshed the PDF/UA-2 and PDF/A-4e + PDF/UA-2 gallery assets with the hardened output (TOC links and outline targets now point to headings).
- Refreshed the EN/PT performance pages with the expanded `perf_check` workloads, tighter budgets, new local numbers and the renderer optimizations.
- Added a migration toolbox page (init, schema, validate, serve, lint, diff,
  chart, PDF inspection, MCP, GitHub Action and GHCR container) and a
  step-by-step JasperReports migration checklist in EN/PT; refreshed the
  GitHub Action defaults and docs for the 2.x CLI.
- Refreshed the Python parity audit matrix to 38 test files / 743 test functions
  (adding accessibility, artifacts, QR codes, concurrency, typed errors,
  `Report` and theme rows) and extended `parity/update_parity_counts.py` to keep
  the PT-BR parity/roadmap pages in sync and flag unlisted Python test files.
- Corrected stale output, chart and feature facts across the EN/PT comparison,
  ReportLab/WeasyPrint, JasperReports, feature-gated input and Python migration
  guides; the migration guide now covers the post-2.0 exports, CLI/MCP toolbox,
  options and known differences.
- Updated the bundled agent skill (`SKILL.md`) and its references with the new
  outputs, commands, MCP tools, options and documentation links.

## [2.0.0] - 2026-12-18

### Breaking changes
- Module paths are no longer public API: `api`, `charts`, `codes`, `crosstab`, `error`, `export`, `formatting`, `layout`, `logging`, `media`, `options`, `payload`, `pdf`, `pyops`, `rendering`, `report`, `service`, `text`, `toon` and `value` are `pub(crate)`; use the crate root re-exports. The public modules are `cli`, `inputs`, `pades`, `pdf_backend`, `signing`, `wasm` and `python`. See the [2.0 upgrade guide](https://thepaneb.github.io/rust-isis-report-lib/book/upgrade-2.0.html).
- `Error::{Payload, Layout, Option, Template, Pdf, Signature}` hold a `Detail { message, field }` instead of a `String`; `Display` output and the constructors are unchanged.
- Items only reachable through the hidden modules and unused were removed (`DEFAULT_LOCALE`, `field_cell_style`, ...).

### Added
- `Detail` and the `*_field` error constructors (`payload_field`, `layout_field`, `option_field`, `template_field`, `pdf_field`, `signature_field`), used by the validation paths.
- Root re-exports for the helpers formerly reached through hidden modules (`inline_css_document`, `color_scale_fill`, `scale_fill`, `color_domain`, `sanitize_html`, `sanitize_text`, `wrap_report_text`, `PREAMBLE`, `FOOTER`, `log_value`, `log_value_with_limit`, `MAX_LOG_FIELD`).

### Added
- A [cookbook](https://thepaneb.github.io/rust-isis-report-lib/book/cookbook.html)
  chapter with recipes (tabular totals, board pack, cross-tab, RTL, PDF/A and
  PDF/UA, Factur-X, streaming, Parquet/Excel, signing and CLI one-liners).
- The `pdf` module with the PDF vocabulary (`PdfOptions`, `PdfProfile`,
  `PdfMetadata`, `PdfError`, ...) and the `PdfRenderer` port. `pdf_backend`
  now implements the port with `ChromiumRenderer`, and the `generate_pdf*`
  entry points live in `api` as the composition root.
- `parity/public_api.py` locks the public surface in `parity/public-api.txt`
  (CI fails when it changes), and `docs/stability.md` documents the curated
  surface.
- A weekly advisory `Mutants` workflow runs `cargo-mutants` in six shards over
  the pure-domain modules (evaluated at ~36 s per mutant locally).
- `ErrorKind` and `Error::kind()` classify failures without matching message
  text, and the Arrow/Polars/DuckDB/SQLite/XLSX conversions keep the original
  error as `source()`.
- The `wasm` feature: `wasm-bindgen` bindings (`renderHtml`, `renderText`,
  `generateCsv`, `generateXlsx`, `payloadSchema`) for
  `wasm32-unknown-unknown`, with the `getrandom`/`chrono` glue configured and a
  `wasm32 check` CI job.
- A browser playground (`playground/`) that renders HTML, text, CSV and XLSX
  from a pasted payload through the wasm bindings, and the `rust_xlsxwriter`
  `wasm` feature so XLSX works on `wasm32-unknown-unknown`.
- Factur-X/ZUGFeRD hybrid PDFs: `FacturX` plus `PdfProfile::with_factur_x` (and
  CLI `--factur-x`/`--factur-x-level`) embed the CII XML in PDF/A-3b with the
  `/Data` relationship and the XMP extension schema.
- The `python` feature: `PyO3` bindings (`isis_report_rs`, an `abi3` module)
  for the browser-free exports, so the Python reference can opt into the Rust
  implementation.
- Parquet input (`parquet` feature: `from_parquet`) and Excel input (`excel`
  feature: `from_excel`, `from_excel_reader`) adapters.
- PAdES B-B signatures: the `pades` feature adds `sign_pdf_pades` (PKCS#12
  identity) and `sign_pdf_pades_with_key` (RSA DER key + certificate chain)
  through the `underskrift` crate; `pades-timestamp` adds
  `sign_pdf_pades_with_timestamp` (B-T with an RFC 3161 TSA).
- CLI `completions <shell>` (bash, zsh, fish, PowerShell, elvish) and `man`
  subcommands for shell integration.
- Per-column `width` in field definitions (a percentage or a CSS length such
  as `12ch`): HTML renders a `colgroup` and XLSX maps `ch` exactly and scales
  percentages over the computed width.
- Area, scatter, gauge, stacked bar, heatmap, radar and waterfall charts, so
  `chart` sections cover the reference's eleven kinds.
- Field `validation` specs (list of values or numeric range), exported as Excel
  data validation.
- Spanner column grouping: a field `spanner` label groups consecutive columns
  under a shared header (`scope="colgroup"`) in HTML.
- QR codes: the `barcode` feature adds `qr_code` (inline SVG with scale, quiet
  zone, colors and error-correction level), matching the reference helper.
- Interactive HTML mode: `RenderOptions::with_interactive` (and the CLI
  `--interactive`) enables the bundled table filter/sort script, which is now
  registered as a bundled template.
- Localized built-in labels (`formatting::localized_label`): the `bool` mask
  (`Sim`/`Não`, ...) and the XLSX summary/notes headers follow the payload
  locale (English fallback).
- `$page_break: "before" | "after"` on a layout level, which starts a new page
  before (except the first) or after (except the last) each group.
- `$title` on a detail list, rendered as the table's `<caption>`.
- A sanitized `html` section (`text::sanitize_html`) with the reference's tag/attribute allow-list: scripts,
  styles, iframes and event handlers are dropped, and the content is never
  logged.
- Exact aggregation: `sum`/`avg`/`min`/`max`/`median` and `running_balance` stay
  in `Decimal` when every input is `Int`/`UInt`/`Decimal`, and fall back to
  floating point only for `Float` inputs.
- Literal format patterns: a `format_mask` such as `#,##0.00`, `0.0%` or
  `MM/yy` now formats through a `DecimalFormat`/`SimpleDateFormat` subset
  (half-even rounding, grouping, prefix/suffix and a negative subpattern).
- Fake-worker unit tests for the PDF pool coordination (`pick` balancing,
  shutdown signalling and in-flight accounting); the
  [loom spike](spike-loom-pool.md) records why full model checking is not
  applied to the browser-backed pool.
- `isis-report lint <template>` (and `rendering::lint_template`) reports the
  variables a template reads and the ones the rendering context does not
  provide; `--input` binds the payload metadata.
- The `tracing` feature: spans on payload preparation, HTML rendering, PDF
  rendering and the PDF pool, next to the optional `log` support.
- `examples/pool_cold_start` measures the pool's first render (0.5-1.5 s
  including the Chromium launch) against warm renders (0.11-0.16 s),
  documented in the performance page.

### Changed
- The bundled templates are aligned with the Python reference (document title,
  colors, logo accessible name, table header scopes, chart accessible names,
  part styles and the interactive include); the golden fixtures were
  regenerated from the reference.
- `service` renders through the `PdfRenderer` port instead of calling
  `pdf_backend` directly, enforced by the architecture test.
- `pdf_backend` is split into submodules (`pool`, `render`, `metadata`,
  `structure`, `pdfa`, `inspect`, `weasyprint`) with no public API change; the
  architecture test now also covers nested module files.
- The `value <-> pyops` cycle is gone: the Python-semantics conversions
  (`as_f64`, `as_i64`, `py_str`, `py_repr`, `truthy`) are inherent `Value`
  methods defined in `pyops`, and the architecture test locks the direction.
- The CLI streams CSV and text output through `Report::write_csv`/`write_text`
  instead of materializing the whole export.

### Fixed
- The `Docs` workflow deploys again: GitHub Pages is enabled with the GitHub
  Actions source, so the mdBook site is published at
  https://thepaneb.github.io/rust-isis-report-lib/book/.

## [1.3.0] - 2026-12-13

### Added
- An mdBook documentation site built from `docs/` and deployed to GitHub
  Pages by `.github/workflows/docs.yml`.

- PDF/A-1a through `PdfAConformance::A1a` and CLI `--pdf-a 1a`: PDF 1.4 with
  CIDSet streams, tagged structure and Unicode mapping. veraPDF `1a` accepts
  the board pack and a simple report.
- PDF/A-2u and PDF/A-3u through `PdfAConformance::A2u`/`A3u` and CLI
  `--pdf-a 2u|3u`. Level U keeps the PDF/A metadata and output intent; Chromium's
  embedded fonts already carry ToUnicode mappings, so veraPDF `2u`/`3u` accept
  the output. PDF/A-3u allows embedded files; PDF/A-2u rejects them.
- PDF/A-2a and PDF/A-3a through `PdfAConformance::A2a`/`A3a` and CLI
  `--pdf-a 2a|3a`. Level A output is tagged, structure-aware and Unicode-mapped
  like PDF/UA, keeps the PDF/A metadata and output intent, and passes veraPDF
  `2a`/`3a`. PDF/A-3a allows embedded files; PDF/A-2a rejects them.

### Fixed
- PDF/A-1 output now rejects transparency (alpha, blend modes, soft masks,
  transparency groups) and JPEG 2000 images with an actionable error instead of
  writing a file that veraPDF rejects.

### Changed
- The formatting matrix grew from 13 to 20 locales and now matches Babel for
  numbers, currencies, percentages and dates, including `it-IT`, `pl-PL`,
  `de-AT` grouping, the currency symbol/placement of `nl-NL`, `fr-CA`, `es-MX`,
  `zh-TW`, `uk-UA`, `vi-VN`, `ar-SA` and `fa-IR`, and the Gregorian calendar
  (`th-TH`, `fa-IR`).

## [1.2.0] - 2026-12-12

### Fixed

- PDF/UA-2 structure repairs wrap list-item content in `LBody` and give every
  `Figure` an `/Alt` when Chromium omits it, so watermarks and nested figures
  no longer fail veraPDF `ua2`.

### Changed

- Quota byte checks serialize the payload into a counting writer instead of
  cloning it into a JSON value and allocating the full byte buffer, which
  lowers peak memory on large inputs.

### Added

- Large-payload HTML and text performance budgets, and a concurrent
  `generate_many` budget and benchmark for the PDF pool.
- `audit_pdf_fonts_with_password`, so font auditing works on encrypted PDFs.
- `verapdf_accepts_pdf_ua2_complex_corpus`, an ignored test that validates the
  board pack, an RTL report, a 300-row ledger, a media/watermark report and a
  footnoted report against veraPDF `ua2`.

### Changed

- `decrypt_pdf` returns unencrypted input unchanged instead of re-saving it.

## [1.1.0] - 2026-12-10

### Added

- PDF/UA-2 output through `PdfProfile::with_pdf_ua2(true)` and the CLI
  `--pdf-ua-2` flag: PDF 2.0, `pdfuaid:part=2`, `pdfuaid:rev=2024`, the PDF 2.0
  structure namespace, flattened `NonStruct` wrappers, repaired table content,
  padded table rows and structure destinations for outlines and links.
  PDF/UA-2 can be combined with PDF/A-4; PDF/UA-1 remains the default and
  cannot.
- `PdfProfile::is_pdf_ua()`.
- PDF/A-1b through `PdfAConformance::A1b` and CLI `--pdf-a 1b`: PDF 1.4 header,
  `pdfaid:part=1`, classic cross-reference table and CIDSet streams for subset
  fonts. veraPDF `1b` accepts both the simple report and the board pack.
- `PdfSecurityInfo` and `inspect_pdf_security` report the encryption version,
  revision, key length, metadata encryption and permission bits of an opened
  PDF; the CLI exposes them through `isis-report inspect <pdf> --password-env`.
- Signing and verifying an encrypted PDF is covered end to end (the seal lives
  outside the encrypted body).
- Performance budgets for attachment listing/extraction and for PDF/UA-2 and
  PDF/A-1b generation, plus a `security` criterion benchmark for encrypted
  reading and decryption.
- The gallery now includes PDF/UA-2, PDF/A-1b and PDF/A-4e + PDF/UA-2 outputs, all
  validated by their veraPDF profiles, plus an updated PT-BR quickstart.

### Changed

- Attachment file specifications always carry a `/Desc` entry (the explicit
  description or the file name), which PDF/UA-2 requires.

## [1.0.0] - 2026-12-09

First stable release. There are no code changes since `0.11.0`.

### Added

- The public API contract described in
  [docs/stability.md](docs/stability.md): semantic versioning, additive
  `#[non_exhaustive]` growth, the Rust 1.89 MSRV policy, feature-flag rules and
  a one-minor deprecation window.
- The support policy in [SUPPORT.md](SUPPORT.md) and
  [docs/support.md](docs/support.md): the latest two minors receive fixes.
- The [1.0 upgrade guide](docs/upgrade-1.0.md) for the `#[non_exhaustive]`
  migration from `0.9`.

### Changed

- The crate is `1.0`-stable: the JSON/TOON payload contract, layout semantics,
  exports, locales, validation, CLI commands and the PDF profile options are
  covered by the semver promise.
- The GitHub Action default version and the documentation examples now target
  `1.0`.

## [0.11.0] - 2026-12-09

### Added

- `list_pdf_attachments_with_password`, `extract_pdf_attachment_with_password`
  and `decrypt_pdf`, which read AES-encrypted PDFs with the user or owner
  password. The CLI reads the password from `--password-env` for
  `attachments list` and `attachments extract`.
- `PdfAConformance::A4` (base) and `A4e` (engineering). PDF/A-4 output uses a
  PDF 2.0 header, `pdfaid:part=4`, `pdfaid:rev=2020`, an optional
  `pdfaid:conformance` (`E`/`F`) and no legacy Info dictionary. Base `4`
  rejects attachments; `4e` and `4f` allow them; no PDF/A-4 level can be
  combined with PDF/UA-1.
- PT-BR quickstart, a gallery with committed CLI output, a runnable demo board
  pack, a `Dockerfile` with a GHCR workflow and a composite GitHub Action.
- A PDF/UA-2 spike ([spike-pdf-ua-2.md](docs/spike-pdf-ua-2.md)) with the
  empirical gap list from validating the current output against veraPDF `ua2`.
- Attachment listing/extraction performance budgets and a criterion benchmark.

### Changed

- Listing attachments never decompresses embedded data to report a size.
  `/Params /Size` is used when present, uncompressed streams report their
  content length, and compressed streams without `/Params /Size` report `0`;
  extraction still decodes with the 64 MiB limit.
- The test suite grew to **406 entries** (285 lib, 14 CLI e2e, 11 parity, 85
  regressions, 11 doctests). Total line coverage is **95.82%** when the optional
  veraPDF tests run locally (`pdf_backend` 95.15%, `cli` 95.50%) and **95.16%**
  without `VERAPDF` (`pdf_backend` 92.56%); the CI gate stays at 90%.
- The `verapdf_docker` example runs the optional veraPDF tests through the
  `verapdf/cli` Docker image when no local veraPDF is installed.

## [0.10.0] - 2026-12-07

`0.10.0` is the release candidate for `1.0.0`: it freezes the public contract
without changing behavior.

### Added

- `#[non_exhaustive]` on public option structs and enums, with new builders for
  `PdfOptions`, `Margins`, `Limits`, `SummaryRow`, `Footnote` and `ColorScale`.
- [SUPPORT.md](SUPPORT.md), [docs/support.md](docs/support.md),
  [docs/stability.md](docs/stability.md) and
  [docs/upgrade-1.0.md](docs/upgrade-1.0.md).
- A `Feature matrix` CI job that checks `--no-default-features`, each feature in
  isolation and `--all-features`.
- Edge-case tests for attachment limits and name trees, section validation, CLI
  errors, payload defaults, formatting fallbacks and signing failures.

### Changed

- Total line coverage is **95.10%** and the CI gate is **90%** (was 85%).
- The test suite grew to **403 entries** (283 lib, 13 CLI e2e, 11 parity, 85
  regressions, 11 doctests).
- The release checklist, roadmap, parity matrix and Python migration guide were
  refreshed for the 1.0 freeze.

### Fixed

- Signing a PDF whose `%%EOF` marker has no trailing newline now produces a
  signature that verifies; the signer normalizes the byte stream before hashing.

### Breaking (pre-1.0)

- External struct literals for non-exhaustive option structs no longer compile;
  use `Default` plus builders or field mutation. Exhaustive matches on public
  enums need a wildcard arm. See the [upgrade guide](docs/upgrade-1.0.md).

## [0.9.0] - 2026-12-07

### Added

- `PdfEncryption` and `PdfPermissions` with `PdfProfile::with_encryption` for
  AES-256 (V5/R6) encrypted PDFs, user/owner passwords, permission bits and
  optional metadata encryption.
- CLI `--user-password-env`, `--owner-password-env`, `--permissions` and
  `--no-encrypt-metadata`; passwords are read from environment variables, never
  from command-line flags.
- Encrypted output is written with a classic xref table so readers can decrypt
  it without object streams.

### Changed

- PDF/A and PDF/UA output reject encryption; PDF/A forbids it and PDF/UA-1
  encrypted output is not validated in this release.

### Fixed

- Updated `serde_json` to 1.0.157 for RUSTSEC-2026-0650.

## [0.8.0] - 2026-12-07

### Added

- PDF/A-4f through `PdfAConformance::A4f`: PDF 2.0 output with an embedded
  file requirement, `pdfaid:part=4`, `pdfaid:conformance=F`,
  `pdfaid:rev=2020` and no legacy Info dictionary. PDF/A-4f cannot be combined
  with PDF/UA-1.
- CLI `--pdf-a 4f`; attachment validation now accepts PDF/A-4f and rejects an
  empty attachment list for it.
- `list_pdf_attachments` and `extract_pdf_attachment` read embedded files from
  regular and PDF/A-3b PDFs, with nested name trees, `/AF`-only files and a
  fail-closed 64 MiB decompression limit.
- CLI `attachments list` (text or `--json`) and `attachments extract`
  (`--name`, `--output`, `-o -` for stdout).
- PDF/UA table-of-contents links stay clickable and receive real `/Contents`
  descriptions from the section titles; non-ASCII titles use UTF-16BE.

### Changed

- The PDF/UA table of contents uses paragraph links instead of `<ul><li>`
  because Chromium does not emit `LBody` for list items, which fails UA1.
  Non-PDF/UA markup keeps the list.

## [0.6.2] - 2026-12-06

### Changed

- Raised `pdf_backend` line coverage to 91.33% with unit tests for font
  auditing, attachment relationships, print options and catalog fallbacks;
  total line coverage is 92.59%.
- Refreshed the parity audit to 348 Rust test entries and removed an
  unreachable CSS length conversion branch. No public API changes.

## [0.6.1] - 2026-12-06

### Fixed

- PDF/A + PDF/UA output now declares the `pdfuaid` XMP extension schema, so
  veraPDF accepts the combined PDF/A-3b and PDF/UA profile.
- PDF/UA disables Chromium's generated page header/footer and wraps any
  remaining untagged content as artifacts, fixing
  `Content is neither marked as Artifact nor tagged as real content`.
- PDF/UA tags the fallback SVG logo as an image and gives chart SVGs an
  accessible `<title>`; the table of contents renders as text instead of
  link annotations that veraPDF rejects.

## [0.6.0] - 2026-12-06

### Added

- `PdfAttachment`/`PdfAttachmentRelationship` and
  `PdfProfile::with_attachment` for embedded files, including base64 serde and
  catalog `/Names/EmbeddedFiles`/`/AF` structure.
- PDF/A-3b attachment validation; PDF/A-2b rejects embedded files.
- CLI `--attach <path>` (repeatable) with basename and MIME inference.

## [0.5.0] - 2026-12-06

### Added

- PDF/A-2b and PDF/A-3b profiles through `PdfAConformance` and
  `PdfProfile::with_pdf_a`, including an embedded sRGB output intent, PDF 1.7
  versioning, trailer file IDs and `pdfaid` XMP metadata.
- CLI `--pdf-a <2b|3b>` for PDF output.
- An ignored veraPDF test for PDF/A-2b/3b; PDF/A and PDF/UA can be combined.

## [0.4.0] - 2026-12-06

### Added

- PDF metadata model: `author`/`subject`/`keywords` meta keys, `PdfMetadata`
  overrides, `PdfProfile` (PDF/UA + metadata) and builder/`Meta` helpers.
- PDF post-processing writes the Info dictionary and XMP metadata (title,
  author, subject, keywords, language, creator, producer and dates).
- PDF/UA profile emits tagged output with `/Lang`, `/MarkInfo`,
  `/ViewerPreferences` (`DisplayDocTitle`) and the `pdfuaid:part` XMP marker.
- `Report::export_pdf_with_profile*` and
  `ReportService::generate_pdf*_with_profile*` expose the profile; plain PDF
  exports apply payload metadata through a default profile.
- Accessible HTML semantics for PDF/UA rendering: report `<title>`, table
  `<caption>` and `scope="col"` headers; default HTML output stays
  Python-compatible.
- `PdfFontAudit`, `PdfFontInfo` and `audit_pdf_fonts` report embedded
  `FontFile`/`FontFile2`/`FontFile3` streams and missing fonts.
- CLI flags `--pdf-ua`, `--author`, `--subject` and `--keywords` for PDF output;
  `cli::parse_from`/`ParsedCli` expose the full parser without changing
  `GenerateArgs`.
- An ignored veraPDF validation test runs when `VERAPDF` points to the
  executable.

## [0.3.0] - 2026-12-04

### Added

- Incremental I/O for large reports: reader-based JSON/JSONL/TOON/CSV inputs,
  writer-based CSV/text/XLSX exports, and early `max_rows`/`max_bytes` limits.
- CLI streaming: `--input -` reads stdin and `--output -` writes CSV, text or
  HTML to stdout; PDF/XLSX still require a file path.
- 100k-row benchmarks and CI performance budgets for readers and CSV/XLSX
  writers.

### Changed

- No breaking API changes; this is an additive minor release. Existing exports
  and reader functions keep their signatures.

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

[Unreleased]: https://github.com/thepaneb/rust-isis-report-lib/compare/v1.3.0...HEAD
[1.3.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.11.0...v1.0.0
[0.11.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.6.2...v0.8.0
[0.6.2]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.2.2...v0.3.0
[0.2.2]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/thepaneb/rust-isis-report-lib/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/thepaneb/rust-isis-report-lib/releases/tag/v0.1.0

