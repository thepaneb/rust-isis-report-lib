---
name: isis-report
description: Generate tabular reports (PDF, HTML, XLSX, CSV, text) with isis-report-lib. Use when the task involves building a report, invoice, board pack, cross-tab, PDF/A or PDF/UA output, Factur-X, or turning JSON/CSV/Parquet/Excel data into a document.
---

# isis-report

`isis-report-lib` turns one declarative JSON payload into HTML, PDF, XLSX, CSV or
plain text. The CLI is `isis-report`; the Rust crate is `isis-report-lib`.

## Install the CLI

```console
cargo install isis-report-lib --features cli
```

PDF output needs a local Chrome or Chromium. Set `CHROME` to its path if it is
not in a default location.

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
  `date`, `bool`, `sparkline`) or literal patterns (`#,##0.00`, `MM/yy`).
- Instead of `layout` + `data`, pass `sections`: `table`, `text`, `kpi`,
  `chart`, `image`, `toc`, `crosstab` and `html`.
- `meta` keys include `title`, `sub_title`, `company`, `locale`, `currency`,
  `direction` (`ltr`/`rtl`), `page` (`size`, `orientation`, `margins`),
  `summary_side`, `limits`, `accent_color`, `logo`, `watermark`.

## Common commands

```console
isis-report generate report.json -o report.pdf
isis-report generate report.json --format xlsx -o report.xlsx
isis-report generate report.json --format csv --bom -o report.csv
isis-report render report.json --format html -o report.html
isis-report generate report.json -o report.pdf --pdf-a 3b --attach data.csv
isis-report generate report.json -o invoice.pdf --factur-x factur-x.xml
isis-report lint tabular.jinja --input report.json
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
```

PDF flags: `--pdf-ua`, `--pdf-ua-2`,
`--pdf-a <1a|1b|2a|2b|2u|3a|3b|3u|4|4e|4f>`, `--attach <path>`,
`--user-password-env`/`--owner-password-env`, `--permissions`,
`--author`, `--subject`, `--keywords`, `--allowed-hosts`, `--debug-dir`.
Always confirm flags with `isis-report <command> --help`: it is the source of
truth for the installed version.

## Guardrails

- Passwords only through environment variables, never as arguments.
- Images and logos are `data:image/...;base64` URIs; paths and URLs are never
  read from a payload.
- The renderer blocks outbound network by default; `--allowed-hosts` is the only
  way to allow it, and it never comes from the payload.
- Validate the payload first: `isis-report schema` prints its JSON Schema, and
  invalid input fails closed with a clear message.
- For a real PDF signature use `--pades` paths only if the installed CLI lists
  them; the default `sign`/`verify` commands write an origin seal, not a PAdES
  signature.

## References

- `references/book.md` - the documentation site pages (cookbook, PDF
  conformance, migration guides, API stability).
- `references/examples.md` - small working payloads to adapt.
