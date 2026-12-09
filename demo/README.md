# Demo board pack

A composed report that exercises tables, KPIs, text, charts, a crosstab and a
table of contents, used by the [gallery](../docs/gallery.md).

## Files

- `board_pack.json` - the payload (sections, `en-US`, USD).

## Render it

From the repository root, with the CLI installed or via `cargo run`:

```console
cargo run -p isis-report-lib --features cli -- generate demo/board_pack.json -o demo/out/board_pack.pdf
cargo run -p isis-report-lib --features cli -- generate demo/board_pack.json --format html -o demo/out/board_pack.html
cargo run -p isis-report-lib --features cli -- generate demo/board_pack.json --format csv -o demo/out/board_pack.csv
cargo run -p isis-report-lib --features cli -- generate demo/board_pack.json --format xlsx -o demo/out/board_pack.xlsx
```

Add `--pdf-ua` for the tagged, accessible PDF variant, or `--pdf-a 4e --attach demo/board_pack.json`
for a PDF/A-4e archive with the payload embedded.

`demo/out/` is ignored by git; the committed outputs shown in the gallery live
in `docs/assets/gallery/`.
