# ADR 0010: Layout v2 report groups and page composition

- Status: proposed
- Date: 2026-12-30

## Context

The current report model is data-driven and tabular: a layout describes fields
(`label`, `format_mask`, `aggregate`, `width`, nested `items`) and sections
render tables/charts/text. This covers operational summaries, but it lacks the
report-composition primitives common in JasperReports/SSRS/BIRT: explicit row
groups with headers/footers, keep-together controls, repeated headers across
page breaks, and reusable subreports.

Users need these features without losing the project's strengths: a canonical
JSON payload, fail-closed validation, deterministic rendering, Python/Rust
parity, and PDF/UA/PDF-A conformance.

## Decision

Introduce a **Layout v2** as an additive, backward-compatible evolution. Existing
payloads remain valid. New keys are ignored by old consumers only through an
explicit version gate; by default the parser stays strict (unknown keys fail
closed) and new keys become valid only when documented in the schema.

### 1. Grouped tables

Add optional grouping to table-like layouts/sections:

```json
{
  "type": "table",
  "title": "Sales by region",
  "layout": {
    "region": {"label": "Region", "format_mask": "str"},
    "customer": {"label": "Customer", "format_mask": "str"},
    "amount": {"label": "Amount", "format_mask": "currency", "aggregate": "sum"}
  },
  "group_by": ["region"],
  "group_header": {"show": true, "repeat": false},
  "group_footer": {"show": true, "aggregates": ["sum"]},
  "data": [
    {"region": "South", "customer": "ACME", "amount": 10.0},
    {"region": "South", "customer": "Beta", "amount": 5.0}
  ]
}
```

Semantics:
- `group_by`: ordered list of field names. Rows are grouped in input order
  (stable), preserving deterministic output; explicit sort is a separate feature.
- `group_header`: renders a group header row/band before each group. Default
  label is the group field value; optional `label`/`template` can be added later.
- `group_footer`: renders per-group aggregates (only configured aggregates).
- Grand totals remain the existing table footer/aggregate behavior.

### 2. Page composition controls

Add optional layout hints, applied consistently by HTML/PDF renderers:

```json
{
  "layout": {
    "$repeat_header": true,
    "$keep_together": ["region"],
    "$row_style": {"background": "#fff"}
  }
}
```

- `$repeat_header` (bool): repeat table column headers after page breaks.
- `$keep_together` (string or list): best-effort keep group/row block together.
- Existing `$page_break` remains supported.

The engine emits semantic HTML/CSS hints; PDF backends may implement best-effort
behavior, with capability/limit notes documented.

### 3. Subreports / named datasets (phase B)

Add a section type that renders another report fragment with its own data:

```json
{
  "type": "subreport",
  "title": "Details",
  "source": "details.json",
  "params": {"region": "South"}
}
```

Constraints:
- No arbitrary code execution; only data selection/mapping.
- File/URL loading follows existing input security rules (limits, allowed paths).
- MVP may start with inline `report` object instead of external `source`.

### 4. Calculated fields / variables (phase C)

Add declarative expressions with a safe evaluator (no eval):

```json
{
  "layout": {
    "margin_pct": {"label": "Margin %", "expr": "margin / revenue", "format_mask": "percent"}
  }
}
```

Only arithmetic/comparison/coalesce over row/group values; no function calls to
host environment.

## Validation and compatibility

- All new keys are added to the payload schema and validated with typed errors.
- Unknown keys remain errors unless explicitly allowed by schema versioning.
- Feature is additive: no change to existing payload meaning.
- Python/Rust parity: the same schema and golden outputs apply.
- PDF/UA: group headers/footers must map to valid table structure (no fake
  header cells that break `TH/TD` semantics).

## Acceptance criteria

- Existing fixtures and differential tests remain byte-compatible for unchanged
  payloads.
- New fixtures cover: one-level group, multi-level group, group footer
  aggregates, repeated header, keep-together hint, invalid `group_by` field.
- HTML output contains semantic group rows (`<tr>`/scope) and stable ordering.
- PDF/UA-2 veraPDF corpus includes at least one grouped-table case.
- CLI/MCP/JSON schema expose the new fields.
- Docs include migration notes from Jasper/SSRS band/group concepts.

## Consequences

- Layout rendering becomes more complex (group state machine) but covers common
  enterprise report patterns.
- Some hints are best-effort across PDF backends; capabilities must be explicit.
- Requires staged delivery to avoid regressions in formatting and PDF tagging.
