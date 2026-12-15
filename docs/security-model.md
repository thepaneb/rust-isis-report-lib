# Security model (OWASP ASVS 4.0.3)

Scope: `isis-report-lib` as a **library** (no network listeners, no
authentication, no sessions, no user management). Evaluation context: embedded
use - integrators pass JSON/JSONL/CSV/TOON payloads and ship PDF/XLSX/CSV/HTML
artifacts. Findings marked **L1** are the Level 1 bar; **L2/L3** notes show where
the project already meets higher levels. This is a self-assessment against the
public standard, not a certification. The full threat model is in
[ADR 0006](adr/0006-security-model.md) and the reporting process in
`SECURITY.md`.

Conventions: **Pass** (control implemented and tested), **Partial** (meets the
intent with documented limits), **N/A** (no such surface in this project).

## V1 - Architecture, Design and Threat Modeling

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 1.1.4 | L1L2 | Pass | Trust boundaries, components and data flows: ADR 0006 and `SECURITY.md` |
| 1.1.5 | L1L2 | Pass | Pipeline and Chromium pool documented in `pdf_backend`/`docs/architecture` pages |
| 1.1.7 | L1L2 | Pass | ADR 0006 is the secure-coding checklist, enforced by CI (clippy `-D warnings`, CodeQL, cargo-deny, fuzz, tests) |
| 1.5.4 | L1L2 | Pass | Output encoding at the interpreter: MiniJinja renders with HTML autoescape (`rendering.rs`) |
| 1.7.1 | L1L2 | Partial | `logging::log_value` encodes caller-controlled fields, but there is no central logger: the host application owns log routing |
| 1.10.1 | L1L2 | Partial | Every push/PR runs the CI gates; review approval is a single-maintainer process and branch protection is repository configuration, not code |
| 1.11.1 | L1L2 | Pass | Components are documented by security function in ADR 0006 and the crate docs |
| 1.14.3 | L1L2 | Partial | `cargo-deny` gates advisories on every CI run; automated dependency updates are not configured in the repository |
| V1.2/V1.3/V1.4 (auth/session/access) | - | N/A | no identities, sessions or access decisions exist in the library |
| V1.6 (key lifecycle) | - | Partial | Keys are bytes-in/never-logged; `key_id` rotation is supported (repeatable CLI `--key-file`); storage is the deployer's duty |
| V1.8/V1.9 | - | N/A | the library neither classifies caller data nor opens connections; TLS and secret storage are deployer duties |

## V5 - Validation, Sanitization and Encoding

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 5.1.3 | L1L2 | Pass | Positive validation of layout/operators/masks (allow-listed values, fail-closed `Error`); free-text data is output-encoded instead of restricted |
| 5.1.4 | L1L2 | Partial | The envelope is validated against the schema keys/types and deep field rules fail closed incrementally; there is no serde derive validation |
| 5.2.2 | L1L2 | Pass | `DEFAULT_MAX_BYTES`/`DEFAULT_MAX_ROWS` enforced before shaping for every output; payload `meta.limits` may only tighten; nesting depth bounded |
| 5.2.4 | L1L2 | Pass | No dynamic code execution: `#![forbid(unsafe_code)]`, no `eval` equivalent, templates are data-driven MiniJinja |
| 5.2.5 | L1L2 | Pass | MiniJinja with HTML autoescape; templates cannot run native code |
| 5.2.6 | L1L2 | Pass | Rendering performs no server-side fetch: external resources are blocked by default in Chromium and rejected by the WeasyPrint shim |
| 5.2.7 | L1L2 | Pass | SVG is generated, never user-supplied: numeric/geometry interpolation only, colors allow-listed, JavaScript disabled at render |
| 5.3.1/5.3.2 | L1L2 | Pass | Context-correct HTML escaping with locales/Unicode preserved (`escapes_untrusted_values` and formatting tests) |
| 5.3.3 | L1L2 | Pass | Stored-XSS regressions: `<script>`/event handlers render inert |
| 5.3.9 | L1L2 | Pass | Template path traversal blocked (`safe_join`, tested); `validate_template_dir` rejects missing directories |
| 5.5.3 | L1L2 | Pass | JSON parsed with `serde_json`; the TOON parser is depth-guarded and fails closed |
| rest of V5 | - | N/A | no HTTP parameters, redirects, WYSIWYG, SQL, LDAP, OS shell, XPath or XML parsing in scope |

