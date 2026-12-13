# ADR 0003: Locale strategy (ICU4X + Babel-compatible symbols)

- Status: accepted
- Date: 2026-12-02

## Context

The Python library formats numbers and dates with Babel/CLDR. Rust has no Babel
equivalent; ICU4X provides CLDR data but some choices (currency symbols,
grouping, date lengths, RTL marks) can differ. The project promises exact parity
for `pt-BR` and `en-US`, with documented differences elsewhere.

## Decision

- Use ICU4X with compiled data for decimal and date formatting.
- Force the Latin numbering system (`-u-nu-latn`) because Babel renders Latin
  digits for `ar-EG` and `he-IL` too.
- Keep a small, explicit Babel-compatible currency table for `pt-BR`/`en-US`
  (including ISO-code fallbacks such as `EGP`, `RUB`, `CNY`, `AUD`, `JPY`).
- Add RTL wrappers and Arabic trailing marks where Babel does, and use the same
  symbols in native XLSX number masks.
- Apply a Babel-compatible 4-digit grouping shim for `pt-PT`/`es-ES`, where
  CLDR's `minimumGroupingDigits=2` would otherwise leave `1 234,50` ungrouped
  by ICU4X.
- Normalize hyphen/underscore locales (`pt-BR` == `pt_BR`) and fail closed on
  unknown locales.
- Cover `pt-BR`, `en-US`, `pt-PT`, `de-DE`, `fr-FR`, `es-ES`, `ja-JP`, `ar-EG`,
  `he-IL`, `ru-RU`, `zh-CN`, `hi-IN` and `en-GB` in the locale matrix.

## Consequences

- `pt-BR`/`en-US` fixtures are exact for HTML, CSV, text and XLSX masks.
- The 20-locale matrix matches Babel for number, currency, percentage and
  medium dates, including 4-digit grouping and locale-specific currency
  placement.
- Other locales remain usable through CLDR without pretending to be
  byte-identical to Babel.
- Currency/date/grouping corrections are localized to one module instead of
  leaking into templates or exporters.
