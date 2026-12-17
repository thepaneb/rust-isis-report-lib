# Playground

A static page that runs `isis-report-lib` in the browser through the wasm
bindings (`wasm` feature): paste a JSON payload and render HTML, text, CSV or
XLSX locally, with no server.

## Build the wasm package

`pkg/` is generated and gitignored. Build it from the crate directory:

```console
cd crates/isis-report-lib
cargo build --release --target wasm32-unknown-unknown --features wasm,xlsx
wasm-bindgen --target web --out-dir ../../playground/pkg \
  ../target/wasm32-unknown-unknown/release/isis_report_lib.wasm
```

`wasm-pack` is the usual tool, but 0.15 passes `--out-dir` to `cargo build`,
which recent Cargo rejects; `wasm-bindgen` directly works. Use the debug profile
if you want a faster build (a much larger `.wasm`).

## Serve it

The module imports the wasm package, so it needs an HTTP origin:

```console
python -m http.server 8765 --directory playground
```

Then open <http://localhost:8765/>.

## Notes

- The page needs the `getrandom`/`chrono` JavaScript glue that wasm-bindgen
  generates for the wasm target.
- XLSX needs the `wasm` feature of `rust_xlsxwriter` (enabled for the wasm
  target in `Cargo.toml`); without it the writer panics on `SystemTime::now()`.
