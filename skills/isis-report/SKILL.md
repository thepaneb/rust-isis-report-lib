---
name: isis-report
description: Generate tabular reports (PDF, HTML, XLSX, CSV, Markdown, JSON/JSONL, text, Parquet) with isis-report-lib. Use when the task involves building a report, invoice, board pack, cross-tab, PDF/A or PDF/UA output, Factur-X, validating or diffing report payloads, or turning JSON/CSV/Parquet/Excel data into a document.
---

# isis-report

`isis-report-lib` turns one declarative JSON payload into HTML, PDF, XLSX, CSV,
plain text, Markdown, JSON/JSONL or Parquet. The CLI is `isis-report`; the Rust
crate is `isis-report-lib`. PDF output needs a local Chrome or Chromium (`CHROME`
sets its path if it is not in a default location).

## Install the CLI

```console
cargo install isis-report-lib --features cli
# add Parquet output:
cargo install isis-report-lib --features cli,parquet
```

The `mcp` feature builds the stdio server `isis-report-mcp`.

## Payload shape

```json
{
  "meta": {"title": "Sales", "locale": "en-US", "currency": "USD"},
  "layout": {
    "product": {"label": "Product", "format_mask": "str"},
    "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
  },
  "data": [{"product": "Pen", "total": 12.5}]
}
```

- `layout` describes columns; a nested object is a group or a detail list.
- `aggregate` is one of `sum`, `count`, `avg`, `min`, `max`, `median`,
  `distinct`.
- `format_mask`: named masks (`str`, `int`, `float`, `percent`, `currency`,
  `date`, `bool`, `sparkline`) or literal Babel patterns (`#,##0.00`, `MM/yy`).
  `rounding` selects Decimal rounding (`half_even` default, `half_up`, ...);
  `decimal: true` forces exact `Decimal` aggregation and running balances
  (explicit `false` keeps floats).
- Field options include `hide_if_missing`, `markdown`, `tooltip`/`tooltip_field`,
  `spanner`, `width`, `visible`/`visible_when`, `cell_rules`, `color_scale`,
  `data_bar` and `footnote`.
- Instead of `layout` + `data`, pass `sections`: `table`, `text`, `kpi`,
  `chart`, `image`, `toc`, `crosstab` and `html`. Chart kinds include `bar`,
  `line`, `area`, `scatter`, `pie`/`donut`, `gauge`, `stacked`, `heatmap`,
  `radar`, `waterfall`, `treemap`, `funnel`, `bullet`, `boxplot` and
  `histogram`; native XLSX charts also accept `x_title`, `y_title`, `width`,
  `height`, `style` and `legend`.
- `meta` keys include `title`, `sub_title`, `company`, `locale`, `currency`,
  `direction` (`ltr`/`rtl`), `page` (`size`, `orientation`, `margins`),
  `summary_side`, `limits`, `accent_color`, `logo`, `watermark`, `style` and
  `theme`. `meta.theme` accepts `default`, `mono`, `forest`, `sunset`, `ocean`,
  `slate` or `midnight`, or a partial token object (`brand_color`, `strips`,
  `header_contrast`, `font`) merged over the defaults; `meta.accent_color` still
  wins. Theme tokens apply to HTML and the XLSX header brand fill. `meta.style`
  styles `header`, `title`, `subtitle` and `summary` with `color`/`background`
  (`#rgb`/`#rrggbb`) and boolean `bold`/`italic` in HTML and XLSX.

## Common commands

```console
isis-report generate report.json -o report.pdf
isis-report generate report.json --format xlsx -o report.xlsx
isis-report generate report.json --format csv --bom -o report.csv
isis-report generate report.json --format markdown -o report.md
isis-report generate report.json --format json -o report-data.json
isis-report generate report.json --format parquet -o report.parquet
isis-report render report.json --format html -o report.html
isis-report validate report.json --json
isis-report diff before.json after.json --format html
isis-report chart chart-spec.json -o chart.svg
isis-report qr "https://example.com/order/42" -o qr.svg
isis-report structure report.pdf --json
isis-report schema --output schema.json
isis-report lint tabular.jinja --input report.json
isis-report init my-report
isis-report init sales --from data.csv --sample-rows 10
isis-report serve report.json --open --watch
isis-report skill --output SKILL.md
isis-report generate report.json -o report.pdf --pdf-a 3b --attach data.csv
isis-report generate report.json -o invoice.pdf --factur-x factur-x.xml
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
```

