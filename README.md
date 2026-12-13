# isis-report-lib (Rust)

[![CI](https://github.com/thepaneb/rust-isis-report-lib/actions/workflows/ci.yml/badge.svg)](https://github.com/thepaneb/rust-isis-report-lib/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/isis-report-lib.svg)](https://crates.io/crates/isis-report-lib)
[![docs.rs](https://docs.rs/isis-report-lib/badge.svg)](https://docs.rs/isis-report-lib)
[![Docs](https://img.shields.io/badge/docs-thepaneb.github.io-blue)](https://thepaneb.github.io/rust-isis-report-lib/)
[![MSRV](https://img.shields.io/badge/MSRV-1.89-blue.svg)](https://github.com/thepaneb/rust-isis-report-lib/blob/main/Cargo.toml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A Rust port of [`isis-report-lib`](https://github.com/thepaneb/isis-report-lib):
tabular reports with hierarchical layouts, rendered to HTML, PDF, XLSX, CSV and
plain text.

The Python library remains the behavioral reference. The scripts in `parity/`
generate the golden fixtures in `crates/isis-report-lib/tests/fixtures/golden/`.

## Features

| Feature | Enables |
| --- | --- |
| `pdf` (enabled by `cli`) | Chromium/CDP PDF backend (`chromiumoxide` + Tokio), pooled per process |
| `xlsx` | Native Excel workbook, charts, data bars and conditional formats |
| `email` | CSS inlining for email-friendly HTML |
| `sign` | Ed25519 signatures (HMAC-SHA256 is always available) |
| `arrow` | `from_arrow` / `from_arrow_batch` payload builders |
| `polars` | `from_polars` payload builder |
| `duckdb` | `from_duckdb` / `from_duckdb_connection` builders |
| `sqlite` | `from_sqlite` / `from_sqlite_connection` builders |
| `schema` | Payload JSON Schema (default) |
| `cli` | `isis-report` binary and all browser/export features |
| `weasyprint-cli` | Optional external `weasyprint` PDF shim |

## Stability and support

`1.0.0` is the first stable release. Public option structs and enums are
`#[non_exhaustive]`, so construction and exhaustive matching need a small
migration from `0.9`; everything else is additive. See the
[1.0 upgrade guide](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/upgrade-1.0.md),
the [API stability contract](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/stability.md)
and the [support policy](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SUPPORT.md).

The MSRV is Rust 1.89. The latest two minor releases receive fixes, and
deprecated items keep working for at least one minor before removal.

## Usage

```rust
use isis_report_lib::{CsvOptions, RenderOptions, Report, XlsxOptions};

let report = Report::builder()
    .title("Sales")
    .locale("pt-BR")
    .layout(serde_json::json!({
        "company": {"label": "Empresa", "format_mask": "str"},
        "orders": {
            "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
        }
    }))
    .data(serde_json::json!([
        {"company": "ACME", "orders": [{"total": 1250.5}]}
    ]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
let xlsx = report.export_xlsx(XlsxOptions::default())?;
# Ok::<(), isis_report_lib::Error>(())
```

`render_html_default()` uses default options; `inline_css: true` requires the
`email` feature. `TextOptions` controls the plain-text export and every options
struct can tighten operator limits.

PDF:

```rust
use isis_report_lib::{PdfMetadata, PdfOptions, PdfProfile, RenderOptions};

let pdf = report.export_pdf(&PdfOptions::default())?;

let options = PdfOptions::default()
    .with_landscape(true)
    .with_page_ranges("1-3");
let pdf = report.export_pdf_with(&RenderOptions::default(), &options)?;

let profile = PdfProfile::new()
    .with_pdf_ua(true)
    .with_metadata(PdfMetadata::new().with_author("ACME"));
let pdf = report.export_pdf_with_profile(&RenderOptions::default(), &options, &profile)?;
# Ok::<(), isis_report_lib::Error>(())
```

Plain PDF exports apply the report metadata automatically: `title`,
`author` (falling back to `company`), `subject` (falling back to
`sub_title`), `keywords` and `language`. `PdfProfile` adds PDF/UA tagging and
can override any field. `pdf_ua = true` writes the PDF/UA-1 XMP marker and
tagged structure; `pdf_ua2 = true` writes PDF/UA-2 (`pdfuaid:part=2`,
`rev=2024`, PDF 2.0) and takes precedence. Neither is a certification. In
PDF/UA mode the HTML fed to
Chromium also uses the report `<title>`, table captions and `scope="col"`
headers, chart SVGs get an accessible `<title>`, the fallback logo is tagged as
an image, and Chromium's generated page header/footer is disabled because it is
not part of the tagged structure. Table-of-contents links remain clickable and
receive real `/Contents` descriptions from the section titles. Default HTML
output keeps the Python-compatible markup.
`audit_pdf_fonts(&pdf)?` reports every font and whether a
`FontFile`/`FontFile2`/`FontFile3` stream is present; the default templates
embed their fonts.

PDF/A-1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e and 4f are available
through the same profile:

```rust
use isis_report_lib::{PdfAConformance, PdfOptions, PdfProfile, RenderOptions};

let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A2b)
    .with_pdf_ua(true);
let pdf = report.export_pdf_with_profile(&RenderOptions::default(), &PdfOptions::default(), &profile)?;
```

PDF/A output writes an sRGB ICC output intent from the bundled
[`sRGB2014.icc`](https://github.com/thepaneb/rust-isis-report-lib/blob/main/crates/isis-report-lib/assets/README.md)
and `pdfaid` XMP. PDF/A-1b uses PDF 1.4 and adds the CIDSet streams that
subset fonts require; PDF/A-2a/2b/2u/3a/3b/3u use PDF 1.7; PDF/A-4, 4e and 4f use PDF 2.0
and write `pdfaid:rev=2020`. PDF/A-4f requires at least one embedded file.
PDF/A-3a, PDF/A-3b, PDF/A-3u, PDF/A-4e and PDF/A-4f support attachments through
`PdfAttachment`;
PDF/A-1a, PDF/A-1b, PDF/A-2a, PDF/A-2b, PDF/A-2u and PDF/A-4 base reject them. PDF/A-2a/2b/2u/3a/3b/3u can be combined with PDF/UA-1:
the XMP packet declares the `pdfuaid` extension schema. PDF/A-4 can be combined
with PDF/UA-2 (both are PDF 2.0) but not with PDF/UA-1, which requires a PDF 1.7
header. PDF/A-4 writes no legacy Info dictionary; metadata lives in XMP.

```rust
use isis_report_lib::{PdfAConformance, PdfAttachment, PdfProfile};

let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
    .with_description("Source data");
let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A3b)
    .with_attachment(attachment);
```

Use `PdfAConformance::A4f` for PDF 2.0 output; it requires at least one
attachment.

Attachments are also available for regular PDFs without a PDF/A profile.

Embedded files can be listed and extracted from existing PDFs:

```rust
use isis_report_lib::{extract_pdf_attachment, list_pdf_attachments};

let pdf = std::fs::read("report.pdf")?;
for attachment in list_pdf_attachments(&pdf)? {
    println!("{} ({} bytes)", attachment.name, attachment.size);
}
let data = extract_pdf_attachment(&pdf, "data.csv")?;
```

The reader accepts regular PDFs and PDF/A-3b/4f files, prefers `/UF` names, and
fails closed on encrypted, malformed or oversized input.

Regular PDFs can be encrypted with AES-256:

```rust
use isis_report_lib::{PdfEncryption, PdfPermissions, PdfProfile};

let encryption = PdfEncryption::new("user-password", "owner-password")
    .with_permissions(PdfPermissions::all().with_copy(false));
let profile = PdfProfile::new().with_encryption(encryption);
```

Passwords are redacted from `Debug` output. PDF/A and PDF/UA output cannot be
encrypted. The CLI reads passwords from environment variables to avoid shell
history and process listings:

```console
export USER_PW="user-password"
export OWNER_PW="owner-password"
isis-report generate report.json -o report.pdf \
  --user-password-env USER_PW --owner-password-env OWNER_PW \
  --permissions print,copy
```

`--permissions` accepts `all`, `none`, `print`, `high-quality-print`, `modify`,
`copy`, `annotate`, `fill-forms` and `assemble`; `--no-encrypt-metadata` leaves
XMP readable.

Existing encrypted PDFs can be inspected, decrypted and signed. The signature
seal is appended outside the encrypted body, so signing does not require the
password:

```rust
use isis_report_lib::inspect_pdf_security;

let info = inspect_pdf_security(&pdf, Some("user-password"))?;
println!("{:?} {:?}", info.permissions, info.key_length);
# Ok::<(), isis_report_lib::Error>(())
```

```console
isis-report inspect report.pdf --password-env PDF_PASSWORD --json
isis-report sign report.pdf --key-file key.bin -o report.signed.pdf
isis-report verify report.signed.pdf --key-file key.bin
```

The optional veraPDF checks run when `VERAPDF` points to the executable:

```console
VERAPDF=/path/to/verapdf cargo test -p isis-report-lib --features pdf \
  verapdf_ -- --ignored --test-threads=1
```

Without a local veraPDF, the `verapdf_docker` example wraps the Docker image
(the file's directory is mounted at `/data`):

```console
cargo build -p isis-report-lib --features pdf --example verapdf_docker
VERAPDF=target/debug/examples/verapdf_docker cargo test -p isis-report-lib --features pdf \
  verapdf_ -- --ignored --test-threads=1
```

The PDF/A checks can also run through Docker:

```console
docker run --rm -v "$PWD/target:/data" verapdf/cli \
  --flavour 2b --format text /data/report.pdf
```

The sync API starts a private Tokio runtime; async callers should use
`Report::export_pdf_async` / `export_pdf_with_async` /
`export_pdf_with_profile_async` or the free `generate_pdf_async` /
`generate_pdf_with_async` functions instead. PDF
generation uses a process-wide pool of Chromium workers (one browser per
worker), so consecutive reports avoid a launch. Pages run with JavaScript disabled, service workers
bypassed and outbound HTTP(S) blocked unless `allowed_hosts` is set. Call
`isis_report_lib::shutdown_pdf_pool()` to close the workers in a long-lived
process; the CLI does this automatically. `ISIS_REPORT_PDF_WORKERS` (1-8)
controls the pool size and `ISIS_REPORT_PDF_IDLE_SECS` (default 300, 0 disables)
closes idle browsers. `pdf_pool_stats()` reports workers, in-flight jobs,
browser launches, renders and idle closes. Run the `pdf_throughput` example to
compare cold and warm renders.

`debug_dir` writes `report.html`, a full-page `report.png` and a real Chrome
Trace Format dump (`trace.json`) from CDP. It may contain report data; protect or
delete it after use.

## Examples

Runnable examples are in [`crates/isis-report-lib/examples`](https://github.com/thepaneb/rust-isis-report-lib/tree/main/crates/isis-report-lib/examples):

```console
cargo run -p isis-report-lib --example quickstart
cargo run -p isis-report-lib --example inputs
cargo run -p isis-report-lib --features xlsx --example xlsx
cargo run -p isis-report-lib --example signing
cargo run -p isis-report-lib --features pdf --example pdf_throughput
cargo run -p isis-report-lib --features pdf --example verapdf_docker -- --flavour 2b --format text report.pdf
```

The crate-level docs also include a compiling quickstart.

## Distribution

- **Docker / GHCR:** `docker build -t isis-report .` builds the CLI with Chromium;
  tagged releases publish `ghcr.io/thepaneb/rust-isis-report-lib`.
- **GitHub Action:** [`action/`](https://github.com/thepaneb/rust-isis-report-lib/tree/main/action)
  installs the CLI and renders a payload in CI.

## Input builders

```rust
# #[cfg(feature = "sqlite")]
# fn demo() -> isis_report_lib::Result<()> {
use isis_report_lib::from_sqlite;

let payload = from_sqlite("sales.db", "SELECT * FROM sales", None, None)?;
# Ok(())
# }
```

- `from_arrow(&[RecordBatch], meta, layout)` / `from_arrow_batch(&RecordBatch, ...)`
- `from_polars(&DataFrame, meta, layout)`
- `from_duckdb(path, Some(query), meta, layout)` or `from_duckdb_connection`
- `from_sqlite(path, query, meta, layout)` or `from_sqlite_connection`
- `from_rows(columns, rows, meta, layout)` for any DB-API-style driver

Reader-based variants accept any `Read`/`BufRead` source:
`from_json_reader`, `from_jsonl_reader`, `from_toon_reader` and
`from_csv_reader_with_options`. `ReadOptions` can enforce `max_rows`/`max_bytes`
while the input is consumed.

`polars` and `duckdb` are feature-gated and intentionally not rendered on
docs.rs; see [feature-gated input adapters](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/feature-gated-inputs.md)
for their signatures and examples.

Dates, datetimes and decimals are kept as native `Value` variants; `NaN` is
normalized to `Null`.

## Writers

`Report::write_csv`, `write_text` and `write_xlsx` accept any `Write` sink;
`write_csv` and `write_workbook` are the free-function equivalents. The existing
`export_csv`, `export_text` and `export_xlsx` methods keep returning
`String`/`Vec<u8>`.

## CLI

```console
cargo install isis-report-lib --features cli
```

```console
isis-report generate report.json -o report.pdf --locale pt-BR
isis-report generate report.json -o report.xlsx
isis-report generate report.json --format csv --bom
isis-report render report.json --format html -o report.html
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
cat report.json | isis-report render - --input-format json -o -
isis-report schema
isis-report keygen --kind hmac -o key.bin
isis-report sign report.pdf --key-file key.bin -o report.signed.pdf
isis-report verify report.signed.pdf --key-file key.bin --json
isis-report attachments list report.pdf
isis-report attachments extract report.pdf --name data.csv -o data.csv
```

`-` reads stdin; `-o -` writes stdout for CSV, text and HTML. Stdin requires an
explicit `--input-format`, and PDF/XLSX output requires a file path.

PDF flags: `--page-format`, `--header-template`, `--footer-template`,
`--allowed-hosts` (repeatable), `--debug-dir`, `--pdf-ua`, `--pdf-ua-2`, `--pdf-a <1a|1b|2a|2b|2u|3a|3b|3u|4|4e|4f>`,
`--author`, `--subject`, `--keywords`, `--attach <path>` (repeatable),
`--user-password-env`, `--owner-password-env`, `--permissions <list>` and
`--no-encrypt-metadata`. The profile, metadata, attachment and encryption flags
require PDF output.

`attachments list` prints `name<TAB>mime<TAB>size<TAB>description`; `--json`
emits the same metadata as JSON. `attachments extract` writes the attachment to
`--output` or to the attachment basename; `-o -` writes raw bytes to stdout.
Encrypted PDFs are read with `--password-env VAR` (the password comes from the
environment, never from an argument); the library equivalent is
`list_pdf_attachments_with_password` / `extract_pdf_attachment_with_password`,
and `decrypt_pdf` returns plain bytes.

## Design

- **Payload contract**: `meta` + optional `layout` + `data`, or composed
  `sections`; strict envelope validation (unknown keys fail closed).
- **Dynamic values**: a `Value` enum compatible with JSON, with native
  date/datetime/decimal variants for database/columnar inputs.
- **Python semantics**: ordering (`None` last), equality (`10 == 10.0`,
  `True == 1`), `str()`/`repr()`, truthiness and `in` are isolated in `pyops`.
- **Safety**: no payload value is echoed in errors/logs; quotas, depth limits,
  data-URI-only images and strict template autoescape are part of the design.
- **Locales**: the 13-locale matrix (`pt-BR`, `en-US`, `pt-PT`, `de-DE`,
  `fr-FR`, `es-ES`, `ja-JP`, `ar-EG`, `he-IL`, `ru-RU`, `zh-CN`, `hi-IN`,
  `en-GB`) matches Babel for numbers, currency and medium dates; locales outside
  the matrix use ICU4X/CLDR and may differ in edge cases.

## Workspace

```text
crates/isis-report-lib   # public library + `isis-report` binary + PDF backend
crates/isis-report-pdf   # compatibility facade (publish = false)
parity/                  # Python fixture generators
crates/isis-report-lib/tests/fixtures/golden  # generated golden fixtures
```

## Documentation

- [Documentation site](https://thepaneb.github.io/rust-isis-report-lib/)
- [Quickstart (PT-BR)](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/quickstart-pt-br.md)
- [Gallery](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/gallery.md)
- [Performance and scale](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/performance.md)
- [Demo board pack](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/README.md)
- [Python-to-Rust migration guide](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/migration-python.md)
- [Support policy](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SUPPORT.md)
- [API stability](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/stability.md)
- [1.0 upgrade guide](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/upgrade-1.0.md)
- [Feature-gated input adapters](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/feature-gated-inputs.md)
- [Roadmap](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/roadmap.md)
- [PDF/UA-2 spike](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/spike-pdf-ua-2.md)
- [PDF conformance matrix](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/pdf-conformance.md)
- [0.2.0 API plan](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/roadmap-0.2.md)
- [Python parity audit](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/parity.md)
- [Architecture Decision Records](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/adr/README.md)
- [Release checklist](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/release.md)
- [Changelog](https://github.com/thepaneb/rust-isis-report-lib/blob/main/CHANGELOG.md)
- [Security policy](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SECURITY.md)
- [Contributing](https://github.com/thepaneb/rust-isis-report-lib/blob/main/CONTRIBUTING.md)

## Testing

```console
cargo test --workspace --all-features
cargo clippy --workspace --all-features --all-targets -- -D warnings
cargo fmt --all -- --check
cargo llvm-cov --workspace --all-features --summary-only -- --include-ignored --test-threads=1
```

The coverage command also requires Chrome because it includes the PDF e2e
tests. PDF browser tests are ignored by default because they require a local
Chromium/Chrome:

```console
cargo test -p isis-report-lib --features pdf pdf_backend::tests:: -- --ignored --test-threads=1
```

CI runs formatting, clippy, the full test suite on Linux, the `cli` suite and
full Chromium PDF e2e on Windows/macOS, a dedicated Chromium PDF e2e job on
Linux, `cargo-deny`, and an MSRV check with Rust 1.89.

Fuzzing targets for TOON, payload/layout, HTML rendering and signatures live in
[`fuzz/`](fuzz/README.md) and run on a weekly GitHub Actions schedule.

## Benchmarks

Criterion benchmarks cover shaping, HTML rendering, CSV/XLSX export, TOON
parsing and 100k-row reader/writer throughput:

```console
cargo bench -p isis-report-lib --features xlsx --bench pipeline
cargo bench -p isis-report-lib --features xlsx --bench large
```

The PDF benchmark needs a local Chromium/Chrome:

```console
cargo bench -p isis-report-lib --features pdf --bench pdf
```

Criterion writes HTML reports under `target/criterion/`. The `pipeline` workload
matches the Python benchmark (5 orders, 300 detail rows) so medians are
comparable; `large` uses 100k flat rows. PDF timings include browser-pool warmup
and should be compared on the same machine.

CI also runs a smoke-level performance gate with generous budgets, including a
100k-row CSV/XLSX pass:

```console
cargo run --release -p isis-report-lib --features cli --example perf_check
```

Use `-- --no-pdf` to skip the Chromium step locally. Budgets live in
`crates/isis-report-lib/benches/budgets.json`; the gate catches pathological
regressions, not small drifts.

## License

MIT - see [LICENSE](LICENSE).
