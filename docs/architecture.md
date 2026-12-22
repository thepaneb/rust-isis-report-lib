# Architecture and capabilities

This document describes the current architectural model (R1) and the PDF
backend capability matrix. It is a boundary map; normative behavior lives in
code and ADRs.

## Layers

| Layer | Modules | Responsibility |
| --- | --- | --- |
| Domain | `value`, `payload`, `layout`, `formatting`, `crosstab`, `charts`, `themes`, `codes`, `media`, `text`, `toon`, `pyops`, `error`, `options`, `pdf` (types) | Data model, normalization, layout, formatting, pure rules. |
| Application | `service`, `report` | Preparation/validation/quotas and render/export/PDF orchestration. |
| Rendering/export | `rendering`, `export`, `skills` | HTML and tabular/document outputs. |
| PDF infra | `pdf_backend/*`, `pdf_attachments`, `signing`, `pades` | Backend rendering, post-processing, attachments, signing. |
| Adapters | `cli`, `mcp`, `wasm`, `python`, `inputs`, `logging`, `api` | IO/integration edges. |

Rules (enforced by `tests/architecture.rs`): domain does not depend on
application/adapters/infra; application does not depend on adapters; infra does
not depend on pipeline/interface.

## Ports

- `PdfRenderer` (`pdf.rs`): backend rendering contract.
- Shared PDF post-processing pipeline (`pdf_backend/metadata.rs`,
  `structure.rs`, `pdfa.rs`): metadata/XMP, PDF/UA, PDF/A, artifacts,
  attachments, encryption and validation.
- Signing: `signing`/`pades`.

## PDF capability matrix

| Capability | Chromium | Fulgur | WeasyPrint (shim) |
| --- | --- | --- | --- |
| HTML/CSS render | Yes (CDP) | Yes (Blitz/Krilla) | External |
| PDF/UA-1 | Yes | Yes (shared post-processing) | No |
| PDF/UA-2 | Yes | Yes (shared post-processing; depends on generated structure) | No |
| PDF/A-1/2/3/4 | Yes | Yes (shared post-processing) | No |
| Attachments | Yes | No (fail-closed) | No |
| Encryption | Yes | No (fail-closed) | No |
| Header/footer templates | Yes | No | No |
| Page ranges/scale/timeout | Yes | No | No |
| debug_dir/trace | Yes | No | No |
| allowed_hosts | Yes | No | No |
| Tagging/outline | Yes | Yes | Limited |

Notes:
- Fulgur: the engine's own UA validator is disabled (`pdf_ua(false)`) and
  conformance is applied by shared post-processing.
- PDF/A-4f requires an attachment; since fulgur does not support attachments,
  4f fails closed.
- This matrix should become code (`PdfBackendCapabilities`) in R2.
ige anexo; como fulgur não suporta anexos, 4f falha fechado.
- A matriz deve ser promovida a código (`PdfBackendCapabilities`) no R2.
