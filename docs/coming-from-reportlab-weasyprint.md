# Coming from ReportLab or WeasyPrint

This library is not a canvas API: you describe the report (metadata, layout,
data) and it renders HTML, PDF, XLSX, CSV, text, Markdown, JSON/JSONL and
Parquet from the same description. If you come from an imperative PDF library,
this page maps the concepts and shows the same document in each tool.

## Concept mapping

| ReportLab | WeasyPrint | isis-report-lib |
| --- | --- | --- |
| `canvas` drawing | HTML + CSS | A payload (`meta` + `layout` + `data`, or `sections`) |
| Platypus flowables (`Paragraph`, `Table`) | HTML elements | `layout` field definitions and `data` records |
| `ParagraphStyle`, `TableStyle` | CSS rules | Field options (`alignment`, `format_mask`, `cell_rules`) and MiniJinja templates |
| `onPage` callbacks | `@page` margin boxes | `PdfOptions` header/footer templates and the default localized footer |
| `canvas.drawString` for page numbers | `counter(page)` | Chromium footer template (`pageNumber`/`totalPages`) |
| `matplotlib` images for charts | External images | `chart` sections (inline SVG, 16 kinds) and the `sparkline` mask |
| Manual column widths | CSS tables | Automatic table layout from the layout definition |
| `pdfencrypt` | - | `PdfEncryption` (AES-256) |
| Ghostscript post-processing for PDF/A | - | `PdfProfile::with_pdf_a(PdfAConformance::...)` |

## The same document in each tool

A small report: a title, one table and a total.

**ReportLab**

```python
from reportlab.lib import colors
from reportlab.lib.styles import getSampleStyleSheet
from reportlab.platypus import Paragraph, SimpleDocTemplate, Table, TableStyle

styles = getSampleStyleSheet()
document = SimpleDocTemplate("report.pdf", title="Sales")
rows = [["Product", "Total"], ["Pen", "12.50"], ["Pencil", "3.00"], ["Total", "15.50"]]
table = Table(rows)
table.setStyle(TableStyle([("GRID", (0, 0), (-1, -1), 1, colors.grey)]))
document.build([Paragraph("Sales", styles["Title"]), table])
```

**WeasyPrint**

```python
from weasyprint import HTML

HTML(string="""
  <h1>Sales</h1>
  <table><tr><th>Product</th><th>Total</th></tr>
  <tr><td>Pen</td><td>12.50</td></tr><tr><td>Pencil</td><td>3.00</td></tr>
  <tr><td>Total</td><td>15.50</td></tr></table>
""").write_pdf("report.pdf")
```

**isis-report-lib (Rust)**

```rust
use isis_report_lib::{PdfOptions, Report};
use serde_json::json;

let report = Report::builder()
    .title("Sales")
    .layout(json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
    }))
    .data(json!([
        {"product": "Pen", "total": 12.5},
        {"product": "Pencil", "total": 3.0}
    ]))
    .build()?;
let pdf = report.export_pdf(&PdfOptions::default())?;
```

The total is computed by `aggregate`, the currency locale comes from
`meta.locale`, and the same payload also produces HTML, CSV, XLSX, text,
Markdown, JSON/JSONL and Parquet.

## Header, footer and page numbers

**ReportLab**: draw in `onPage`; **WeasyPrint**: `@bottom-center { content: counter(page) }`.

**isis-report-lib**: the default footer is localized and shows the page count;
override it with a Chromium footer template:

```rust
let options = PdfOptions::default().with_footer_template(
    "<div style='font-size:9px'>Page <span class='pageNumber'></span> of <span class='totalPages'></span></div>",
);
```

PDF/UA output disables the header/footer templates because that content is not
tagged.

## Charts

**ReportLab/WeasyPrint** embed a chart image generated elsewhere.
**isis-report-lib** draws charts as inline SVG from a section:

```json
{"type": "chart", "title": "Revenue",
 "chart": {"kind": "bar", "labels": ["Q1", "Q2"], "values": [310000, 355000]}}
```

`bar` (vertical or horizontal), `line`, `area`, `scatter`, `pie`, `donut`,
`gauge`, `stacked`, `heatmap`, `radar`, `waterfall`, `treemap`, `funnel`,
`bullet`, `boxplot` and `histogram` charts are supported, plus the `sparkline`
field mask and QR codes through the `barcode` feature (`qr_code()`,
`isis-report qr` or MCP `qr_code`).

## Archival and encrypted PDFs

```rust
use isis_report_lib::{PdfAConformance, PdfEncryption, PdfOptions, PdfPermissions, PdfProfile};

let archival = PdfProfile::new().with_pdf_a(PdfAConformance::A3b);
let encrypted = PdfOptions::default().with_encryption(
    PdfEncryption::new("user-password", "owner-password")
        .with_permissions(PdfPermissions::none().with_print(true)),
);
```

PDF/A and PDF/UA cannot be encrypted; the library rejects the combination
before rendering.

## Trade-offs

- **You give up canvas-level control.** Anything CSS cannot express needs a
  custom template (`RenderOptions::with_template_dir`).
- **PDF needs Chromium** (or the experimental in-process fulgur renderer),
  whereas ReportLab and WeasyPrint ship their own renderer.
- **You gain** one payload for every output (HTML, PDF, XLSX, CSV, text,
  Markdown, JSON/JSONL and Parquet), built-in tables, aggregates, cross-tabs,
  footnotes, charts, quotas and a signature seal.
- The Python reference has the same payload contract, so a payload can move
  between the two implementations.

Next: the [quickstart](index.md), the [cookbook](cookbook.md) and the
[Python migration guide](migration-python.md).
