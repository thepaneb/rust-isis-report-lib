# Migrating from the Python library

The Rust crate intentionally mirrors the Python API: the same payload contract,
layout semantics, exports, CLI commands and signature envelope. This guide maps
the common entry points and calls out the differences.

## Installation and features

```toml
[dependencies]
isis-report-lib = { version = "2", features = ["cli"] }
```

| Feature | Enables |
| --- | --- |
| `pdf` | Chromium/CDP PDF backend |
| `xlsx` | Native Excel workbook, charts and data bars |
| `parquet` | `from_parquet`, `generate_parquet` / `write_parquet` (also implies `arrow`) |
| `email` | CSS inlining for email-friendly HTML |
| `sign` | Ed25519 signatures (HMAC-SHA256 is always available) |
| `barcode` | `qr_code` SVG helper (CLI `qr`, MCP `qr_code`) |
| `arrow` | `from_arrow_batch` |
| `excel` | `from_excel` / `from_excel_reader` / `from_excel_with_options` |
| `xml` | `from_xml` / `from_xml_str` / `from_xml_reader` / `from_xml_with_options` |
| `polars` | `from_polars` |
| `duckdb` | `from_duckdb` / `from_duckdb_connection` |
| `sqlite` | `from_sqlite` / `from_sqlite_connection` |
| `schema` | Payload JSON Schema (default) |
| `mcp` | `isis-report-mcp` stdio MCP server |
| `python` | PyO3 extension module (`isis_report_rs`) |
| `weasyprint-cli` | Optional external `weasyprint` shim |
| `cli` | `isis-report` binary with PDF, XLSX, email, signing and QR support |

The Python extras map to features: `[xlsx]` -> `xlsx`, `[email]` -> `email`,
`[sign]` -> `sign`, `[arrow]` -> `arrow`, etc.

## Typed builder

The `Report` builder is the recommended Rust entry point: it validates the
payload in `build()` and reuses the prepared dataset, layout and metadata for
every export.

```rust
use isis_report_lib::{CsvOptions, RenderOptions, Report};
use serde_json::json;

let report = Report::builder()
    .title("Sales")
    .locale("en-US")
    .layout(json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency"}
    }))
    .data(json!([{"product": "Pen", "total": 12.5}]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
# Ok::<(), isis_report_lib::Error>(())
```

`Report::from_toon`, `Report::from_json`, `Report::from_value` and
`Report::from_rows` cover payloads you already have. `row()` and `section()`
append only to array values; mixing them with a non-array `data()`/`sections()`
fails in `build()`. `TextOptions` controls text sanitization, and every options
struct can tighten operator limits. `Report` also exports Markdown, JSON and
JSON Lines (`export_markdown`, `export_json`, `export_jsonl`) from the same
prepared state. The free functions below remain available and unchanged.

## Entry points

Python and Rust share names, except that Rust returns `Result<T, Error>` instead
of raising exceptions:

| Python | Rust |
| --- | --- |
| `render_html(payload)` | `render_html(&payload, None, "tabular.jinja", false, None)?` |
| `render_text(payload)` | `render_text(&payload, true, None)?` |
| `generate_csv(payload)` | `generate_csv(&payload, ',', false, None)?` |
| `generate_markdown(payload)` | `generate_markdown(&payload, None)?` |
| `generate_json(payload)` | `generate_json(&payload, None)?` |
| `generate_jsonl(payload)` | `generate_jsonl(&payload, None)?` |
| `generate_xlsx(payload)` | `generate_xlsx(&payload, None)?` |
| `generate_pdf(payload)` | `generate_pdf(&payload, None)?` |
| `write_parquet(payload, stream)` | `generate_parquet(&payload, None, None)?` / `write_parquet(&payload, None, writer, None)?` |
| `agenerate_csv(payload)` | `agenerate_csv(...)` (alias, sync in Rust) |
| `render_html_from_toon(text)` | `render_html_from_toon(text, ...) ?` |
| `prepare_report(payload)` | `prepare_report(&payload, None)?` |
| `collect_tables(dataset, layout)` | `collect_tables(&dataset, &layout, meta)` |

`Value` is the Rust payload type. Build it from JSON with
`Value::from_json(serde_json::json!({...}))` or parse a TOON document with
`parse_toon(text)`. Both `render_html` and `generate_*` validate the payload
envelope, so unknown keys and mistyped values fail closed before rendering.

### Additional exports, options and toolbox

