# Spike: a wasm target for the browser-free outputs

Status: evaluated, not implemented. The core compiles for
`wasm32-unknown-unknown`; a wrapper and runtime glue are the remaining work.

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
