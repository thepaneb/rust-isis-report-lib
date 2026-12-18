# Upgrading from 1.x to 2.0

`2.0.0` is the first major release after the `1.0` contract. It changes the
public shape of the crate in two ways, both planned in
[plan-2.0](plan-2.0.md): module paths are no longer public API, and the error
variants carry a structured payload.

## What breaks

### 1. Module paths

The crate root is now the only curated contract. These modules are
`pub(crate)` and their paths no longer resolve:

`api`, `charts`, `codes`, `crosstab`, `error`, `export`, `formatting`,
`layout`, `logging`, `media`, `options`, `payload`, `pdf`, `pyops`, `rendering`,
`report`, `service`, `text`, `toon`, `value`.

The items themselves are still reachable through the root re-exports:

```rust
// 1.x
use isis_report_lib::formatting::format_value;
use isis_report_lib::value::Value;

// 2.0
use isis_report_lib::{format_value, Value};
```

Public modules that remain: `cli`, `inputs`, `pades`, `pdf_backend`, `signing`,
`wasm` and `python`.

A few items that were only reachable through the hidden modules are gone; the
changelog lists them. The helpers worth keeping moved to the root
(`inline_css_document`, `color_scale_fill`, `scale_fill`, `color_domain`,
`sanitize_html`, `sanitize_text`, `wrap_report_text`, `PREAMBLE`, `FOOTER`,
`log_value`, `log_value_with_limit`, `MAX_LOG_FIELD`).

### 2. Error payloads

`Error` keeps its variant names, but `Payload`, `Layout`, `Option`, `Template`,
`Pdf` and `Signature` now hold a [`Detail`] instead of a `String`:

```rust
// 1.x
match error {
    Error::Payload(message) => eprintln!("bad payload: {message}"),
    other => return Err(other),
}

// 2.0
match error {
    Error::Payload(detail) => eprintln!("bad payload: {} ({:?})", detail.message, detail.field),
    other => return Err(other),
}
```

- `Display` output is unchanged: `Detail` renders its message.
- The constructors (`Error::payload(msg)`, `Error::option(msg)`, ...) are
  unchanged and build a `Detail` with no field.
- New `*_field` constructors (`payload_field`, `layout_field`, `option_field`,
  `template_field`, `pdf_field`, `signature_field`) attach the field name, and
  many validation errors now set it.

## What does not change

- Payload shapes, layout semantics, outputs (HTML, CSV, text, XLSX, PDF) and
  conformance profiles.
- Feature flags and the MSRV (Rust 1.89).
- The CLI commands and flags.
- The origin/integrity signature seal.

## Migration checklist

1. Replace `isis_report_lib::<module>::` imports with the root path; your
   compiler lists every broken path.
2. Update matches on `Error` variants that read the string payload: use
   `detail.message` and `detail.field`.
3. Run `cargo semver-checks` against the last 1.x release to see the intentional
   breaks.
4. Keep the MSRV at Rust 1.89 or newer.

If a migration step is missing from this guide, open an issue with the code that
fails to compile.
