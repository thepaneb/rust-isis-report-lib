# GitHub Action

Composite action that installs the `isis-report` CLI and renders a payload.

```yaml
- uses: thepaneb/rust-isis-report-lib/action@v0.11.0
  with:
    payload: demo/board_pack.json
    output: out/board_pack.pdf
    format: pdf
    args: --pdf-ua
```

## Inputs

| Input | Required | Default | Description |
| --- | --- | --- | --- |
| `payload` | yes | - | Payload file (JSON, TOON, JSONL or CSV) |
| `output` | yes | - | Rendered file path |
| `format` | no | `pdf` | `pdf`, `html`, `csv`, `text` or `xlsx` |
| `input-format` | no | inferred | `json`, `jsonl`, `csv` or `toon` |
| `version` | no | latest supported | Crate version installed when the CLI is missing |
| `args` | no | - | Extra arguments for `isis-report generate` |

## Outputs

- `output` - the rendered file path.

## Notes

- The action runs on Linux, macOS and Windows runners through `bash`.
- PDF output needs Chromium/Chrome on the runner; `ubuntu-latest` already has
  it. Install it with `browser-actions/setup-chrome` on other runners.
- The CLI is installed with `cargo install` only when it is not already on
  `PATH`, and the Rust cache keeps later runs fast.
- Pin the action to a release tag (`@v0.11.0`) instead of `@main`.

A complete workflow example is in [example.yml](example.yml).
