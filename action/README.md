# GitHub Action

Composite action that installs the `isis-report` CLI and renders a payload.

```yaml
- uses: thepaneb/rust-isis-report-lib/action@v2.0.0
  with:
    payload: demo/board_pack.json
    output: out/board_pack.pdf
    format: pdf
    args: --pdf-ua
```

## Inputs

| Input | Required | Default | Description |
| --- | --- | --- | --- |
| `payload` | yes | - | Payload file (JSON, TOON, JSONL, CSV or Markdown) |
| `output` | yes | - | Rendered file path |
| `format` | no | `pdf` | `pdf`, `html`, `csv`, `text`, `xlsx`, `markdown`, `json` or `jsonl` |
| `input-format` | no | inferred | `json`, `jsonl`, `csv`, `toon` or `markdown` |
| `version` | no | `2` | Crate version installed when the CLI is missing |
| `args` | no | - | Extra arguments for `isis-report generate` |

## Outputs

- `output` - the rendered file path.

## Notes

- The action runs on Linux, macOS and Windows runners through `bash`.
- PDF output needs Chromium/Chrome on the runner; `ubuntu-latest` already has
  it. Install it with `browser-actions/setup-chrome` on other runners.
- The CLI is installed with `cargo install` only when it is not already on
  `PATH`, and the Rust cache keeps later runs fast.
- Pin the action to a release tag (`@v2.0.0`) instead of `@main`.
- Parquet output is not enabled in the default `cli` feature set; use the CLI
  built with `cli,parquet` when you need `--format parquet`.

A complete workflow example is in [example.yml](example.yml).
