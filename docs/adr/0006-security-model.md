# ADR 0006: Security model

- Status: accepted
- Date: 2026-12-02

## Context

Report payloads, templates, image data and signed PDFs are untrusted inputs. The
Python reference already fails closed on unknown envelope keys, limits quotas,
guards spreadsheet formulas and redacts error messages. The Rust port must do
the same without leaking payload values into logs or errors.

## Decision

- Validate the payload envelope before shaping: unknown top-level/meta keys and
  mistyped values fail closed; error messages name fields and shapes, never
  payload values.
- Enforce operator and payload quotas on rows, bytes and nested records; payload
  limits may only tighten operator limits.
- Escape all template values; allow raw markup only for pre-built SVG and
  validated data-URI image sources. Block Jinja introspection/unsafe constructs.
- Accept images only as `data:image/{png,jpeg,gif,webp};base64,...` with magic
  byte, size and base64 checks; reject external/file URLs at render time.
- Guard CSV and XLSX cells against formula injection while keeping numeric
  negatives numeric.
- Redact caller-controlled log fields with `logging::log_value` (single-line,
  control characters escaped, bounded length).
- Sign PDFs with HMAC-SHA256 or Ed25519; verification never panics on malformed
  bytes and reports invalid instead of raising.
- Keep PDF network access deny-by-default with an explicit host allowlist and
  block WebSockets/service workers.

## Consequences

- Malformed or hostile payloads fail before templates, exporters or Chromium
  see them.
- Users can rely on errors/logs for diagnostics without exposing payload data.
- The security posture is covered by regression tests and cargo-deny advisories.
