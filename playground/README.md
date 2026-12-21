# Playground

A static page that runs `isis-report-lib` in the browser through the wasm
bindings (`wasm` feature): paste a JSON payload and render HTML, text, CSV,
Markdown, JSON, JSONL or XLSX locally, with no server.

## Build the wasm package

`pkg/` is generated and gitignored. `build.sh` runs cargo and `wasm-bindgen`
and writes the npm metadata:

```console
./playground/build.sh          # web target (the playground)
./playground/build.sh nodejs   # node target (playground/smoke.js)
```

`wasm-pack` is the usual tool, but 0.15 passes `--out-dir` to `cargo build`,
which recent Cargo rejects; `wasm-bindgen` directly works. Set `WASM_BINDGEN` to
the executable when it is not on PATH.

## Publish to npm

`playground/package.json` is copied into `pkg/` by the script, so the package is
ready to publish:

```console
./playground/build.sh
cd playground/pkg
npm publish
```

The Node smoke test (after a `nodejs` build):

```console
node playground/smoke.js
```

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
