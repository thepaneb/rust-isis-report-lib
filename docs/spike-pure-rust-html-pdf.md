# Spike: a pure-Rust HTML to PDF backend

Status: research and a partial experiment - the `PdfRenderer` port already has
an optional `fulgur` implementation; the full comparison stays in the roadmap.

## Why look at it

The Chromium backend is the only heavy runtime dependency of the crate: a
browser process per pool worker, a large container image and output that can
change between Chromium versions. A deterministic, in-process renderer would
cut the operational cost, make signed reports reproducible and open the door to
a `wasm` target for the HTML/CSV/text exports.

## What exists (reviewed December 2026)

| Stack | What it is | Paged media | Deterministic | Notes |
| --- | --- | --- | --- | --- |
| **fulgur** (Blitz + Krilla) | HTML/CSS to PDF library and CLI | Yes: page splitting, `break-*`, orphans/widows, GCPM margin boxes, running headers/footers | Yes, except system-font fallback | MiniJinja built in, tagged PDF/PDF/UA-1, font subsetting, MSRV 1.89 |
| **Typst** | Typesetting language and engine | Yes (native) | Yes | No HTML input: HTML *export* is experimental; converting HTML to Typst markup drops CSS |
| **Blitz alone** | HTML parse, style and layout (Stylo + Taffy + Parley) | No PDF output | n/a | The layout half of fulgur; a PDF writer and pagination would be ours to build |
| **Chromium (current)** | Full browser via CDP | Yes (print CSS) | No across versions | Complete CSS, but a browser process per worker |

fulgur is the only stack that already covers the pipeline this project needs
(HTML + CSS in, paginated PDF out) with a Rust-native implementation. Its WPT
pass rates are honest and low for the paged-media suites (`css-page` ~24%,
`css-multicol` ~5%), so the supported surface is a curated subset, not a
browser.

## Fit against this project

Needs of the bundled templates and the PDF profiles:

| Requirement | fulgur today | Risk |
| --- | --- | --- |
| Tables that break across pages, repeated headers | Page splitting exists; verify with the board pack | Medium |
| RTL documents (`meta.direction`) | Blitz/Parley handle bidi; verify | Medium |
| CJK and locale fonts | Font bundling and subsetting; system-font fallback is non-deterministic | Medium |
| Header/footer templates | GCPM margin boxes and running elements | Medium |
| PDF/A (1-4), PDF/UA-2, attachments, AES-256 encryption | Only tagged PDF/PDF/UA-1 mentioned; no PDF/A, attachments or encryption | High |
| Signature seal | Independent of the backend (appends after EOF) | Low |
| Output stability across versions | Young project (v0.41, first release 2026-03) | High |

The PDF conformance profiles are the hard part: this project post-processes
Chromium output for PDF/A, PDF/UA-2, encryption and attachments. With a
different renderer, the post-processing would need to work on its output (the
`pdf_backend` post-processing is already lopdf-based, which helps) or be
reimplemented.

## Experiment plan

1. Add `fulgur` behind an optional feature and implement `PdfRenderer` for it
   (`FulgurRenderer`); no default change.
2. Render the gallery payloads (board pack, statement, RTL report, 300-row
   ledger) with both renderers and compare page counts, text extraction and
   screenshots.
3. Run the PDF/A and PDF/UA validators (veraPDF) on the fulgur output through
   the existing post-processing.
4. Measure cold start, throughput and peak memory against the Chromium pool.
5. Decide: keep Chromium as the default, adopt fulgur as an alternative
   backend, or file the gaps upstream and revisit in six months.

Success criteria for adoption: every gallery document renders, veraPDF accepts
the profiles the Python reference accepts, RTL and CJK look right, and the
deterministic output is byte-identical across two runs.

## Experiment (implemented)

The `fulgur` feature adds `fulgur = { version = "0.41", optional = true }` and
`FulgurRenderer`, which implements `PdfRenderer`. It maps the page size,
margins, orientation, bookmarks, tagged/PDF/UA-1 and document metadata. PDF/A,
PDF/UA-2, attachments, encryption, allowed hosts, page ranges, scale, timeout,
debug artifacts and header/footer templates fail closed with an explicit error,
like the WeasyPrint shim does.

The remaining steps of the plan (gallery comparison, veraPDF, throughput) are
tracked in the roadmap. Both renderer tests pass on Windows: a simple document
renders to a valid PDF in milliseconds, in-process, and the conformance
rejections fail closed as expected.

## Experiment results (board pack, Windows)

`cargo run --example fulgur_compare --features fulgur` renders
`demo/board_pack.json` with both engines and writes four PDFs to
`target/fulgur-compare/`:

| Metric | Chromium | fulgur |
| --- | --- | --- |
| Pages | 2 | 2 |
| Bytes (plain) | 93,683 | 76,069 |
| Words extracted | 56 | 59 |
| Text overlap (Jaccard) | 0.77 | |
| veraPDF PDF/UA-1 | **PASS** | **FAIL** |

The fulgur PDF/UA-1 output fails exactly one rule: ISO 14289-1:2014 §7.1-3
("content shall be marked as Artifact or tagged as real content"), with 127
failed checks on `SESimpleContentItem`. Everything else in the profile passes
(105 rules, 3,456 checks).

## Throughput and memory (board pack, Windows, debug build)

`cargo build --example fulgur_throughput --features fulgur`, then
`fulgur_throughput <chromium|fulgur> 5` per process, with the peak working set
of the process tree sampled while it runs:

| Metric | Chromium | fulgur |
| --- | ---: | ---: |
| ms per render (5 renders, warm pool) | 130 | 147 |
| Peak memory (process tree) | 573 MB | 6 MB |

Two caveats: the example is a debug build, so fulgur's in-process layout runs
unoptimized while the browser is already optimized; and the Chromium figure
includes the whole pool and its browser processes. Memory is the decisive
number - about 95x less - while speed is comparable, with fulgur slightly
slower in this unoptimized configuration.

## Build our own engine?

The building blocks exist in the Rust ecosystem, but they cover the easy half:

| Stage | Crate(s) | Gap for this project |
| --- | --- | --- |
| HTML parsing | `html5ever`, `markup5ever` | none |
| CSS parsing/matching | `stylo` (Servo) | needs a DOM implementation (`blitz-dom` or our own) |
| Box layout | `taffy` | block/inline flow, tables and fragmentation are not taffy's job |
| Text shaping | `parley`, `harfrust`, `swash` | line breaking with floats and widow/orphan control is ours |
| Paged media | - | page breaks, running headers/footers, margin boxes, footnotes: the hard part |
| PDF writing | `krilla`, `printpdf`, `pdf-writer` | nothing to write ourselves |
| Font embedding | `skrifa`, `subsetter` | none |

In other words, the ecosystem already solves parsing, styling, layout and PDF
serialization. The missing piece is exactly the one that makes WeasyPrint
WeasyPrint: CSS Paged Media and fragmentation (splitting tables, keeping
headings with content, repeated table headers, page counters). fulgur is the
current best effort at that; its own WPT numbers (24% of `css-page`) show how
much remains even with a dedicated team.

Estimated effort for parity with the current Chromium output: months of work
for a subset, with the PDF/A, PDF/UA-2, encryption and attachment
post-processing still on top. The recommendation is to adopt or contribute to
fulgur instead of writing a fourth engine, and to keep Chromium as the
reference until the conformance gap closes.

## Recommendation

Keep Chromium as the default for now. fulgur is the most promising route to a
deterministic backend and the port makes the comparison cheap; the conformance
gap (PDF/A, PDF/UA-2, encryption, attachments) is what decides it.