The post-2.0 additions round out the Python exports and add a local toolbox;
the [migration toolbox](migration-toolbox.md) indexes every command with the
GitHub Action and MCP setup. The highlights:

- **Exports:** `generate_markdown`, `generate_json`, `generate_jsonl` and
  `generate_parquet` (`write_parquet`; feature `parquet`) match the Python
  Markdown, JSON, JSON Lines and Parquet outputs. The CLI exposes them as
  `--format markdown|json|jsonl|parquet` and reads Markdown tables with
  `--input-format markdown` (or a `.md`/`.markdown` path).
- **Preview and validation:** `isis-report serve <input> [--open] [--watch]`
  re-renders HTML locally, `isis-report init [dir]` scaffolds a starter project,
  `isis-report init [dir] --from data.csv` infers a payload skeleton (also
  `.parquet`/`.xlsx` when the `parquet`/`excel` features are enabled),
  `isis-report schema` prints the payload JSON Schema, `isis-report validate <input> [--json] [--template-dir DIR --template-name NAME]`
  validates the payload and selected template into one consolidated JSON report
  (payload summary, effective limits, template variables/unknown variables and
  errors), and `isis-report lint <template> --input <payload>` checks a template
  against the rendering context.
- **Comparison and inspection:** `isis-report diff <left> <right> [--format html|csv|text|markdown|json|jsonl]`
  prints a unified diff of two payloads, `isis-report chart <spec.json>` renders
  any chart spec to SVG, `isis-report structure <pdf> [--json]` dumps a PDF
  structure tree, and `isis-report skill [--output FILE]` prints the bundled
  agent skill.
- **MCP:** the `mcp` feature builds `isis-report-mcp`, exposing `render_html`,
  `render_text`, `generate_csv`, `generate_markdown`, `generate_json`,
  `generate_jsonl`, `render_chart`, `diff_payloads`, `validate_payload`,
  `export_xlsx`, `write_parquet` and `qr_code` (with `barcode`), plus the
  `isis-report://skill` and `isis-report://payload-schema` resources.
- **QR codes:** `qr_code()` renders an SVG QR code with `scale`, `border`,
  `dark`, `light` and `error` (`l`/`m`/`q`/`h`); the CLI exposes
  `isis-report qr <value>` (alias `barcode`) and the MCP server exposes
  `qr_code` when built with the `barcode` feature.
- **Formatting and layout extras:** field options `hide_if_missing`, `markdown`,
  `rounding` and `decimal` behave as in Python. `meta.theme` accepts the seven
  built-in names (`default`, `mono`, `forest`, `sunset`, `ocean`, `slate`,
  `midnight`) or a partial token object merged over the defaults, with
  `meta.accent_color` still winning. Theme tokens apply to HTML and the XLSX
  header brand fill. `meta.style` supports `header`, `title`, `subtitle` and
  `summary` with `color`, `background`, `bold` and `italic` in HTML and XLSX
  (validated and normalized; the header background defaults to the theme brand
  color).
- **XLSX options:** `XlsxOptions` adds `reproducible`, `excel_table`,
  `totals_formula`, `merge_title` and `native_sparklines` (CLI flags
  `--reproducible`, `--excel-table`, `--totals-formula`, `--merge-title`,
  `--native-sparklines`), and native charts honor `area`, `scatter`, `radar` and
  `stacked` kinds plus `x_title`, `y_title`, `width`, `height`, `style` and
  `legend`.

### Async

```rust
let pdf = isis_report_lib::generate_pdf_async(&payload, None).await?;
let many = isis_report_lib::agenerate_many(&payloads, 4, None).await?;
```

The synchronous `generate_pdf` / `generate_many` APIs are safe to call inside a
Tokio runtime; they dispatch PDF work to dedicated pool threads. Use
`generate_pdf_async` when you already have an async runtime and want to avoid
the extra thread.

### PDF options

Python `meta.page`, `pdf_options` and Playwright arguments map to `PdfOptions`:

```rust
use isis_report_lib::{generate_pdf_with, PdfOptions};

let options = PdfOptions::default()
    .with_format(isis_report_lib::PageFormat::Letter)
    .with_landscape(true)
    .with_margin(isis_report_lib::Margins::default().with_top("0.5in"))
    .with_display_header_footer(false);
let pdf = generate_pdf_with(&payload, &options, None, "tabular.jinja", None)?;
```

