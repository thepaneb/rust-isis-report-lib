# Migration toolbox

A single index of the local tools that help move a report pipeline to
`isis-report-lib`: scaffold a project, validate payloads, preview HTML, compare
outputs, inspect PDFs, render charts, and expose the library to agents or CI.
Everything runs locally and fails closed on invalid input; run
`isis-report <command> --help` for the options of the installed version.

## At a glance

| Task | Tool or command | Details |
| --- | --- | --- |
| Scaffold a project | `isis-report init [dir] [--from <file>] [--force]` | Writes `payload.json` (optionally inferred from CSV/Parquet/Excel data), `templates/report.jinja` and `README.md` |
| Print the payload JSON Schema | `isis-report schema [--output schema.json]` | Schema for the `meta` + `layout`/`sections` + `data` contract |
| Validate payload, template and quota limits | `isis-report validate <input> [--json] [--template-dir DIR --template-name NAME]` | Consolidated report with payload summary, effective limits, template variables/unknown variables and errors |
| Preview HTML live | `isis-report serve <input> [--open] [--watch] [--port N]` | Binds to `127.0.0.1`; `--watch` reloads when input or templates change |
| Lint a custom template | `isis-report lint <template> --input <payload> [--template-dir DIR]` | Reports variables and unknown names |
| Compare two payloads | `isis-report diff <left> <right> [--format ...] [--context N]` | Unified diff of HTML, CSV, text, Markdown, JSON or JSONL |
| Render a chart spec | `isis-report chart <spec.json> [-o chart.svg]` | Any supported chart kind, independent of a report; `-` reads stdin |
| Generate a QR code | `isis-report qr <value> [-o qr.svg]` | SVG QR code (`barcode` feature, enabled by `cli`); `--scale`, `--border`, `--dark`, `--light`, `--error l/m/q/h`; `-` reads stdin |
| Inspect PDFs | `isis-report inspect` / `structure` | Encryption/permissions and the structure tree (roles, alt text, MCIDs) |
| Print the agent skill | `isis-report skill [--output SKILL.md]` | Bundled `SKILL.md` for coding assistants |
| MCP server | `isis-report-mcp` (`mcp` feature) | [MCP server](mcp.md) |
| Render in CI | GitHub Action or GHCR container | [Action README](https://github.com/thepaneb/rust-isis-report-lib/blob/main/action/README.md) |

## Scaffold and describe

```console
isis-report init my-report
cd my-report
isis-report generate payload.json -o report.pdf --template-dir templates --template-name report.jinja
isis-report schema --output schema.json
```

To infer `payload.json` from a real data file instead:

```console
isis-report init sales --from data.csv --sample-rows 10
```

`init --from data.csv` (or `.parquet`/`.xlsx`) infers `payload.json` from a real
data file: the title comes from the filename, the flat `layout` gets labels and
format masks (`str`, `int`, `float`, `bool`, `date`) and up to five sample rows
are embedded (`--sample-rows N`; `--sheet NAME` selects an Excel sheet and
`--delimiter CHAR` the CSV delimiter). Parquet and Excel input require the
`parquet`/`excel` features (`--features cli,parquet,excel`); CSV works with the
standard CLI. `init` refuses to overwrite existing files unless `--force` is
passed. Use `isis-report skill` to print the payload contract, masks, options
and guardrails for an agent.

## Validate and preview

`validate` checks the payload shape, quotas, required fields and the selected
template; sections payloads auto-select `sections.jinja` when the default
`tabular.jinja` is kept. `--template-dir` layers custom templates and
`--template-name` selects one. Pass `--json` for CI: the consolidated report
contains `valid`, the payload summary, effective `limits`, `template` (`name`,
`valid`, `variables`, `unknown_variables`) and `errors`, including template
findings and payload failures. Other flags are `--max-rows`, `--max-bytes`,
`--unlimited`, `--delimiter` and `--input-format` (auto-detected from `.json`,
`.jsonl`, `.toon`, `.csv`, `.md` or `.markdown` files). Validation failures
exit 1; `--json` still returns the report with `valid: false`.

```console
isis-report validate report.json --json
isis-report validate report.json --template-dir templates --template-name report.jinja --json
isis-report validate rows.csv --max-rows 10000
isis-report serve report.json --open --watch
```

`serve` re-renders the HTML on every request and reloads the browser when the
input or templates change.

## Compare, lint and inspect

```console
isis-report diff before.json after.json --format html
isis-report diff left.json right.json --format csv --context 5
isis-report lint tabular.jinja --input report.json
isis-report chart chart-spec.json -o chart.svg
cat chart-spec.json | isis-report chart - > chart.svg
isis-report qr "https://example.com/order/42" --scale 4 --border 2 --error m -o qr.svg
isis-report inspect report.pdf --json
isis-report structure report.pdf --json
```

- `diff` exits 0 when the rendered outputs are identical, 1 when they differ,
  and prints a line-based unified diff; `--format` accepts `html`, `csv`, `text`,
  `markdown`, `json` and `jsonl`.
- `lint` checks template syntax and lists variables and unknown names.
- `chart` renders any chart spec (`kind`, `labels`/`values`, `series`, ...) to
  SVG; `-` reads the spec from stdin.
- `qr` (alias `barcode`) renders a QR code as SVG with `--scale`, `--border`,
  `--dark`, `--light` and `--error` (`l`/`m`/`q`/`h`); `-` reads the value from
  stdin. The `cli` feature enables `barcode`; the MCP server exposes `qr_code`
  when built with `barcode`.
- `inspect` reports encryption, cipher, version, key length and permissions;
  `structure` dumps roles, alt text and MCIDs. Encrypted PDFs take passwords
  only through `--password-env VAR`.

## MCP server

```console
cargo install isis-report-lib --features mcp
```

`isis-report-mcp` speaks MCP over stdio and exposes `render_html`,
`render_text`, `generate_csv`, `generate_markdown`, `generate_json`,
`generate_jsonl`, `render_chart`, `validate_payload`, `diff_payloads`,
`export_xlsx`, `write_parquet`, `qr_code` (with `barcode`) and `payload_schema`,
plus the `isis-report://skill` and `isis-report://payload-schema` resources and
the `render_report` prompt. Point a client at the binary:

```json
{
  "mcpServers": {
    "isis-report": {
      "command": "isis-report-mcp"
    }
  }
}
```

Build with `--features mcp,xlsx,parquet` to enable `export_xlsx` and
`write_parquet`. See [MCP server](mcp.md) for arguments and notes.

## GitHub Action and container

```yaml
steps:
  - uses: actions/checkout@v4
  - uses: thepaneb/rust-isis-report-lib/action@v2.0.0
    with:
      payload: reports/board.json
      output: out/board.pdf
      format: pdf
      args: --pdf-a 3b
  - uses: actions/upload-artifact@v4
    with:
      name: board-pack
      path: out/board.pdf
```

The Action inputs are `payload` (required), `output` (required), `format`
(`pdf` by default, or `html`, `csv`, `text`, `xlsx`, `markdown`, `json` or
`jsonl`), `input-format` (when it cannot be inferred), `version` (crate version
to install when the CLI is not on `PATH`, default `2`) and `args` (extra
`isis-report generate` flags). It runs on Linux, macOS and Windows runners via
`bash` and installs the CLI with `cargo install` only when missing. PDF output
needs Chromium/Chrome; `ubuntu-latest` already has it. See the
[Action README](https://github.com/thepaneb/rust-isis-report-lib/blob/main/action/README.md)
and the [example workflow](https://github.com/thepaneb/rust-isis-report-lib/blob/main/action/example.yml).

The GHCR image ships the CLI with Chromium and runs as a non-root user:

```console
docker run --rm -v "$PWD:/data" ghcr.io/thepaneb/rust-isis-report-lib:2.0.0 \
  generate report.json -o report.pdf --pdf-a 3b
```

## Suggested migration sequence

1. **Model the payload.** Start with `isis-report init` (or
   `isis-report init --from data.csv`) or map your existing template/data source
   to `meta` + `layout`/`sections` + `data`; use `isis-report schema` as the
   reference.
2. **Validate early.** Run `isis-report validate payload.json --json` in CI
   before rendering; keep passwords out of payloads and arguments.
3. **Preview and iterate.** Use `serve --watch` while editing the payload or a
   custom template (`components.jinja` is bundled), and `lint` for templates.
4. **Compare refactors.** Run the diff with `--format html` (`isis-report diff
   before.json after.json --format html`; or `csv`/`json`/`markdown`) to catch
   unintended output changes.
5. **Produce every output.** Use `isis-report generate` with the required
   `--format`; add `--pdf-a`, `--pdf-ua`/`--pdf-ua-2`, `--attach` or
   `--factur-x` where needed and validate PDF conformance with veraPDF (see
   [PDF conformance](pdf-conformance.md)).
6. **Ship and archive.** Sign with `sign`/`verify` only if an origin seal is
   required (it is not PAdES), automate rendering with the Action or container,
   and archive the old template only after a full reporting cycle matches.

## References

- [Python migration guide](migration-python.md)
- [JasperReports migration](jasper-migration.md)
- [Coming from ReportLab or WeasyPrint](coming-from-reportlab-weasyprint.md)
- [PDF conformance](pdf-conformance.md)
- [MCP server](mcp.md)
- [Cookbook](cookbook.md)
- [Security model](security-model.md)
