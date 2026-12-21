# How it compares

There is no single best PDF library - the right choice depends on where the
layout lives, which outputs you need and how much runtime you can ship. This
page is a fair summary of the main alternatives for a Rust project, last
reviewed in December 2026. WeasyPrint, ReportLab and fpdf2 are mature and
actively maintained; this project is newer, so weigh maturity and ecosystem
accordingly. The Python reference has its own [comparison page](https://thepaneb.github.io/isis-report-lib/comparison/).

|  | **isis-report-lib** | [WeasyPrint](https://weasyprint.org/) | [Typst](https://typst.app/) | [genpdf](https://docs.rs/genpdf)/[printpdf](https://docs.rs/printpdf) | [ReportLab](https://www.reportlab.com/) |
| --- | --- | --- | --- | --- | --- |
| **Layout model** | MiniJinja HTML + hierarchical data | HTML/CSS | Typst markup | Rust API | Python API |
| **PDF engine** | Chromium via CDP (default); in-process fulgur (experimental) | own renderer | own engine | own writer | own renderer |
| **Browser required** | Only for PDF; every other output runs in-process | No | No | No | No |
| **CSS support** | Full Chromium | CSS Paged Media | Typst styles, not CSS | None | Own styles |
| **JavaScript** | Disabled at render | Not executed | Not applicable | Not applicable | Not applicable |
| **Outputs** | PDF, HTML, XLSX, CSV, plain text, Markdown, JSON/JSONL, Parquet | PDF, PNG | PDF, PNG, SVG | PDF | PDF (+ bitmap) |
| **Nested records** | Built in (groups to sections/tables) | Manual | Manual | Manual | Manual |
| **Tables + totals** | Built in (`aggregate`, crosstab) | Manual HTML | Manual | Manual | Platypus tables |
| **Charts** | Inline SVG (PDF/HTML); native Excel charts (XLSX) | External/HTML | Native | External | External |
| **PDF/A and PDF/UA** | Full PDF/A family and PDF/UA-1/2 (validated with veraPDF) | Partial | PDF/A and PDF/UA export | None | Limited |
| **Signing** | HMAC-SHA256 / Ed25519 seal | - | - | - | - |
| **Runtime footprint** | Base install is browser-free; PDF adds Chromium (or fulgur) | Pango/fontconfig | ~40 MB binary | Pure Rust | Pure Python |

## When to choose each

**isis-report-lib** - data-heavy reports made of nested records, where the same
payload must also produce XLSX/CSV/text/Markdown/JSON/Parquet, and where you want quotas, a
tamper-evident seal, PDF/A or PDF/UA without writing the post-processing. The
PDF cost is Chromium (or the experimental fulgur renderer); everything else runs
without a browser.

**WeasyPrint** - an HTML/CSS design that must become a PDF without a browser.
Excellent CSS Paged Media support and a much smaller runtime than Chromium. From
Rust it is only reachable as an external executable (the `weasyprint-cli`
feature), and nested data shaping, spreadsheets and signing are application code.

**Typst** - beautiful typesetting with a fast, deterministic in-process engine
and a small binary. You write Typst, not HTML: there is no HTML input (the HTML
support is export, still experimental), so an existing HTML template has to be
ported.

**genpdf / printpdf** - low-level Rust PDF writing when you want full control and
no browser. Layout, pagination, tables and accessibility are yours to build.

**ReportLab** - precise programmatic control and a long track record in
invoice/statement pipelines, but it is a Python API: a Rust service would need
an embedded interpreter or a separate process.

## Notes on the comparison

- "Signing" means an application-level origin/integrity seal. This project is
  **not** a PAdES implementation and does not replace a qualified electronic
  signature.
- Chromium output is not byte-identical across browser versions. The
  experimental [fulgur renderer](spike-pure-rust-html-pdf.md) is the route to
  deterministic output; it does not support PDF/A, attachments or encryption yet.
- Footprint is qualitative: measure install size and cold-start time for your
  own deployment.
- The `.toon` input format is specific to this project; JSON and CSV are the
  portable path.
