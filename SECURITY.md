# Security policy

## Supported versions

Security fixes are applied to the latest two minor releases. The full window,
including the `0.x` policy, is documented in [SUPPORT.md](SUPPORT.md) and
[docs/support.md](docs/support.md).

## Reporting a vulnerability

Please open a private security advisory on GitHub:
<https://github.com/thepaneb/rust-isis-report-lib/security/advisories/new>

Do not include exploit details, payload dumps or secrets in a public issue.
Include the affected version, a minimal reproduction and the impact you expect.
We will acknowledge the report and coordinate a fix and disclosure.

## Scope

The library treats report payloads, templates, image data and signed PDFs as
untrusted. The security model is documented in
[ADR 0006](docs/adr/0006-security-model.md). Reports about XSS/template injection,
SSRF/network allowlist bypass, spreadsheet formula injection, quota/depth
bypasses, signature verification failures, secret/payload leakage in errors or
logs, and unsafe media handling are in scope.