## V6 - Stored Cryptography

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 6.2.1 | L1L2 | Pass | `verify_pdf` never panics: malformed bytes report `valid: false` with a reason; decryption and font audit fail closed on a wrong password without echoing it |
| 6.2.2 | L2L3 | Pass | HMAC-SHA256 (`hmac`/`sha2`), Ed25519 (`ed25519-dalek`) and AES-256 PDF encryption (`lopdf`); no custom crypto |
| 6.2.3/6.2.4/6.2.6 | L1L2 | Pass | AES-256 (R6) PDF encryption; the cipher is fixed by ISO 32000 |
| 6.2.5 | - | N/A | no weak cipher or mode is offered |
| 6.2.7 | L2 | Pass | The envelope (hash + metadata including `key_id`) is signed; tampering breaks verification |
| 6.2.8 | L2 | Pass | Constant-time HMAC comparison (`subtle`); Ed25519 verification is constant-time by construction |
| 6.3.1 | L1L2 | Pass | Keys from `getrandom`; keygen/sign enforce >= 32 bytes; verification accepts legacy short keys with a warning |
| 6.4.1/6.4.2 | L2L3 | Partial | The library never persists or logs keys or PDF passwords and supports rotation; vault/HSM storage stays with the deployer |
| V6.1.x | - | N/A | PDF encryption is opt-in output protection, not PII at-rest storage |

## V7 - Error Handling and Logging

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 7.1.1/7.1.2 | L1L2 | Pass | Secrets and payload bodies are never logged; error messages name fields and shapes, never report values (ADR 0006) |
| 7.3.1 | L1L2 | Pass | `logging::log_value` escapes CR/LF/tabs, ANSI/control characters and Unicode separators, with bounded length; the host owns logger installation |
| 7.4.1 | L1L2 | Pass | Signature verification returns a generic verdict; the CLI exits `0/1/2` without internals |
| 7.4.2 | L1L2 | Pass | Fail-closed errors across inputs, layout, export, signing and PDF backends |
| rest of V7 | - | N/A | no authentication decisions or centralized log pipeline in the library |

## V10 - Malicious Code

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 10.1.1 | L3 | Pass | CodeQL for Rust, `cargo-deny`, clippy `-D warnings`, fuzz targets and the test suite run in CI |
| 10.2.3 | L3 | Partial | No hardcoded secrets (keys are generated at runtime); no dedicated secret scanner is configured |
| 10.3.2 | L1L2L3 | Pass | No auto-update or remote code execution: JavaScript disabled, no link fetch, no dynamic imports |

## V12 - Files and Resources

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 12.1.1 | L1L2 | Pass | Operator quota caps enforced fail-closed for every output; payload limits may only tighten them; recursion guards bound nesting |
| 12.3.1/12.3.2/12.3.5 | L1L2 | Pass | Template names cannot escape the template directory (tested); user metadata never touches filesystem APIs |
| 12.3.3 | L1L2 | Pass | No remote file inclusion: external resources blocked, links stripped |
| 12.3.6 | L1L2 | Pass | No remote libraries in the output; JavaScript disabled |
| 12.6.1 | L1L2L3 | Pass | Outbound http(s) from Chromium is deny-by-default with a per-page guard; `allowed_hosts` is allow-listed from the API/CLI, never from the payload |

## V13 - API and Web Service

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 13.2.2 | L1L2 | Pass | `payload_schema()` is published and the envelope is validated fail-closed at every entry point |
| rest of V13 | - | N/A | no HTTP API, sessions, cookies, CORS, GraphQL or XML in the library |

## V14 - Configuration

| Req | Lvl | Verdict | Evidence |
| --- | --- | --- | --- |
| 14.1.3 | L2L3 | Partial | JavaScript off, minimal browser flags, headless sandbox per framework guidance; host/server hardening is the deployer's duty |
| 14.2.1 | L1L2 | Pass | `cargo-deny` runs on every CI build |
| 14.2.4 | L2L3 | Partial | Dependencies come from crates.io and are gated by cargo-deny; GitHub Actions use major tags (`@v4`) rather than SHA pins |
| 14.2.5 | L2L3 | Partial | CycloneDX SBOM attached to GitHub releases; no Sigstore attestations are published |
| 14.3.2 | L1L2 | Pass | No debug mode, verbose errors or tracebacks in outputs |
| rest of V14 | - | N/A | no HTTP headers, CORS or server surface in the library |

## Gaps accepted (deliberate, tracked)

1. Secrets management (vault/HSM storage) lives with the deployer; rotation
   across keys is library-supported and the library guarantees never-log and
   never-persist.
2. Verification accepts legacy HMAC keys shorter than 32 bytes for existing
   seals (with a warning); new keys are >= 32 bytes.
3. Dependency updates and branch protection are repository settings, not code:
   cargo-deny gates advisories, but Dependabot and required reviews are not
   configured in the repository.
4. Actions are pinned to major tags; SHA pinning would harden the supply chain
   and is tracked as a follow-up.
