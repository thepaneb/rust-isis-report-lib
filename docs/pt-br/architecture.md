# Arquitetura e capacidades

Este documento descreve o modelo arquitetural atual (R1) e a matriz de
capacidades dos backends de PDF. É um mapa de fronteiras; o comportamento
normativo está no código e nos ADRs.

## Crates

O workspace divide a superfície em três crates (veja o [ADR 0009](adr/0009-workspace-split.md)):

- `isis-report-core`: `Value`, `pyops`, logging, `Meta` e `Limits`.
- `isis-report-pdf`: vocabulário de PDF, backends Chromium/fulgur/WeasyPrint e pós-processamento de conformidade.
- `isis-report-lib`: pipeline de relatório e adapters CLI/MCP/WASM/Python (reexporta os tipos de PDF e do core).

## Camadas

| Camada | Módulos | Responsabilidade |
| --- | --- | --- |
| Domínio | `value`, `payload`, `layout`, `formatting`, `crosstab`, `charts`, `themes`, `codes`, `media`, `text`, `toon`, `pyops`, `error`, `options`, `pdf` (tipos) | Modelo de dados, normalização, layout, formatação, regras puras. |
| Aplicação | `service`, `report` | Preparação/validação/limites e orquestração de render/export/PDF. |
| Render/exportação | `rendering`, `export`, `skills` | HTML e saídas tabulares/documentais. |
| Infra PDF | `pdf_backend/*`, `pdf_attachments`, `signing`, `pades` | Render por backend, pós-processamento, anexos, assinatura. |
| Adapters | `cli`, `mcp`, `wasm`, `python`, `inputs`, `logging`, `api` | Bordas de IO/integração. |

Regras (aplicadas por `tests/architecture.rs`): domínio não depende de
aplicação/adapters/infra; aplicação não depende de adapters; infra não depende
de pipeline/interface.

## Portas

- `PdfRenderer` (`pdf.rs`): contrato de renderização por backend.
- Pipeline de pós-processamento PDF compartilhado (`pdf_backend/metadata.rs`,
  `structure.rs`, `pdfa.rs`): metadata/XMP, PDF/UA, PDF/A, artefatos, anexos,
  criptografia e validação.
- Assinatura: `signing`/`pades`.

## Matriz de capacidades PDF

| Capacidade | Chromium | Fulgur | WeasyPrint (shim) |
| --- | --- | --- | --- |
| Render HTML/CSS | Sim (CDP) | Sim (Blitz/Krilla) | Externo |
| PDF/UA-1 | Sim | Sim (pós-processamento compartilhado) | Não |
| PDF/UA-2 | Sim | Sim (pós-processamento compartilhado; depende da estrutura gerada) | Não |
| PDF/A-1/2/3/4 | Sim | Sim (pós-processamento compartilhado) | Não |
| Anexos | Sim | Não (fail-closed) | Não |
| Criptografia | Sim | Não (fail-closed) | Não |
| Header/footer templates | Sim | Não | Não |
| Page ranges/scale/timeout | Sim | Não | Não |
| debug_dir/trace | Sim | Não | Não |
| allowed_hosts | Sim | Não | Não |
| Tagging/outline | Sim | Sim | Limitado |

Notas:
- Fulgur: o validador UA interno é desativado (`pdf_ua(false)`) e a
  conformidade é aplicada pelo pós-processamento compartilhado.
- PDF/A-4f exige anexo; como fulgur não suporta anexos, 4f falha fechado.
- A matriz já está em código: `PdfBackend::capabilities()` retorna o `PdfBackendCapabilities` público, e a validação de requisições do backend usa isso.
