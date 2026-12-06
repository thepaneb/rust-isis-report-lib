# 0.4.0 plan: corporate PDF (metadata + PDF/UA)

## Goal

Make generated PDFs enterprise-ready: consistent document metadata, tagged
structure suitable for PDF/UA, accessible HTML semantics and an audit that fonts
are embedded. PDF/A is deliberately deferred to a later release.

## Status

- [x] M1 metadata model: `author`/`subject`/`keywords` meta keys, `PdfMetadata`
  and `PdfProfile` (PDF/UA + metadata kept additive).
- [x] M2 PDF/UA structure: Info/XMP post-processing, catalog entries and
  accessible HTML semantics.
- [x] M3 fonts, validation and CLI: embedded-font audit, optional veraPDF test
  and `--pdf-ua`/metadata flags.
- [x] M4 release: `0.4.0` published with the SBOM.

## In scope

- Document metadata: title, author, subject, keywords, creator, producer,
  language, creation/modification dates.
- PDF/UA structure: tagged PDF, `/Lang`, `/MarkInfo`, `/ViewerPreferences`
  (`DisplayDocTitle`), XMP metadata and a document outline where enabled.
- Accessible HTML semantics used by Chromium: `<title>` from the report title,
  table captions, `scope="col"` headers, image alt text and `lang`/`dir`.
- A font-embedding audit for the default templates.
- `PdfProfile` (PDF/UA + metadata) and an optional `PdfMetadata` override.
- Optional `author`/`subject`/`keywords` meta keys and `ReportBuilder` helpers.
- CLI flags for PDF/UA and metadata overrides.
- Optional veraPDF validation when the tool is installed locally.

## Out of scope

- PDF/A (1b/2b/3b), ICC output intents, Ghostscript post-processing.
- OCR, encryption, attachments and font licensing/bundling.
- Reworking the Chromium backend or adding another PDF engine.

## API sketch

```rust
pub struct PdfMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub language: Option<String>,
}

pub struct PdfProfile {
    pub pdf_ua: bool,
    pub metadata: Option<PdfMetadata>,
}

impl PdfProfile {
    pub fn new() -> Self;
    pub fn with_pdf_ua(self, pdf_ua: bool) -> Self;
    pub fn with_metadata(self, metadata: PdfMetadata) -> Self;
}

impl ReportBuilder {
    pub fn author(self, author: impl Into<String>) -> Self;
    pub fn subject(self, subject: impl Into<String>) -> Self;
    pub fn keywords(self, keywords: impl Into<String>) -> Self;
}

impl Report {
    pub fn export_pdf_with_profile(
        &self,
        render: &RenderOptions,
        options: &PdfOptions,
        profile: &PdfProfile,
    ) -> Result<Vec<u8>>;
    pub async fn export_pdf_with_profile_async(
        &self,
        render: &RenderOptions,
        options: &PdfOptions,
        profile: &PdfProfile,
    ) -> Result<Vec<u8>>;
}

pub struct PdfFontAudit {
    pub fonts: Vec<PdfFontInfo>,
}

pub struct PdfFontInfo {
    pub name: String,
    pub subtype: Option<String>,
    pub embedded: bool,
    pub font_file: Option<String>,
}

pub fn audit_pdf_fonts(pdf: &[u8]) -> Result<PdfFontAudit, PdfError>;
```

`PdfMetadata` overrides values derived from `meta`; missing fields fall back to
the payload metadata. `pdf_ua = true` implies tagged output and writes the
PDF/UA XMP marker, but does not claim certification by itself. Plain
`export_pdf`/`generate_pdf` calls resolve a default profile, so payload metadata
is applied automatically.

## Milestones

### M1: Metadata model

- Add `author`, `subject` and `keywords` to the accepted meta keys and payload
  validation.
- Add `PdfMetadata` and `PdfProfile { pdf_ua, metadata }` with `Default`.
- Add `ReportBuilder` helpers and `Meta` chainable setters.
- Tests: schema/validation, defaults, overrides and serialization.

### M2: PDF/UA structure

- Keep Chromium's `generate_tagged_pdf` and outline behavior.
- Post-process with `lopdf` (promote it from dev-dependency to an optional
  dependency enabled by `pdf`):
  - Set the Info dictionary and XMP metadata.
  - Set `/Lang`, `/MarkInfo`, `/ViewerPreferences` and `/Metadata`, preserving
    existing catalog dictionaries.
  - Add PDF/UA XMP (`pdfuaid:part`) only when `pdf_ua` is enabled.
- Fix HTML semantics in PDF/UA mode: `<title>`, table `<caption>`, `th scope`,
  image alt and document `lang`/`dir`. Default HTML keeps Python-compatible
  markup.
- Expose the profile through `Report::export_pdf_with_profile*` and
  `ReportService::generate_pdf*_with_profile*`.
- Tests: parse the generated PDF and assert the structure and metadata keys,
  including a real Chromium render.

### M3: Fonts, validation and CLI

- Audit font embedding with `lopdf` (`FontFile2`/`FontFile3`) through
  `audit_pdf_fonts`; document the data-URI requirement for custom fonts.
- Add an ignored veraPDF test that runs when `VERAPDF` points to a binary; print
  instructions when it is unavailable.
- CLI: `--pdf-ua`, `--author`, `--subject`, `--keywords`, with a PDF-only
  guard and e2e coverage.
- Docs: README, migration guide, PDF section and release notes.

### M4: Release

- Run all tests, clippy, docs, package, semver against `0.3.0`, coverage and
  performance budgets.
- Publish `0.4.0` via Trusted Publishing with the SBOM.

## Acceptance criteria

- [x] PDFs carry title/author/subject/keywords/language and XMP metadata.
- [x] `pdf_ua = true` produces tagged output with `/Lang`, `/MarkInfo` and
  `/ViewerPreferences`, and a PDF/UA XMP marker.
- [x] PDF/UA tables have captions and `scope="col"`; images have alt text.
- [x] Default-template PDFs embed their fonts (`FontFile2`/`FontFile3`);
  `audit_pdf_fonts` reports missing files.
- [ ] veraPDF validation is documented and passes when the tool is available
  (ignored test ready; run it with `VERAPDF` set).
- [x] CLI metadata/PDF-UA flags are covered by e2e tests.
- [x] Coverage stays above 90%, docs have zero warnings and semver checks pass
  (92.44% line coverage).
- [x] `0.4.0` is published via Trusted Publishing with the SBOM.

## Risks

- **Chromium tagging limits:** Chromium's tagged output is a good starting point
  but not a full PDF/UA guarantee; internal structure checks plus optional
  veraPDF are the honest gate.
- **lopdf mutations:** editing a Chromium PDF must preserve page content,
  signatures and encryption behavior; keep post-processing additive and tested.
- **Font availability:** CI may not have custom fonts; use the default templates
  for embedding tests and document data-URI fonts.
- **Metadata drift:** payload meta and `PdfMetadata` overrides need one
  precedence rule and tests.
- **PDF/UA claims:** do not label output "certified" without external validation.
