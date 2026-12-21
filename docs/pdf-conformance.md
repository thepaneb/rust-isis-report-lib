# PDF conformance matrix

The crate can emit every PDF/A flavour supported by veraPDF plus PDF/UA-1 and
PDF/UA-2. This page lists what each profile guarantees and which combinations
are accepted.

## Profiles

| Profile | Value | Notes |
| --- | --- | --- |
| PDF/A-1a | `PdfAConformance::A1a` | PDF 1.4, tagged structure, Unicode, CIDSet streams |
| PDF/A-1b | `PdfAConformance::A1b` | PDF 1.4, visual preservation, CIDSet streams |
| PDF/A-2a | `PdfAConformance::A2a` | PDF 1.7, tagged and accessible |
| PDF/A-2b | `PdfAConformance::A2b` | PDF 1.7, basic |
| PDF/A-2u | `PdfAConformance::A2u` | PDF 1.7, Unicode mapping |
| PDF/A-3a | `PdfAConformance::A3a` | PDF/A-2a plus embedded files |
| PDF/A-3b | `PdfAConformance::A3b` | PDF/A-2b plus embedded files |
| PDF/A-3u | `PdfAConformance::A3u` | PDF/A-2u plus embedded files |
| PDF/A-4 | `PdfAConformance::A4` | PDF 2.0, base |
| PDF/A-4e | `PdfAConformance::A4e` | PDF 2.0, engineering (`pdfaid:conformance=E`) |
| PDF/A-4f | `PdfAConformance::A4f` | PDF 2.0, embedded files required (`F`) |
| PDF/UA-1 | `PdfProfile::with_pdf_ua(true)` | PDF 1.7 accessibility (`pdfuaid:part=1`) |
| PDF/UA-2 | `PdfProfile::with_pdf_ua2(true)` | PDF 2.0 accessibility (`part=2`, `rev=2024`) |

Level A profiles force tagged output and artifact marking even when PDF/UA is
not requested, and render the accessible HTML. Level U only relies on the
fonts' ToUnicode mappings, which Chromium already embeds.

## Combinations

| Combination | Accepted |
| --- | --- |
| PDF/A-1a/1b + PDF/UA | No: PDF/A-1 is 1.4, PDF/UA-1 needs 1.7 |
| PDF/A-2a/2b/2u/3a/3b/3u + PDF/UA-1 | Yes |
| PDF/A-2a/2b/2u/3a/3b/3u + PDF/UA-2 | No: PDF/UA-2 needs 2.0 |
| PDF/A-4 + PDF/UA-1 | No: PDF/UA-1 needs 1.7 |
| PDF/A-4 + PDF/UA-2 | Yes |
| Any PDF/A or PDF/UA + encryption | No |
| PDF/A-3a/3b/3u/4e/4f + attachments | Yes |
| PDF/A-1a/1b/2a/2b/2u/4 + attachments | No |
| PDF/A-4f without an attachment | No |

Encryption is available for regular PDFs only (AES-256, user/owner passwords
and permissions).

## Factur-X / ZUGFeRD

`PdfProfile::with_factur_x(FacturX::new(xml))` (or
`isis-report generate report.json -o invoice.pdf --factur-x invoice.xml`)
produces a Factur-X hybrid PDF: it selects PDF/A-3b, embeds the CII XML as
`factur-x.xml` with the `/Data` relationship and declares the invoice in the
XMP extension schema (`fx:DocumentType`, `fx:DocumentFileName`, `fx:Version`,
`fx:ConformanceLevel`). The level defaults to EN16931 and can be set with
`--factur-x-level minimum|basic-wl|basic|en16931|extended`.

The XML must match the declared level; the crate does not validate it against
the Factur-X schema. veraPDF accepts the output as PDF/A-3b.

## CLI examples

```console
isis-report generate report.json -o report.pdf --pdf-a 1a
isis-report generate report.json -o report.pdf --pdf-a 2u
isis-report generate report.json -o report.pdf --pdf-a 3u --attach data.csv
isis-report generate report.json -o report.pdf --pdf-a 4e --pdf-ua-2
isis-report generate report.json -o report.pdf --pdf-ua-2
```

## Validation

veraPDF is the oracle. It stays optional and local; the ignored tests run when
`VERAPDF` points at the executable, or through Docker with the
`verapdf_docker` example:

```console
cargo build -p isis-report-lib --features pdf --example verapdf_docker
VERAPDF=target/debug/examples/verapdf_docker cargo test -p isis-report-lib --features pdf \
  verapdf_ -- --ignored --test-threads=1
```

The tests cover PDF/A (`1a`, `1b`, `2a`, `2b`, `2u`, `3a`, `3b`, `3u`, `4`,
`4e`, `4f`), PDF/UA-1, PDF/UA-2 (simple, board pack, a five-document corpus and
an edge-case corpus with merged-cell tables, nested lists, captions and
internal links) and the `2a`/`3a` level-A path through `Report`. A separate
Chromium test checks that generated TOC links and outlines target structure
elements.

## Limits

- PDF/A-1 rejects transparency up front: alpha, blend modes, soft masks and
transparency groups (for example a watermark or CSS opacity) and JPEG 2000
  images return an actionable error instead of an invalid file. Use PDF/A-2 or
  later for those documents.
- PDF/A is about the file, not the HTML. A custom template that produces
  malformed tagging can fail a level A profile even though the library's
  defaults pass.
- PDF/UA is not a certification; it is an assertion that veraPDF can validate.
