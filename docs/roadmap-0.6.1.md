# 0.6.1 plan: PDF/A + PDF/UA conformance fixes

## Goal

Fix the conformance issues found after `0.6.0` without changing the public API:
combined PDF/A + PDF/UA output must pass veraPDF, and PDF/UA output must not
contain untagged page content.

## Status

- [x] M1 PDF/A + PDF/UA XMP extension schema.
- [x] M2 PDF/UA header/footer suppression and artifact wrapping.
- [x] M3 accessible logo, chart titles and text-only table of contents.
- [x] M4 regression tests and docs.
- [x] M5 release `0.6.1` via Trusted Publishing with the SBOM.

## Problems found in `0.6.0`

- PDF/A validation rejected `pdfuaid:part` because the XMP packet did not
  declare a PDF/A extension schema for the `pdfuaid` namespace.
- PDF/UA validation reported
  `Content is neither marked as Artifact nor tagged as real content` because
  Chromium's generated page header/footer is outside the tagged structure.
- The fallback SVG logo and chart SVGs had no accessible name, and the table of
  contents used link annotations without `/Contents`.

## Decisions

- `0.6.1` is a patch release. The published `v0.6.0` tag is not moved.
- PDF/A + PDF/UA writes a `pdfaExtension:schemas` entry for `pdfuaid:part`.
- PDF/UA forces `display_header_footer = false` in the effective render
  options; non-PDF/UA profiles keep the caller's choice.
- Any remaining untagged page operations are wrapped in
  `/Artifact BMC` ... `EMC` during PDF/UA post-processing.
- The fallback logo is tagged with `role="img"` and `aria-label`; chart SVGs
  receive a `<title>` when the section has a title.
- The PDF/UA table of contents renders as text instead of links. The PDF
  outline still provides navigation.
- veraPDF remains a local, ignored validation step, not a mandatory CI gate.

## In scope

- `pdfaExtension` XMP schema for `pdfuaid`.
- Effective PDF/UA render options and artifact wrapping.
- Accessible template markup for the logo, charts and table of contents.
- Unit and integration tests for the XMP schema, options and accessible SVGs.
- A local veraPDF test covering PDF/A-3b + PDF/UA with an attachment.
- README, migration guide, roadmap and changelog updates.

## Out of scope

- PDF/A-1b, PDF/A-4, PDF/X and Ghostscript post-processing.
- Encryption, OCR and attachment extraction.
- Changing the Python-compatible default HTML markup.
- Rewriting or moving the `v0.6.0` tag.

## Acceptance criteria

- [x] PDF/A-3b + PDF/UA with an attachment passes veraPDF `3b` and `ua1`.
- [x] PDF/A-2b + PDF/UA passes veraPDF `2b` and `ua1`.
- [x] PDF/UA passes veraPDF `ua1` for the golden fixtures.
- [x] XMP contains the `pdfuaid` extension schema only when both profiles are
      enabled.
- [x] PDF/UA forces tagged output and disables the Chromium header/footer.
- [x] Chart SVGs expose a `<title>` and the logo has an accessible name.
- [x] Tests, clippy, docs, semver, coverage and package checks pass
      (92.25% line coverage).
- [x] `0.6.1` is published via Trusted Publishing with the SBOM.