- Chromium is pooled per process: consecutive PDFs reuse browsers.
- `ISIS_REPORT_PDF_WORKERS` (1-8) and `ISIS_REPORT_PDF_IDLE_SECS` (default 300,
  `0` disables) tune the pool.
- `pdf_pool_stats()` reports workers, in-flight jobs, launches, renders and idle
  closes.
- Call `shutdown_pdf_pool()` when a long-lived process exits; the CLI does it
  automatically.
- `debug_dir` writes `report.html`, `report.png` and `trace.json`.
- `allowed_hosts` is deny-by-default; external HTTP(S) is blocked unless listed.
- WeasyPrint is an optional external shim (`weasyprint-cli`); select it
  explicitly with `PdfOptions::with_backend(PdfBackend::ExternalWeasyPrint)` or
  `ISIS_REPORT_PDF_BACKEND=weasyprint` (an explicit backend wins; an invalid
  value fails closed). It rejects RTL, `allowed_hosts`, `debug_dir`, page
  ranges/scale/timeout, header/footer templates, `prefer_css_page_size`,
  `print_background=false`, PDF/A, PDF/UA, metadata overrides, attachments,
  encryption and external resources, and writes the shared footer CSS with the
  localized footer label.

### Document metadata and PDF/UA

Payload metadata maps to the PDF Info dictionary and XMP:

- `meta.title`
- `meta.author`, falling back to `meta.company`
- `meta.subject`, falling back to `meta.sub_title`
- `meta.keywords`
- `meta.locale` as the document language

Override any field and opt into PDF/UA tagging with `PdfProfile`:

```rust
use isis_report_lib::{PdfMetadata, PdfProfile};

let profile = PdfProfile::new()
    .with_pdf_ua(true)
    .with_metadata(
        PdfMetadata::new()
            .with_author("ACME")
            .with_keywords("finance, quarterly"),
    );
let pdf = report.export_pdf_with_profile(&render, &options, &profile)?;
```

The profile writes `/Lang`, `/MarkInfo`, `/ViewerPreferences`
(`DisplayDocTitle`), XMP metadata and the `pdfuaid:part` marker, and renders
the HTML with accessible table captions, `scope="col"` headers, chart titles and
an image-tagged logo. Table-of-contents links stay clickable and receive real
`/Contents` descriptions from the section titles. Chromium's generated page
header/footer is disabled in PDF/UA mode, so page content is tagged or marked as
an artifact. It does not claim PDF/UA certification; run veraPDF when the tool
is available. Plain `render_html` keeps the Python-compatible markup.

`with_pdf_ua2(true)` selects PDF/UA-2 instead of PDF/UA-1. It writes
`pdfuaid:part=2` and `rev=2024`, upgrades the PDF to 2.0, and repairs the
structure tree (namespace, grouping wrappers, table rows and structure
destinations) until veraPDF `ua2` accepts it. It can be combined with PDF/A-4;
PDF/UA-1 cannot.

`audit_pdf_fonts(&pdf)?` reports each font and whether it embeds a
`FontFile`/`FontFile2`/`FontFile3` stream. The default templates embed their
fonts. Custom fonts must be supplied as data URIs so Chromium can embed them.

The same options are available from the CLI (PDF output only):

```console
isis-report generate report.json -o report.pdf \
  --pdf-ua --author "ACME" --subject "Quarterly results" \
  --keywords "finance,quarterly"
```

Validate with veraPDF when installed:

```console
VERAPDF=/path/to/verapdf cargo test -p isis-report-lib --features pdf \
  verapdf_accepts_pdf_ua_output -- --ignored --test-threads=1
```

### PDF/A

PDF/A-1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e and 4f use the same
profile:

```rust
use isis_report_lib::{PdfAConformance, PdfProfile};

let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A2b)
    .with_pdf_ua(true);
let pdf = report.export_pdf_with_profile(&render, &options, &profile)?;
```

The output carries an sRGB output intent from the bundled `sRGB2014.icc` and
`pdfaid` XMP metadata. PDF/A-1b uses PDF 1.4 and adds CIDSet streams for
subset fonts; PDF/A-2a/2b/2u/3a/3b/3u use PDF 1.7; PDF/A-4, 4e and 4f use PDF 2.0
and write `pdfaid:rev=2020`. PDF/A-4f requires at least one embedded file.
PDF/A-3a, PDF/A-3b, PDF/A-4e and PDF/A-4f support embedded files through
`PdfAttachment`; PDF/A-1a, PDF/A-1b, PDF/A-2a, PDF/A-2b, PDF/A-2u and PDF/A-4 base reject them. PDF/A-2a/2b/2u/3a/3b/3u can be
combined with PDF/UA-1; PDF/A-4 can be combined with PDF/UA-2 because both are
PDF 2.0. PDF/A-4 omits the legacy Info dictionary.
Run `verapdf_accepts_pdfa_output` with `VERAPDF` set to validate the flavours.

