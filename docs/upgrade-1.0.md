# Upgrading from 0.9 to 1.0

`1.0.0` is the first stable release. It introduces the public API contract
described in [stability.md](stability.md) and one mechanical breaking change,
shipped in `0.10.0`: public option structs and enums are `#[non_exhaustive]`.

There are no behavior changes. Existing payloads, templates and CLI invocations
keep working.

## The one breaking change: `#[non_exhaustive]`

External code can no longer construct a non-exhaustive struct with a struct
literal, and must add a wildcard arm when matching a non-exhaustive enum.

### Struct literals

Before:

```rust
use isis_report_lib::{Margins, PdfOptions};

let options = PdfOptions {
    landscape: true,
    margin: Margins { top: "0.5in".into(), ..Default::default() },
    ..PdfOptions::default()
};
```

After:

```rust
use isis_report_lib::{Margins, PdfOptions};

let options = PdfOptions::default()
    .with_landscape(true)
    .with_margin(Margins::default().with_top("0.5in"));
```

The same applies to `RenderOptions`, `CsvOptions`, `XlsxOptions`,
`TextOptions`, `ReadOptions`, `Limits`, `PdfMetadata`, `PdfProfile`,
`PdfEncryption`, `PdfPermissions`, `PdfAttachment`, `ReportService` and the
other configuration types listed in [stability.md](stability.md).

New builders were added to make the migration mechanical:

- `PdfOptions::with_*` for every option (`with_format`, `with_landscape`,
  `with_margin`, `with_page_ranges`, `with_outline`, `with_tagged`,
  `with_allowed_hosts`, `with_debug_dir`, and so on).
- `Margins::with_top`, `with_bottom`, `with_left`, `with_right` and
  `Margins::all`.
- `Limits::with_max_rows` and `with_max_bytes`.
- `SummaryRow::new`, `Footnote::new`/`with_mark`, `ColorScale::new`.

If a type has no builder for a field, mutate a default value:

```rust
let mut options = isis_report_lib::PdfOptions::default();
options.prefer_css_page_size = true;
```

### Enum matches

Before:

```rust
match format {
    PageFormat::A4 => "a4",
    PageFormat::Letter => "letter",
    PageFormat::Custom { .. } => "custom",
}
```

After:

```rust
match format {
    PageFormat::A4 => "a4",
    PageFormat::Letter => "letter",
    PageFormat::Custom { .. } => "custom",
    _ => "other",
}
```

This applies to `PageFormat`, `PdfAConformance`, `PdfAttachmentRelationship`,
`PdfBackend`, `SignatureAlg`, `KeyMaterial`, `Error`, `PdfError` and the CLI
enums.

### Output structs

`SignatureInfo`, `PdfFontInfo`, `PdfFontAudit`, `PdfPoolStats`,
`PdfAttachmentInfo`, `PreparedReport`, `Table`, `Column`, `SummaryRow`,
`Crosstab`, `Footnote`, `ColorScale`, `CellStyle` and `Watermark` are also
non-exhaustive. Read their fields as before; only construction and exhaustive
destructuring are affected. Use the constructors (`Table::new`, `Column::new`,
`SummaryRow::new`, `Footnote::new`, `ColorScale::new`) or the functions that
return them.

## Checklist

1. Replace external struct literals with `Default` plus builders or field
   mutation.
2. Add `_ => ...` to matches on the public enums.
3. Run `cargo semver-checks` or a full build to catch any remaining literal.
4. Review [stability.md](stability.md) for the behavior that is guaranteed
   between minors.
5. Keep the MSRV at Rust 1.89 or newer.

## What did not change

- Payload shapes, layout semantics, exports, locales and validation.
- The CLI flags and commands.
- PDF/A, PDF/UA, encryption and attachment behavior.
- Error variants and their meaning; only exhaustive matching changed.

If a migration step is missing from this guide, open an issue with the code that
fails to compile.
