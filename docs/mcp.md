# MCP server

The `mcp` feature builds `isis-report-mcp`, a small
[Model Context Protocol](https://modelcontextprotocol.io) server over stdio. It
wraps the library so an agent can render reports without spawning the CLI:

| Tool | Arguments | Result |
| --- | --- | --- |
| `render_html` | `payload` (JSON string) | the report HTML |
| `render_text` | `payload` | the visible-only plain-text export |
| `generate_csv` | `payload` | CSV text |
| `generate_markdown` | `payload` | GitHub-flavored Markdown text |
| `generate_json` | `payload` | JSON dataset document |
| `generate_jsonl` | `payload` | JSON Lines rows |
| `render_chart` | `spec` (chart spec object) | the chart SVG |
| `validate_payload` | `payload`, optional `template_name`, `template_dir`, `max_rows`, `max_bytes` | consolidated JSON report (validity, payload summary, effective limits, template variables/unknown variables, errors) |
| `diff_payloads` | `left`, `right`, optional `format` | unified diff of the rendered outputs (or `identical`) |
| `export_xlsx` | `payload` | base64-encoded `.xlsx` workbook (`xlsx` feature) |
| `write_parquet` | `payload`, optional `table` | base64-encoded Parquet file (`parquet` feature) |
| `qr_code` | `value`, optional `scale`, `border`, `dark`, `light`, `error` | SVG QR code (`barcode` feature) |
| `payload_schema` | - | the payload JSON Schema |

The transport is newline-delimited JSON-RPC on stdin/stdout: one message per
line. The server implements `initialize`, `ping`, `tools/list`, `tools/call`,
`resources/list`, `resources/read`, `prompts/list` and `prompts/get`; unknown
methods return a `-32601` error and unknown resources/prompts `-32602`.
`initialize` advertises the `tools`, `resources` and `prompts` capabilities.

## Resources and prompts

| Resource URI | Contents |
| --- | --- |
| `isis-report://skill` | the bundled agent skill (`SKILL.md`, Markdown) |
| `isis-report://payload-schema` | the report payload JSON Schema |

| Prompt | Arguments | Purpose |
| --- | --- | --- |
| `render_report` | `format` (optional, default `html`) | guides an agent to read the skill/schema, build a payload and call the matching tool |

## Install and configure

```console
cargo install isis-report-lib --features mcp
```

Point an MCP client at the binary:

```json
{
  "mcpServers": {
    "isis-report": {
      "command": "isis-report-mcp"
    }
  }
}
```

## Notes

- No network access is needed or performed by the server.
- Payloads are untrusted: they go through the same validation as the library,
  and a bad payload comes back as a tool error (`isError: true`) with a clear
  message.
- `validate_payload` lints the selected template as well as the payload (the
  bundled template by default, auto-selecting `sections.jinja` for sections
  payloads). Optional `template_dir` reads templates from a trusted local
  directory; unknown variables, limit errors and template failures are returned
  together in one JSON report.
- The PDF backend is not exposed by the MCP tools.
- `export_xlsx` and `write_parquet` are listed only when the server is built
  with the `xlsx` / `parquet` features; their results are base64 text.
- `qr_code` is listed only when the server is built with the `barcode` feature
  (`cargo install isis-report-lib --features mcp,barcode`). It accepts `scale`,
  `border`, `dark`, `light` and `error` (`l`/`m`/`q`/`h`) and returns SVG text.