CLI:

```console
isis-report generate report.json -o report.pdf --pdf-a 2b
isis-report generate report.json -o report.pdf --pdf-a 4f --attach data.csv
```

Validate PDF/A locally:

```console
VERAPDF=/path/to/verapdf cargo test -p isis-report-lib --features pdf \
  verapdf_accepts_pdfa_output -- --ignored --test-threads=1

docker run --rm -v "$PWD/target:/data" verapdf/cli \
  --flavour 2b --format text /data/report.pdf
```

### Attachments

`PdfAttachment` embeds files in PDF/A-3b, PDF/A-4f or regular PDFs:

```rust
use isis_report_lib::{PdfAConformance, PdfAttachment, PdfProfile};

let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
    .with_description("Source data");
let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A3b)
    .with_attachment(attachment);
```

PDF/A-2b rejects attachments. The CLI reads the file, uses the basename as the
attachment name and infers the MIME type from the extension:

```console
isis-report generate report.json -o report.pdf --pdf-a 3b \
  --attach data.csv --attach notes.txt
```

Existing PDFs can be inspected or extracted:

```rust
use isis_report_lib::{extract_pdf_attachment, list_pdf_attachments};

let pdf = std::fs::read("report.pdf")?;
let attachments = list_pdf_attachments(&pdf)?;
let data = extract_pdf_attachment(&pdf, "data.csv")?;
```

```console
isis-report attachments list report.pdf
isis-report attachments extract report.pdf --name data.csv -o data.csv
```

The reader prefers `/UF` names, supports nested name trees and `/AF`-only
files, and fails closed on encrypted, malformed or oversized input.

Encrypted PDFs are read with a password through the `*_with_password`
functions, or decrypted first:

```rust,no_run
# use isis_report_lib::{decrypt_pdf, extract_pdf_attachment_with_password, list_pdf_attachments_with_password};
# let pdf = b"%PDF-1.7\n%%EOF\n";
let attachments = list_pdf_attachments_with_password(&pdf, Some("secret"))?;
let data = extract_pdf_attachment_with_password(&pdf, "data.csv", Some("secret"))?;
let plain = decrypt_pdf(&pdf, "secret")?;
# Ok::<(), isis_report_lib::Error>(())
```

The CLI reads the password from an environment variable, never from a
command-line argument:

```console
isis-report attachments list report.pdf --password-env PDF_PASSWORD
isis-report attachments extract report.pdf --name data.csv --password-env PDF_PASSWORD
```

### Encryption

Regular PDFs can use AES-256 encryption with user/owner passwords and
permissions:

```rust
use isis_report_lib::{PdfEncryption, PdfPermissions, PdfProfile};

let encryption = PdfEncryption::new("user-password", "owner-password")
    .with_permissions(PdfPermissions::all().with_copy(false));
let profile = PdfProfile::new().with_encryption(encryption);
```

The default permissions allow everything; `PdfPermissions::none()` plus the
`with_*` builders creates a restricted set. XMP metadata is encrypted by
default; use `with_encrypt_metadata(false)` to leave it readable. PDF/A and
PDF/UA output reject encryption.

The CLI reads passwords from environment variables:

```console
export USER_PW="user-password"
export OWNER_PW="owner-password"
isis-report generate report.json -o report.pdf \
  --user-password-env USER_PW --owner-password-env OWNER_PW \
  --permissions print,copy --no-encrypt-metadata
```

Existing encrypted PDFs can be read, inspected and decrypted:

```rust,no_run
# use isis_report_lib::{decrypt_pdf, inspect_pdf_security};
# let pdf = b"%PDF-1.7\n%%EOF\n";
let info = inspect_pdf_security(&pdf, Some("user-password"))?;
let plain = decrypt_pdf(&pdf, "user-password")?;
# let _ = (info, plain);
# Ok::<(), isis_report_lib::Error>(())
```