- `--format` accepts `pdf`, `xlsx`, `csv`, `html`, `text`, `markdown`, `json`,
  `jsonl` and `parquet` (the last requires the `parquet` feature). Inputs are
  detected from `.json`, `.jsonl`, `.toon`, `.csv`, `.md`/`.markdown` or an
  explicit `--input-format`; stdin requires `--input-format`.
- `isis-report diff` compares `html`, `csv`, `text`, `markdown`, `json` or
  `jsonl` and exits 0 when identical, 1 when different.
- `isis-report validate` checks the payload, quotas and selected template
  (`--template-dir`/`--template-name`) and returns a consolidated JSON report
  with `--json` (payload summary, effective limits, template variables/unknown
  variables and errors); `isis-report lint` checks a template against a payload.
- `init --from <file>` infers `payload.json` from a CSV, Parquet or Excel data
  file (flat layout with labels/format masks and up to 5 sample rows; `--sheet`
  for Excel, `--sample-rows N`; Parquet/Excel require the `parquet`/`excel`
  features).
- `isis-report qr <value>` (alias `barcode`) writes a QR SVG with `--scale`,
  `--border`, `--dark`, `--light`, `--error` (`l`/`m`/`q`/`h`) and `--output`;
  `-` reads the value from stdin. The `cli` feature enables `barcode`.
- Custom templates: layer files with `--template-dir`; the bundled
  `components.jinja` provides `cover`, `signature_block`, `disclaimer` and
  `kpi_grid` macros.
- XLSX flags: `--reproducible`, `--excel-table`, `--totals-formula`,
  `--merge-title`, `--native-sparklines`.
- PDF flags: `--pdf-ua`, `--pdf-ua-2`,
  `--pdf-a <1a|1b|2a|2b|2u|3a|3b|3u|4|4e|4f>`, `--attach <path>`,
  `--user-password-env`/`--owner-password-env`, `--permissions`,
  `--author`, `--subject`, `--keywords`, `--allowed-hosts`, `--debug-dir`,
  `--factur-x <xml>`.
- Always confirm flags with `isis-report <command> --help`: it is the source of
  truth for the installed version.

## MCP server

`isis-report-mcp` speaks MCP over stdio and exposes `render_html`, `render_text`,
`generate_csv`, `generate_markdown`, `generate_json`, `generate_jsonl`,
`render_chart`, `diff_payloads`, `validate_payload`, `export_xlsx` and
`write_parquet`, plus the `isis-report://skill` and
`isis-report://payload-schema` resources and the `render_report` prompt.
`validate_payload` accepts optional `template_name`, `template_dir`, `max_rows`
and `max_bytes` arguments and returns one consolidated JSON report. `qr_code`
is available when built with the `barcode` feature and accepts `value`, optional
`scale`, `border`, `dark`, `light` and `error`.

## Guardrails

- Passwords only through environment variables, never as arguments.
- Images and logos are `data:image/...;base64` URIs; paths and URLs are never
  read from a payload.
- The renderer blocks outbound network by default; `--allowed-hosts` is the only
  way to allow it, and it never comes from the payload.
- Validate the payload first: `isis-report validate` / `isis-report schema`, and
  invalid input fails closed with a clear message.
- For a real PDF signature use `--pades` paths only if the installed CLI lists
  them; the default `sign`/`verify` commands write an origin seal, not a PAdES
  signature.

## References

- `references/book.md` - the documentation site pages (migration toolbox,
  cookbook, gallery, MCP, PDF conformance, migration guides, parity, API
  stability).
- `references/examples.md` - small working payloads to adapt.
