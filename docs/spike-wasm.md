# Spike: a wasm target for the browser-free outputs

Status: evaluated and partially implemented. The core compiles for
`wasm32-unknown-unknown` and the wrapper exists; packaging the JS module is the
remaining work.

## What was tested

```console
rustup target add wasm32-unknown-unknown
$env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
cargo check -p isis-report-lib --target wasm32-unknown-unknown `
  --no-default-features --features "getrandom/wasm_js,<feature>"
```

## Results

| Feature set | wasm32-unknown-unknown |
| --- | --- |
| none | **OK** |
| `schema` (default) | **OK** |
| `xlsx` | **OK** |
| `email` | **OK** |
| `sign` | **OK** |
| `cli` (pulls `pdf`) | **fails**: mio/tokio net are not supported on this target |

So the browser-free surface (HTML, CSV, text, XLSX, email CSS inlining and the
signature seal) is wasm-compatible at compile time. The PDF backend is the only
hard blocker, and it already sits behind the `pdf` feature.

## Blockers and caveats

1. **`getrandom`**: version 0.3 refuses to build for this target unless the
   `wasm_js` feature is enabled *and* the consuming build passes
   `--cfg getrandom_backend="wasm_js"`. At runtime it expects JavaScript glue
   (`crypto.getRandomValues`). The workspace dependency would need the feature
   and the crate a `[target.'cfg(target_arch = "wasm32")']` dependency block.
2. **`chrono`**: `Local::now()` (`payload.rs`, the default `printed_at`) and
   `Utc::now()` (`signing.rs`) panic on this target unless the `wasmbind`
   feature is enabled (which pulls `js-sys`/`wasm-bindgen`). A wasm build must
   either enable it or avoid `now()` on wasm.
3. **Filesystem and time APIs**: file-based inputs (`from_json(path)`, template
   directories) compile but fail at runtime; only in-memory/reader APIs make
   sense. Nothing in the browser-free path needs `std::time`.
4. **No entry point yet**: the crate exports plain Rust functions. A wasm target
   needs a small `wasm` feature (or a separate crate) with `wasm-bindgen`
   wrappers such as `render_html(payload) -> String`,
   `generate_csv(payload) -> String`, `render_text(payload) -> String` and
   `generate_xlsx(payload) -> Vec<u8>`, plus a way to accept JSON payloads.
5. **Testing**: `wasm-bindgen-test` under Node covers the wrappers; the native
   suite already covers the logic.

## Recommendation

Feasible for HTML, CSV, text, XLSX, email and signing, with a dedicated wrapper
crate and JavaScript glue for randomness and time. Not worth adding to CI until
the wrapper exists; the PDF path stays native.

## Implemented

The `wasm` feature now ships the wrapper in `src/wasm.rs` (compiled only for
`wasm32`), exposing JSON-in/JSON-out bindings:

| JS name | Rust export | Output |
| --- | --- | --- |
| `renderHtml` | `wasm::render_html` | intermediate HTML |
| `renderText` | `wasm::render_text` | visible-only, sanitized text |
| `generateCsv` | `wasm::generate_csv` | CSV text (`delimiter`, `bom`) |
| `generateMarkdown` | `wasm::generate_markdown` | GitHub-flavored Markdown text |
| `generateJson` | `wasm::generate_json` | JSON dataset document |
| `generateJsonl` | `wasm::generate_jsonl` | JSON Lines rows |
| `generateXlsx` | `wasm::generate_xlsx` | XLSX bytes (with the `xlsx` feature) |
| `payloadSchema` | `wasm::payload_schema` | payload JSON Schema |

Errors are thrown as JS exceptions with the error message. The crate builds a
valid `cdylib` for the target (77 KB debug on the first build) and the CI job
`wasm32 check` keeps it compiling and runs the `wasm-bindgen-test` suite under
Node (`wasm-pack test --node`), which covers the HTML/text/CSV/Markdown/JSON/
JSONL bindings and the schema. `playground/build.sh` (or
`wasm-pack build --target web --features wasm`) produces the JS package; the
consuming page still needs the `getrandom`/`chrono` JavaScript shims described
above.
