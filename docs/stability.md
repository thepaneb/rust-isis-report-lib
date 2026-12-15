# API stability

This page defines what `isis-report-lib` promises between releases. It is the
contract behind the [support policy](support.md) and the
[1.0 upgrade guide](upgrade-1.0.md).

## What counts as public API

The public API is everything reachable from the crate root and from `pub`
modules: functions, types, traits, constants, methods, feature flags and the
documented behavior of the CLI. Items marked `#[doc(hidden)]` are not public
API.

The following are **not** part of the stable contract, even when they are
observable:

- HTML and CSS markup, class names and template internals.
- The byte layout of generated PDFs, XLSX workbooks and CSVs beyond what the
  format requires.
- Error message wording, log message wording and CLI help text.
- Debug artifacts (`report.html`, `report.png`, `trace.json`).
- Benchmark numbers and performance characteristics.
- The exact versions of transitive dependencies.

Behavior that is documented (locale formatting, missing-value handling, quota
enforcement, fail-closed validation) is part of the contract and is covered by
tests.

## Curated surface

The crate root re-exports are the curated surface: they are documented in this
book and used by the examples. Everything else reachable through a `pub` module
follows the same 1.x rules (no removal within 1.x) but is not curated: it is
reviewed at the next major release and may be hidden or moved then.

`parity/public-api.txt` records every public item of the crate, and CI fails
when the surface changes. Adding a `pub` item or a `pub use` is therefore a
deliberate decision: regenerate the snapshot with
`python parity/public_api.py` and keep the curated list in mind.

## Versioning

- **Patch** (`x.y.Z`): bug and security fixes; no new API and no behavior
  changes except where the previous behavior was a bug.
- **Minor** (`x.Y.z`): additive API, new features, new feature flags, MSRV
  increases. Existing code keeps compiling.
- **Major** (`X.y.z`): breaking changes, including removals and changes to
  documented behavior.

Before `1.0`, minor releases could break; `0.10.0` was the release candidate
and `1.0.0` froze the contract. From `1.0.0` on, the rules above apply. The
single planned break was the `#[non_exhaustive]` sweep described below.

## `#[non_exhaustive]`

Configuration structs and public enums are marked `#[non_exhaustive]`. This lets
the crate add fields or variants in a minor release without breaking downstream
code. It changes how external code constructs and matches those types:

```rust
use isis_report_lib::{Margins, PdfOptions};

// Before: a struct literal with functional update syntax.
// let options = PdfOptions { landscape: true, ..Default::default() };

// After: start from the default and use builders or field mutation.
let options = PdfOptions::default()
    .with_landscape(true)
    .with_margin(Margins::default().with_top("0.5in"));
```

```rust
match format {
    PageFormat::A4 => { /* ... */ }
    // A non-exhaustive enum requires a wildcard arm.
    _ => { /* ... */ }
}
```

The attribute is applied to:

- Options and configuration: `RenderOptions`, `CsvOptions`, `XlsxOptions`,
  `TextOptions`, `ReadOptions`, `Limits`, `PdfOptions`, `PdfMetadata`,
  `PdfProfile`, `PdfEncryption`, `PdfPermissions`, `PdfAttachment`, `Margins`,
  `ReportService`.
- Input/output models: `Payload`, `PreparedReport`, `Table`, `Column`,
  `SummaryRow`, `Crosstab`, `SignatureInfo`, `PdfFontInfo`, `PdfFontAudit`,
  `PdfPoolStats`, `PdfAttachmentInfo`, `Footnote`, `FootnoteState`,
  `ColorScale`, `CellStyle`, `Watermark`.
- Enums: `PageFormat`, `PdfAConformance`, `PdfAttachmentRelationship`,
  `PdfBackend`, `SignatureAlg`, `KeyMaterial`, `Error`, `PdfError`.
- CLI types: `Cli`, `Command`, `InputFormat`, `OutputFormat`, `KeyKind`,
  `AlgArg`, `GenerateArgs`, `PdfCliOptions`, `ParsedCli`, `AttachmentsCli`,
  `AttachmentsCommand`, `AttachmentsListArgs`, `AttachmentsExtractArgs`,
  `RenderArgs`.

Types with private fields (`Report`, `ReportBuilder`, `Meta`) are already closed
and are not annotated. `Value` mirrors the JSON data model and is intentionally
left exhaustive; `ToonParser` is a unit struct.

## Feature flags

Features are additive. A feature may be added in a minor release; removing or
renaming one is a breaking change. Enabling a feature must not change the
behavior of code that does not use it. The `cli` feature is a convenience
bundle: it enables `pdf`, `xlsx`, `email`, `sign` and `schema`.

The feature matrix is built in CI with `--no-default-features`, each feature in
isolation and `--all-features`.

## MSRV

Rust 1.89 is the MSRV for the `1.x` line. It can rise in a minor release
and is announced in the changelog. Patch releases keep the current MSRV.

## Deprecation

A deprecated item keeps working for at least one minor release and carries a
replacement in its `#[deprecated]` note. Removal is reserved for a major
release. Security fixes that cannot be expressed without a break are called out
in the advisory.

## If something breaks unexpectedly

If a minor release breaks code that only uses documented public API, that is a
bug in the release, not in your code. Open an issue with the version, the
feature set and a minimal reproduction; the fix ships as a patch when possible.
