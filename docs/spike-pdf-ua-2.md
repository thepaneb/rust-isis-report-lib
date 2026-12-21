# Spike: PDF/UA-2 (ISO 14289-2:2024)

## Question

Can the current PDF/UA-1 pipeline be upgraded to PDF/UA-2, and how much work
would it take?

## Current approach

Chromium renders tagged PDF (PDF 1.4-1.7 header, standard structure tree). The
crate then post-processes it with `lopdf`:

- adds `/Lang`, `/MarkInfo`, `/ViewerPreferences` and XMP metadata;
- writes `pdfuaid:part=1` (and the `pdfuaid` extension schema when combined
  with PDF/A);
- wraps untagged page content as artifacts;
- gives link annotations real `/Contents` descriptions.

PDF/UA-2 targets PDF 2.0. It reuses the PDF 2.0 structure model, requires the
PDF 2.0 namespace for the root structure element, and allows combinations that
PDF/UA-1 forbids (for example with PDF/A-4).

## Method

1. Generate a PDF/UA-1 report with the current CLI:
   `isis-report generate payload.json --pdf-ua -o ua1.pdf`.
2. Validate it against the `ua2` profile with veraPDF (Docker):
   `docker run --rm -v "$PWD:/data" verapdf/cli --flavour ua2 --format xml /data/ua1.pdf`.

This measures the gaps of our existing output, not a hypothetical rewrite.

## Findings

The simple report fails **6 rules** under `ua2`:

| Standard | Rule | Finding | Effort |
| --- | --- | --- | --- |
| ISO 14289-2 §5 | `pdfuaid:part` must be 2 | We write `1` | Easy: write `2` when UA-2 is requested |
| ISO 14289-2 §5 | `pdfuaid:rev` must be 2024 | We write no `pdfuaid:rev` | Easy: add `rev=2024` |
| ISO 14289-2 §6.1 | File version must be 2.0 | Chromium emits a 1.x header | Easy: set the header/catalog `/Version` to 2.0 |
| ISO 14289-2 §8.2.5.2 | Root `StructTreeRoot` child must be `Document` in the `http://iso.org/pdf2/ssn` namespace | We have one `Document` child but no namespace | Medium: add `/Namespaces` and the namespace on the root element |
| ISO 14289-2 §8.8 | In-document destinations must be structure destinations | The PDF outline uses page destinations | Medium: convert outline (and link) destinations to `/SD` structure destinations |
| ISO 32005 Table 5 | `Document` shall not contain content items | The tree is `Document -> NonStruct -> ...`; the wrapper needs restructuring | Medium: needs a dedicated structure-tree pass |

Notes from the inspection:

- `StructTreeRoot/K` already contains exactly one `Document` element, so the
  root-element requirement is closer than expected.
- Every structure element is an indirect object; content is nested under a
  single `NonStruct` wrapper. That wrapper is the likely cause of the ISO 32005
  finding and would need to be flattened or re-typed.
- The header is `%PDF-1.4` even for today's PDF/UA-1 output, so the version
  change is a post-processing step, not a Chromium feature.

## Assessment

The mechanical metadata changes (part, rev, version) are small. The real work
is structure-tree repair and structure destinations, plus validating against a
corpus of complex reports (tables with headers, TOC links, figures, footnotes,
RTL). A single simple report passing is not evidence that a 50-page board pack
passes.

Estimated effort: **2-4 focused days** for an opt-in implementation with
veraPDF `ua2` as an ignored test, and more if Chromium's tagging needs manual
re-parenting for tables and lists.

## Risks

- Chromium emits PDF 1.x constructs. Merely changing the header to 2.0 can
  expose PDF 2.0 conformance rules that the body does not satisfy.
- Structure destinations require stable structure-element IDs for every
  outline target and link annotation.
- PDF/UA-2 combined with PDF/A-4 becomes possible, but only after both are
  stable; that combination should not be advertised before it validates.
- veraPDF is the only oracle; its `ua2` profile version must be pinned in
  documentation.

## Recommendation

Implemented after the spike (`PdfProfile::with_pdf_ua2`, CLI `--pdf-ua-2`). The
six gaps were fixed by upgrading the header to 2.0, writing `pdfuaid:part=2`
and `rev=2024`, declaring the PDF 2.0 structure namespace, flattening the
`NonStruct` wrappers, repairing table content and padding rows, and converting
outline/link destinations to structure destinations. veraPDF `ua2` accepts both
the simple report and the board pack, and PDF/A-4e + PDF/UA-2 passes both
profiles.

Keep PDF/UA-1 as the default until the corpus of complex customer documents is
validated.

## Corpus validation

After the first implementation, five documents were validated against veraPDF
`ua2`: the board pack, an RTL variant (`he-IL`), a 300-row multi-page ledger, a
media report (logo, image section and watermark) and a footnoted report with
cell rules. Two gaps surfaced and were fixed:

- list-item content was wrapped in `Span`; PDF/UA-2 requires `LBody` under `LI`;
- a container `Figure` from the watermark/nested image had no `/Alt`.

All five now pass. The check is committed as the ignored
`verapdf_accepts_pdf_ua2_complex_corpus` test, runnable through
`verapdf_docker`.

A second hardening pass added an edge-case corpus validated against veraPDF
`ua2`: merged-cell tables (`ColSpan`/`RowSpan`) and spanner headers, nested
lists and paragraphs inside list items, figure captions and internal links. It
surfaced and fixed four more gaps:

- any non-`Lbl`/`LBody` list-item child (`P`, `L`, `Link`, ...) is grouped into
  a single `LBody`;
- table row padding accounts for `ColSpan` and `RowSpan` grid occupancy;
- a `Caption` in the middle of a table is moved to the first child;
- structure destinations use the page `ParentTree` and content-stream
  graphics/text matrices to target the heading or block on the page, convert
  outline `GoTo` actions, and prefer an outline item's `/SE`.

The edge corpus is committed as `verapdf_accepts_pdf_ua2_edge_corpus`, and
`pdf_ua2_generated_destinations_target_structure` checks that TOC links and
outlines point at heading elements instead of falling back to the logo figure.

## Acceptance criteria for a future implementation

- [ ] A simple report and a board-pack report pass veraPDF `ua2`.
- [ ] PDF/UA-1 output is unchanged when UA-2 is not requested.
- [ ] TOC links and outline entries use structure destinations.
- [ ] The XMP declares `pdfuaid:part=2` and `pdfuaid:rev=2024`.
- [ ] The PDF header or catalog declares version 2.0.
- [ ] The feature is documented with its limitations and the veraPDF version.
