# ADR 0002: Python value semantics and `pyops`

- Status: accepted
- Date: 2026-12-02

## Context

The Python reference relies on Python's dynamic semantics: `None` sorts last,
`10 == 10.0`, `True == 1`, truthiness differs from Rust, and strings/dates are
rendered with Python-style `str()`/`repr()`. Report data is untrusted and the
public API must not expose arbitrary byte strings as numbers.

## Decision

- Define a crate-owned `Value` enum:
  `Null`, `Bool`, `Int`, `UInt`, `Float`, `Decimal`, `String`, `Date`,
  `DateTime`, `Array`, `Object`.
- Preserve insertion order with `IndexMap` for objects.
- Centralize Python behavior in `pyops`: equality, comparison, truthiness,
  `str`/`repr`, numeric parsing, membership, distinct keys and sorting with
  `None` last.
- Keep native `Date`/`DateTime`/`Decimal` values from Arrow, Polars, DuckDB and
  SQLite; JSON/TOON inputs keep dates and decimals as strings.
- Convert to/from `serde_json::Value` at the boundary with `Value::from_json`
  and `Value::to_json`.

## Consequences

- Formatting, aggregation and export code share one semantic layer instead of
  re-implementing Python rules.
- Golden tests can compare values, ordering and text against Python.
- Adapters do not need to stringify dates or decimals prematurely.
