# ADR 0008: Camadas, portas e pipeline de conformidade de PDF

- Status: accepted
- Date: 2026-12-21

## Contexto

O crate `isis-report-lib` cresceu para cobrir domínio de relatório, serviços de
aplicação, renderização/exportação, múltiplos backends de PDF (Chromium,
fulgur, WeasyPrint) e adapters de borda (CLI, MCP, WASM, Python). A superfície
pública 2.0 já está curada, mas os limites internos ainda são sustentados por
convenção: a estrutura de módulos mistura domínio, aplicação e infraestrutura,
e o caminho PDF tem decisões de capacidade espalhadas por backend.

O incidente recente do fulgur mostrou o risco: o backend produzia PDF, mas não
passava pelo mesmo pós-processamento de conformidade que o Chromium. A correção
exigiu reaproveitar o pipeline compartilhado.

## Decisão

- Adotar um modelo em camadas com dependências direcionadas para dentro:
  - **Domínio**: modelo e regras puras (`value/payload/layout/formatting/...`).
  - **Aplicação**: orquestração e casos de uso (`service/options/report`).
  - **Render/exportação**: HTML e formatos tabulares.
  - **Infra de PDF**: backends de render e pós-processamento (`pdf_backend/*`,
    `pades/signing`).
  - **Adapters**: CLI/MCP/WASM/Python/entradas.
- Tornar explícitas as portas:
  - `PdfRenderer` para renderização por backend.
  - Pipeline de pós-processamento PDF compartilhado (metadata, artefatos, PDF/UA,
    PDF/A, anexos, criptografia, validação) como ponto único de conformidade.
- Modelar capacidades de backend (matriz de suporte/fail-closed) para validar
  combinações de perfil/opções antes do render/pós-processamento.
- Evoluir incrementalmente:
  - R1: documentar fronteiras e guardrails.
  - R2: centralizar capacidades e roteamento do pipeline.
  - R3+: fatiar service/adapters em use-cases finos.
- Regras mecânicas: `tests/architecture.rs` permanece como fitness function das
  dependências.

## Consequências

- Novos backends devem integrar pela porta e pelo pipeline comum, não por
  atalhos.
- Limitações de backend ficam explícitas (matriz) e testáveis.
- O código pode continuar em um crate por enquanto; a separação física
  (`isis-report-pdf`) fica para quando for publicável.
- Refatorações de service/adapters podem ser feitas em PRs pequenos sem quebrar
  a API pública.