The signature seal is appended after the PDF body, so `sign_pdf`/`verify_pdf`
and the `sign`/`verify` CLI commands work on encrypted documents without the
password.

```console
isis-report inspect report.pdf --password-env PDF_PASSWORD
isis-report inspect report.pdf --password-env PDF_PASSWORD --json
```

## Using the Rust implementation from Python

The crate also builds as a Python extension (the `python` feature, an `abi3`
module for Python 3.11+) named `isis_report_rs`:

| Python | Rust |
| --- | --- |
| `isis_report_rs.render_html(payload_json)` | `render_html` |
| `isis_report_rs.render_text(payload_json)` | `render_text` |
| `isis_report_rs.generate_csv(payload_json, delimiter=",", bom=False)` | `generate_csv` |
| `isis_report_rs.generate_markdown(payload_json)` | `generate_markdown` |
| `isis_report_rs.generate_json(payload_json)` | `generate_json` |
| `isis_report_rs.generate_jsonl(payload_json)` | `generate_jsonl` |
| `isis_report_rs.generate_xlsx(payload_json)` | `generate_xlsx` (needs the `xlsx` feature) |
| `isis_report_rs.write_parquet(payload_json, table=None)` | `generate_parquet` bytes (needs the `parquet` feature) |
| `isis_report_rs.payload_schema()` | `payload_schema` |

Arguments are JSON strings and errors raise `ValueError`. Build it with
`maturin develop --features python` and `PYO3_BUILD_EXTENSION_MODULE=1` (or name
the built library `isis_report_rs.pyd`/`isis_report_rs.so`). The PDF backend is
not exposed.

## Inputs

| Python | Rust |
| --- | --- |
| `from_json(path)` | `from_json(path, meta, layout)` |
| `from_json(handle)` | `from_json_str(text, meta, layout)` |
| `from_csv(path)` | `from_csv(path, meta, layout, delimiter)` |
| `from_csv(handle)` | `from_csv_reader(reader, meta, layout, delimiter)` |
| `from_jsonl(path)` | `from_jsonl(path, meta, layout)` |
| `from_markdown(path)` | `from_markdown(path, meta, layout, table, coerce)` / `from_markdown_str(text, meta, layout, table, coerce)` |
| `from_parquet(path)` | `from_parquet(path, meta, layout)` (needs the `parquet` feature) |
| `from_excel(path, sheet, header_row, limit)` | `from_excel(path, sheet, meta, layout)` / `from_excel_with_options(path, ExcelOptions, meta, layout)` (needs the `excel` feature) |
| `from_xml(path, record_tag, coerce)` | `from_xml(path, meta, layout, record_tag)` / `from_xml_with_options(path, meta, layout, XmlOptions)` (needs the `xml` feature) |
| `from_dataframe(df)` | not provided (pandas is Python-only) |
| `from_polars(df)` / `from_arrow(t)` | `from_polars(df)` / `from_arrow_batch(&[RecordBatch])` |
| `from_duckdb(conn, sql)` | `from_duckdb(conn, sql)` / `from_duckdb_connection(...)` |
| `from_dbapi(conn, sql)` | `from_sqlite(conn, sql)` / `from_sqlite_connection(...)` |

`from_rows(columns, rows, meta, layout)` is the portable escape hatch for any
other database adapter. Dates and decimals from columnar/database inputs stay
native; JSON/TOON dates stay strings.

`from_polars`, `from_duckdb*`, `from_parquet`, `from_excel` and `from_xml` are
feature-gated and intentionally not built on docs.rs. See
[feature-gated input adapters](feature-gated-inputs.md) for signatures, examples
and the docs.rs limitation.

## Signing

```rust
use isis_report_lib::{generate_hmac_key, sign_pdf, verify_pdf, KeyMaterial, SignatureAlg};

let key = generate_hmac_key(32)?;
let signed = sign_pdf(&pdf, &key, SignatureAlg::HmacSha256, Some("key-1"), None)?;
let info = verify_pdf(&signed, KeyMaterial::Single(&key), SignatureAlg::HmacSha256);
assert!(info.valid);
```

Ed25519 is available with the `sign` feature. Verification never panics on
malformed input; inspect `SignatureInfo::valid` and `reason`.

## CLI

The binary is named `isis-report` and keeps the Python commands:

```console
cargo install isis-report-lib --features cli
isis-report generate report.json -o report.pdf
isis-report generate report.json --format xlsx -o report.xlsx
isis-report generate report.json --format csv --bom
isis-report generate report.json --format markdown -o report.md
isis-report generate report.json --format json -o report-data.json
isis-report render report.toon --format html -o report.html
isis-report render report.json --format text
isis-report validate report.json --json
isis-report diff before.json after.json --format html
isis-report chart chart-spec.json -o chart.svg
isis-report structure report.pdf --json
isis-report schema --output schema.json
isis-report lint tabular.jinja --input report.json
isis-report init my-report
isis-report serve report.json --open --watch
isis-report skill --output SKILL.md
isis-report keygen --kind hmac --output key.bin
isis-report sign report.pdf --key-file key.bin -o report.signed.pdf
isis-report verify report.signed.pdf --key-file key.bin --json
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
cat report.json | isis-report render - --input-format json -o -
```

`-` reads stdin and `-o -` writes text outputs to stdout. Stdin requires an
explicit `--input-format`; PDF/XLSX require a file path, and Parquet requires the
`parquet` feature (install with `--features cli,parquet`).

PDF flags: `--page-format`, `--header-template`, `--footer-template`,
`--allowed-hosts` (repeatable), `--debug-dir`, `--pdf-ua`, `--pdf-ua-2`, `--pdf-a <1a|1b|2a|2b|2u|3a|3b|3u|4|4e|4f>`,
`--user-password-env`, `--owner-password-env`, `--permissions <list>`,
`--no-encrypt-metadata`,
`--author`, `--subject`, `--keywords`, `--attach <path>` (repeatable). The
profile, metadata and attachment flags require PDF output.

Library code that parses CLI arguments can use `cli::parse_from` and inspect
`ParsedCli { cli, pdf }`; `Cli::try_parse_from` only parses the shared fields.

## Runnable examples

The repository examples map directly to the migration guide:

```console
cargo run -p isis-report-lib --example quickstart   # HTML, CSV, text
cargo run -p isis-report-lib --example inputs       # JSON, CSV and row adapters
cargo run -p isis-report-lib --features xlsx --example xlsx
cargo run -p isis-report-lib --example signing      # HMAC sign/verify
cargo run -p isis-report-lib --features pdf --example pdf_throughput
```

## Known differences

See the [Python parity audit](parity.md) for the full test-file mapping and the
intentional differences listed below.

- **PDF byte identity:** PDFs are structurally/textually equivalent, not
  byte-for-byte identical to Playwright output.
- **PDF pool:** the Python Playwright browser pool is replaced by dedicated
  worker threads with their own browser/profile. The public behavior (reuse,
  isolation, shutdown) is preserved.
- **Pandas / DBAPI:** pandas and arbitrary DB-API connections are Python-only;
  use `from_rows`, `from_arrow_batch`, Polars, DuckDB or SQLite in Rust.
- **WeasyPrint:** requires an external `weasyprint` binary and intentionally
  rejects options it cannot honor.
- **Locales:** the 20-locale matrix matches Babel for numbers, currency,
  percentages and medium dates; other locales use ICU4X/CLDR and can differ in
  edge cases.
- **Errors/logs:** returned as `Error` values; payload values are not echoed.
- **Custom templates:** Jinja-compatible minijinja templates, but Python object
  introspection and unsafe constructs are blocked; the bundled `components.jinja`
  macros (`cover`, `kpi_grid`, `signature_block`, `disclaimer`) are available
  (see the [cookbook](cookbook.md)).
- **Themes:** `meta.theme` tokens apply to HTML and the XLSX header brand fill;
  strips, header contrast and font remain HTML-only, matching Python.
- **Non-exhaustive options:** public option structs and enums are
  `#[non_exhaustive]` since `0.10.0`. Use `Default` plus builders (or field
  mutation) instead of struct literals, and add a wildcard arm when matching
  public enums. See the [1.0 upgrade guide](upgrade-1.0.md).

## Migration checklist

1. Add the crate and enable the features you used as Python extras.
2. Replace `dict` payloads with `Value::from_json(json!({...}))` or `parse_toon`.
3. Replace `try/except ValueError` with `?` / `Result`.
4. Replace pandas/DBAPI adapters with `from_rows` or a supported adapter.
5. Move Playwright-specific launch arguments into `PdfOptions`.
6. Call `shutdown_pdf_pool()` on long-lived process shutdown.
7. Validate migrated payloads with `isis-report validate --json` and compare
   outputs with `isis-report diff` (or the MCP tools).
