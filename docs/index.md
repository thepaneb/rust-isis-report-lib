# Introduction

`isis-report-lib` is a Rust port of the Python library of the same name:
tabular reports with hierarchical layouts, rendered to HTML, PDF, XLSX, CSV,
plain text, Markdown, JSON/JSONL and Parquet. The Python library remains the
behavioral reference.

The crate also ships a PDF backend with conformance profiles (PDF/A, PDF/UA),
attachments, AES-256 encryption, and a tamper-evident signature seal.

```rust
use isis_report_lib::{CsvOptions, RenderOptions, Report};
use serde_json::json;

let report = Report::builder()
    .title("Sales")
    .locale("pt-BR")
    .layout(json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
    }))
    .data(json!([{"product": "Pen", "total": 12.5}]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
# Ok::<(), isis_report_lib::Error>(())
```

## Where to go

- [Quickstart (PT-BR)](quickstart-pt-br.md) for a short Portuguese walkthrough.
- [Python migration](migration-python.md) for the API mapping.
- [Migration toolbox](migration-toolbox.md) for scaffolding, validation,
  preview, comparison, MCP and CI recipes.
- [PDF conformance](pdf-conformance.md) for the PDF/A and PDF/UA matrix.
- [Gallery](gallery.md) for real output of every format.
- [API stability](stability.md) and [support policy](support.md) for the
  versioning contract.

The source lives at
[thepaneb/rust-isis-report-lib](https://github.com/thepaneb/rust-isis-report-lib)
and the crate at [crates.io](https://crates.io/crates/isis-report-lib).
