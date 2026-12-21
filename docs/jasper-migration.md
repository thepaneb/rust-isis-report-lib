# Migrating from JasperReports

JasperReports (`.jrxml`) is a page-oriented templating engine: you describe
bands, fields, expressions and styles, and the engine lays them out.
`isis-report-lib` is data-first: you send one payload (`meta` + `layout`/
`sections` + `data`) and choose the output (PDF, HTML, XLSX, CSV, text,
Markdown, JSON/JSONL or Parquet). The
table below maps the usual JRXML concepts onto their equivalents.

| JasperReports | isis-report-lib |
| --- | --- |
| `.jrxml` report template | payload (`meta` + `layout` or `sections` + `data`); a MiniJinja template via `RenderOptions::with_template_dir` when you need custom markup |
| `<parameter>` | a `meta` key or a field option |
| `<field>` | a `layout` field (`label`, `format_mask`, `alignment`, ...) |
| `<variable calculation="Sum">` | field `aggregate: sum` (exact for `Int`/`UInt`/`Decimal` inputs) |
| `<group>` | a nested group in `layout` |
| group header band | fields of that level (`layout.<group>.<field>`) |
| detail band | a detail list (`layout.<group>.<child>`) |
| summary band | the `aggregate` footer (or `meta.summary_side`) |
| `<textField pattern="#,##0.00">` | `format_mask` literal pattern (`#,##0.00`, `MM/yy`), half-even rounding |
| `BigDecimal` totals | exact aggregation for `Decimal` inputs; `running_balance` keeps decimals |
| `printWhenExpression` | `$print_when` or field `visible_when` |
| column width | field `width: "12ch"` (or a percentage) |
| new page per group | `$page_break: "before"` or `"after"` |
| `<image>` from a file or URL | an `image` section with a data URI (paths and URLs are never read) |
| `<barcode>` / QR | generate an SVG with `isis-report qr <value> -o qr.svg` (or `qr_code()` with the `barcode` feature) and embed it as a data URI |
| `<crosstab>` | a `crosstab` section |
| `<subreport>` | extra entries in `sections` (`table`, `text`, `kpi`, `chart`, `image`, `toc`, `html`) |
| JasperReports Server / scheduler | the CLI, the Docker image or the GitHub Action |
| Java expressions | MiniJinja expressions in templates; payload data is never executed |
| Locale and date formats | `meta.locale` and the mask patterns |

## Example

A JRXML report with a title, one order group, an item detail and a group total:

```xml
<title><band height="40"><staticText><text>Orders</text></staticText></band></title>
<field name="order" class="java.lang.Integer"/>
<group name="OrderGroup">
  <groupExpression>$F{order}</groupExpression>
  <groupHeader><band height="20"><textField>$F{order}</textField></band></groupHeader>
  <detail><band height="20"><textField>$F{amount}</textField></band></detail>
  <groupFooter>
    <band height="20"><textField pattern="#,##0.00">
      <textFieldExpression>$V{OrderTotal}</textFieldExpression>
    </textField></band>
  </groupFooter>
</group>
```

becomes:

```rust
use isis_report_lib::{Report, RenderOptions, Value};
use serde_json::json;

let payload = Value::from_json(json!({
    "meta": {"title": "Orders", "locale": "pt-BR"},
    "layout": {
        "orders": {
            "order": {"label": "Order", "format_mask": "int"},
            "items": {"amount": {"label": "Amount", "format_mask": "currency", "aggregate": "sum"}}
        }
    },
    "data": [{"orders": [{"order": 1, "items": [{"amount": 10.1}, {"amount": 20.2}]}]}]
}));
let report = Report::from_value(payload)?;
let html = report.render_html(&RenderOptions::default())?;
```

Money stays exact: `10.1 + 20.2` sums to `30.3` in `Decimal`, not
`30.299999999999997`.

## What changes

- **Bands become a data shape.** There is no page-oriented band list: groups
  repeat their header, details and footer, and the engine handles pagination.
- **No expression language over data.** Field values are formatted with masks
  and aggregates; logic (filters, sorting) uses the declarative parameters
  (`$print_when`, `$order_by`, `visible_when`).
- **Images come as data URIs only**, by design: the renderer never reads a path
  or fetches a URL from a payload.

## What does not map

- Java code in expressions or scriptlets: there is no embedded scripting. Side
  effects belong in the application that builds the payload.
- Pixel-precise band positioning: the output is HTML/CSS-based, so layout is
  flow-based rather than absolute.
- Server-side scheduling and repositories: use the CLI, Docker or the GitHub
  Action.

## Migration checklist

Use this sequence for each JRXML report; the
[migration toolbox](migration-toolbox.md) indexes every command.

- [ ] **Inventory the report.** Record parameters, data source/query, fields,
  groups, detail bands, variables/expressions, subreports, charts/images/QR,
  locales, output formats and any server-side schedule; note which outputs
  consumers still use.
- [ ] **Map the data shape.** Turn group headers/details/footers into nested
  `layout` groups or `sections`; map `Sum`/`Count`/`Average` variables to
  `aggregate`; replace Java expressions with declarative options
  (`$print_when`, `$order_by`, `visible_when`, `format_mask`, `$row_rules`).
- [ ] **Create and validate the payload.**
  ```console
  isis-report init my-report
  # edit my-report/payload.json, or build it in code with from_csv/from_rows
  isis-report validate my-report/payload.json --json
  isis-report schema --output schema.json
  ```
  The schema documents `meta` + `layout`/`sections` + `data`; `validate --json`
  is safe to run in CI and enforces quotas early.
- [ ] **Preview and iterate.** Run
  `isis-report serve my-report/payload.json --open --watch`, compare against a
  reference Jasper render, and run `isis-report lint` for custom templates. Move
  data loading into the application with JSON/JSONL/TOON/CSV/Markdown,
  `from_rows`, Arrow/Polars/DuckDB/SQLite, or the Parquet/Excel/XML features.
- [ ] **Verify outputs.** Render every required format (`isis-report generate
  payload.json --format ... -o ...`) and compare with the legacy render; use
  `isis-report diff before.json after.json --format html` (or `csv`/`json`/
  `markdown`) to guard payload or locale refactors and check totals, RTL, empty
  states and missing fields (`hide_if_missing`).
- [ ] **Validate conformance.** For archival or accessible reports add the
  profile flags (`--pdf-a 3b`, `--pdf-ua`, `--pdf-ua-2`, `--attach`,
  `--factur-x`) and run veraPDF; see [PDF conformance](pdf-conformance.md) for
  the accepted combinations. Use `isis-report structure report.pdf --json` to
  inspect tagging and `inspect` for encryption.
- [ ] **Wire delivery and secure it.** Keep passwords in environment variables
  (`--user-password-env`/`--owner-password-env`, or `--password-env` for
  inspection), sign with `isis-report sign`/`verify` only when an origin seal is
  required (not PAdES), and render in CI with the GitHub Action or the GHCR
  container. Never load templates from untrusted sources or payload-provided
  paths/URLs.
- [ ] **Decommission.** Keep the legacy JRXML/Jasper server read-only until a
  full reporting cycle matches, then archive `.jrxml` files and scheduled jobs
  and remove their credentials.

## Security

JRXML expressions are code and run inside the JVM. Here, payload data is
untrusted and escaped, and templates are MiniJinja with HTML autoescape: see the
[security model](security-model.md). Never load templates from an untrusted
source.
