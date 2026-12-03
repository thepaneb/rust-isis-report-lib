# ADR 0004: HTML rendering and tabular exports

- Status: accepted
- Date: 2026-12-02

## Context

The reference library renders reports through Jinja templates and exports the
same data to HTML, CSV, plain text and XLSX. HTML is untrusted input; XLSX must
keep native numbers/dates, charts, data bars and notes; plain text is intended
for LLM/terminal consumption and needs a clear data boundary.

## Decision

- Render HTML with `minijinja` and bundled templates (`base.jinja`,
  `tabular.jinja`, `sections.jinja`, `tabular_sections.jinja`).
- Enable HTML autoescape globally; only validated SVG/markup and validated
  data-URI `src` attributes are marked safe.
- Allow a custom `template_dir` layered over the bundled templates; reject
  missing/escaping paths.
- Resolve `var(--name[, fallback])` from `:root` before optional CSS inlining
  (`email` feature via `css-inline`); strip remote `<link>` stylesheets.
- Export CSV with locale formatting, delimiter/BOM options and a formula guard;
  export text with `PREAMBLE`/`FOOTER` and control-character sanitization.
- Build XLSX with `rust_xlsxwriter`: native numbers/dates, currency/percent
  masks, frozen panes, autofilter, print titles, notes/footnotes, native charts
  and conditional data bars.

## Consequences

- A single `Value`/layout pipeline feeds every output, so parity tests can
  cross-check HTML, CSV, text and XLSX from the same payload.
- Custom templates keep the Python extension point without allowing template
  injection.
- XLSX style/mask differences are detectable cell-by-cell in parity tests.
