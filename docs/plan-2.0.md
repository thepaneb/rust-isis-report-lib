# Plan for 2.0: a curated surface and typed errors

The 1.x contract freezes the API: nothing public can disappear before a major
release. This page is the plan for that major release, and for the preparatory,
non-breaking steps that can ship in 1.x first.

## Goals

- The crate root becomes the only curated contract; module paths stop being
  public API.
- `Error` variants carry structured payloads instead of only strings.
- No change to documented behavior: the same payloads produce the same output.

## Where we are

`parity/public-api.txt` records **537 public items** (CI fails when it
changes). Per module:

| Module | Items | Module | Items |
| --- | ---: | --- | ---: |
| `pdf` | 91 | `service` | 20 |
| `payload` | 54 | `layout` | 19 |
| root re-exports (`lib`) | 47 | `pdf_backend` | 14 |
| `report` | 40 | `signing` | 13 |
| `formatting` | 35 | `options` | 12 |
| `inputs` | 30 | `error` | 11 |
| `value` | 23 | `export` | 9 |
| `api` | 22 | `pdf_attachments` | 8 |
| `pyops` | 22 | `media`, `charts`, `rendering` | 7 each |
| `cli` | 21 | `text`, `wasm`, `crosstab` | 5 each |
| | | `toon` 4, `logging` 3, `pades` 3 | |

Most of those items are also re-exported from the crate root: the module
paths are a second, uncurated door to the same API.

## Part 1: hiding the non-curated surface

### Tiers

1. **Module paths that duplicate the root re-exports** (`pdf`, `formatting`,
   `payload`, `value`, `options`, ...): keep the types, stop exporting the
   modules.
2. **Internal helpers documented nowhere in the book** (`pyops` 22, `service`
   20, `layout` 19, `export` 9, `media`/`rendering` internals): hide them.
3. **Keep public:** the root re-exports, the `inputs` adapters, `signing`,
   `pades`, the CLI types the binary needs, and the `wasm`/`python` bindings.

### Process (1.x prep, then 2.0)

1. **In 1.x (non-breaking):** mark every non-curated item
   `#[doc(hidden)]` and `#[deprecated(since = "x.y.z", note = "use the crate root; this path is hidden in 2.0")]`.
   The support page already promises one minor of deprecation before removal.
   One finding: `#[deprecated]` on a module the crate itself uses produces 117
   warnings inside the crate (`clippy -D warnings` fails), and `#[doc(hidden)]`
   fails `cargo semver-checks` (hidden items vanish from rustdoc JSON and look
   removed). Neither attribute can land in 1.x: the hiding, the deprecation
   notes and the `pub(crate)` flip happen together on the 2.0 branch.
2. **In 2.0 (breaking):** change the modules to `pub(crate) mod` and drop the
   deprecated items, then update `parity/public-api.txt` and the semver
   baseline.
3. Update every book page, example and the Python migration guide to use the
   root paths.

### Risks

- Some users import module paths; the deprecation window is the mitigation.
- The facade crate `isis-report-pdf` re-exports `pdf_backend::*`; it must be
  updated together with the move (it is `publish = false`).

## Part 2: typed error payloads

### Where we are

`Error` is `#[non_exhaustive]` and today mixes:

- string variants: `Payload(String)`, `Layout(String)`, `Option(String)`,
  `Template(String)`, `Pdf(String)`, `Signature(String)`, `Message(String)`;
- typed variants: `FeatureDisabled(&'static str)`, `TemplateDirNotFound(PathBuf)`,
  `Io`, `Json`, `Csv`, `Xlsx`, `Arrow`, `Polars`, `DuckDb`, `Sqlite`;
- `ErrorKind` for coarse classification and `source()` for the adapter causes.

### Proposal

Keep the variant names, give the string variants a structured inner type:

```rust
/// A validation failure with the field it refers to, when known.
#[non_exhaustive]
pub struct Detail {
    /// Human-readable message (the current text).
    pub message: String,
    /// Payload field or option name, when known.
    pub field: Option<String>,
}

pub enum Error {
    Payload(Detail),
    Layout(Detail),
    Option(Detail),
    // ... the same for Template, Pdf and Signature
}
```

- `Display` keeps the current text, so messages do not change.
- Constructors stay stable: `Error::payload(msg)` builds `Detail { message,
  field: None }`; a new `Error::payload_field(field, msg)` records the field.
- Matching code keeps working (`Error::Payload(inner)`), but `inner` is no
  longer a `String` - that is the breaking part.

### Process (1.x prep, then 2.0)

1. **In 1.x:** add the `*_field` constructors and migrate the call sites that
   know the field (payload validation, layout). No type changes.
2. **In 2.0:** change the variant payloads to `Detail`, keep the constructors,
   and update `ErrorKind` (unchanged) and the docs.

## Release checklist for 2.0

- [ ] Every 1.x deprecation has been out for at least one minor.
- [ ] `parity/public-api.txt` reviewed line by line and the removed items
      listed in the changelog.
- [ ] `cargo semver-checks` runs against the last 1.x release and the breaks are
      intentional.
- [ ] The book (English and PT-BR) uses only curated paths.
- [ ] Both error-formatting and matching examples in the docs are updated.

## Status (2.0 branch)

- [x] Part 1: 20 modules are `pub(crate)`; the public modules are `cli`,
      `inputs`, `pades`, `pdf_backend`, `signing`, `wasm` and `python`. The
      useful helpers moved to the root re-exports.
- [x] Part 2: `Detail { message, field }` and the `*_field` constructors, with
      migrations in formatting, service, media, payload, layout, rendering,
      export, inputs, toon, api, charts and signing.
- [x] `docs/upgrade-2.0.md` and the `[2.0.0]` changelog section.
- [x] Every production and example call site uses the `*_field` constructors;
      only the legacy-constructor tests in `error.rs` call `Error::payload`,
      `Error::option`, etc. directly, and the PR runs the full CI.
