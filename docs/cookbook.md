# Cookbook

Short recipes for common reports. Every payload is a JSON document (see the
[payload contract](migration-python.md)); the Rust snippets use the typed
[`Report`](https://docs.rs/isis-report-lib) builder.

## A tabular report with totals

```json
{
  "meta": {"title": "Sales", "locale": "en-US", "currency": "USD"},
  "layout": {
    "product": {"label": "Product", "format_mask": "str", "alignment": "left"},
    "units": {"label": "Units", "format_mask": "int", "alignment": "right", "aggregate": "sum"},
    "total": {"label": "Total", "format_mask": "currency", "alignment": "right", "aggregate": "sum"}
  },
  "data": [
    {"product": "Pen", "units": 10, "total": 12.5},
    {"product": "Pencil", "units": 4, "total": 3.0}
  ]
}
```

```rust
use isis_report_lib::{CsvOptions, Report};
use serde_json::json;

let report = Report::builder()
    .title("Sales")
    .locale("en-US")
    .layout(json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
    }))
    .data(json!([{"product": "Pen", "total": 12.5}]))
    .build()?;
let csv = report.export_csv(CsvOptions::default())?;
```

`aggregate` supports `sum`, `count`, `avg`, `min`, `max`, `median` and
`distinct`; the totals land in the group footers, the table footer and the
summary.

## A board pack from sections

The [demo board pack](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/board_pack.json)
combines a table of contents, text, KPIs, a table, a chart and a cross-tab.

```console
isis-report generate demo/board_pack.json -o board-pack.pdf
```

```rust
use isis_report_lib::{from_json_str, Report};

let payload = from_json_str(&std::fs::read_to_string("demo/board_pack.json")?, None, None)?;
let report = Report::from_value(payload)?;
let html = report.render_html_default()?;
```

Sections are `table`, `text`, `kpi`, `chart`, `image`, `toc`, `crosstab` and `html`.

## A cross-tab

```json
{
  "meta": {"title": "Orders by region"},
  "sections": [{
    "type": "crosstab",
    "title": "Orders by region",
    "rows": "region",
    "columns": "quarter",
    "measure": "orders",
    "function": "sum",
    "data": [
      {"region": "North", "quarter": "Q3", "orders": 210},
      {"region": "North", "quarter": "Q4", "orders": 260},
      {"region": "South", "quarter": "Q3", "orders": 180}
    ]
  }]
}
```

Rows and columns are bucketed, the measure is aggregated per cell, and row,
column and grand totals are included.

## RTL and localized numbers

```json
{
  "meta": {"title": "التقرير", "locale": "ar-EG", "direction": "rtl"},
  "layout": {"total": {"label": "الإجمالي", "format_mask": "currency", "alignment": "right"}},
  "data": [{"total": 1234.5}]
}
```

`meta.direction` flips the document direction and the logical table alignment;
`locale` drives numbers, currency, percentages and dates (20 locales match
Babel exactly).

## PDF/A with an attachment, and PDF/UA-2

```rust
use isis_report_lib::{PdfAConformance, PdfAttachment, PdfOptions, PdfProfile, RenderOptions};

let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A3b)
    .with_attachment(PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec()));
let pdf = report.export_pdf_with_profile(&RenderOptions::default(), &PdfOptions::default(), &profile)?;

let accessible = PdfProfile::new().with_pdf_ua2(true);
```

PDF/A-3b/4e/4f accept embedded files; PDF/A-1/2 and the 4 base profile do not.
Encryption cannot be combined with PDF/A or PDF/UA.

## A Factur-X invoice

```rust
use isis_report_lib::{FacturX, FacturXLevel, PdfOptions, PdfProfile, RenderOptions};

let invoice = FacturX::new(std::fs::read_to_string("factur-x.xml")?).with_level(FacturXLevel::En16931);
let profile = PdfProfile::new().with_factur_x(invoice);
let pdf = report.export_pdf_with_profile(&RenderOptions::default(), &PdfOptions::default(), &profile)?;
```

Or from the CLI: `isis-report generate invoice.json -o invoice.pdf --factur-x factur-x.xml`.
`with_factur_x` selects PDF/A-3b, embeds the XML as `factur-x.xml` with the
`/Data` relationship and declares it in the XMP metadata.

## Streaming a large CSV

`export_csv` returns the whole output in memory; the writer variants stream:

```rust
use std::io::BufWriter;

use isis_report_lib::CsvOptions;

let mut writer = BufWriter::new(std::fs::File::create("out.csv")?);
report.write_csv(&mut writer, CsvOptions::default().with_delimiter(';'))?;
```

`write_text` and `write_xlsx` follow the same shape. `XlsxOptions` also enables
Excel tables, `SUBTOTAL` formulas in total rows, merged titles and native
sparklines:

```rust
use isis_report_lib::XlsxOptions;

let options = XlsxOptions::new()
    .with_excel_table(true)
    .with_totals_formula(true)
    .with_merge_title(true)
    .with_native_sparklines(true);
let bytes = report.export_xlsx(options)?;
```

## Reading Parquet and Excel

```rust
use isis_report_lib::{from_excel, from_parquet};

let from_parquet_file = from_parquet("sales.parquet", None, None)?;
let from_workbook = from_excel("sales.xlsx", Some("Orders"), None, None)?;
```

The features are `parquet` (implies `arrow`) and `excel`; see
[feature-gated inputs](feature-gated-inputs.md).

## Sign and verify a PDF

```rust
use isis_report_lib::{generate_hmac_key, sign_pdf, verify_pdf_with_key, SignatureAlg};

let key = generate_hmac_key(32)?;
let signed = sign_pdf(&pdf, &key, SignatureAlg::HmacSha256, Some("portal-1"), None)?;
let info = verify_pdf_with_key(&signed, &key, SignatureAlg::HmacSha256);
assert!(info.valid);
```

The seal is an origin/integrity envelope appended after `%%EOF`, not a PAdES
signature. Verification never panics: check `info.valid` and `info.reason`.

## Header, title, subtitle and summary styles

`meta.style` sets colors and typography for four report locations. Colors
accept `#rgb` or `#rrggbb` (normalized to lowercase), flags are booleans, and
invalid keys or colors fail validation.

```json
{
  "meta": {
    "title": "Sales",
    "sub_title": "FY26",
    "style": {
      "header": {"background": "#123456", "color": "#ffffff", "bold": true, "italic": false},
      "title": {"color": "#0a2f46", "italic": true},
      "subtitle": {"color": "#646c79"},
      "summary": {"background": "#f5f5f5", "bold": true}
    }
  },
  "layout": {"v": {"label": "V", "format_mask": "int", "aggregate": "sum"}},
  "data": [{"v": 1}]
}
```

In HTML the styles map to the header cells, title, subtitle and the `.summary`
block. In XLSX they apply to the header rows on every sheet, title rows, table
subtitle rows and the data rows of the Summary sheet; the header background
falls back to the theme brand color (or `#0A2F46`) when unset.

## Custom templates and components

Layer your own templates over the bundled ones with `--template-dir` (or
`RenderOptions::with_template_dir`). The crate ships `components.jinja` with
reusable macros:

```jinja
{% from 'components.jinja' import cover, disclaimer, kpi_grid, signature_block %}
{{ cover('Annual report', subtitle='2026', company='ACME', lines=[('Period', 'FY26')]) }}
{{ kpi_grid([{'label': 'Revenue', 'value': 1234.5, 'format_mask': 'currency'}], fmt) }}
{{ signature_block('Gil Barboza', role='CFO', date='2026-12-17') }}
{{ disclaimer('Figures are unaudited.') }}
```

Macros receive their data as arguments (imported macros do not see the caller
context); `fmt` is the report's locale-aware formatter and every value is
autoescaped like report data. Select a custom template with
`isis-report generate report.json --template-dir templates --template-name report.jinja`
or `RenderOptions::default().with_template_dir("templates").with_template_name("report.jinja")`.

## CLI one-liners

```console
isis-report generate report.json -o report.pdf
isis-report generate report.json --format xlsx -o report.xlsx
isis-report generate report.json --format xlsx --reproducible -o report.xlsx
isis-report generate report.json --format xlsx --excel-table --totals-formula --merge-title --native-sparklines -o report.xlsx
isis-report generate report.json --format csv --bom -o report.csv
isis-report generate report.json --format markdown -o report.md
isis-report generate report.json --format json -o report.out.json
isis-report generate report.json --format jsonl -o rows.out.jsonl
isis-report generate report.json --format parquet -o report.parquet
isis-report render report.toon --format html -o report.html
isis-report generate table.md --format csv -o table.csv
isis-report generate report.json -o report.pdf --pdf-a 3b --attach data.csv
isis-report generate report.json -o invoice.pdf --factur-x factur-x.xml
isis-report lint tabular.jinja --input report.json
isis-report validate report.json --json
isis-report diff before.json after.json --format csv
isis-report sign report.pdf --key-file secret.key -o signed.pdf
isis-report verify signed.pdf --key-file secret.key
isis-report structure report.pdf --json
isis-report chart spec.json --output chart.svg
isis-report qr "https://example.com/order/42" --output qr.svg
isis-report skill --output SKILL.md
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
isis-report completions zsh > _isis-report   # bash | fish | powershell | elvish
isis-report man > isis-report.1
```
