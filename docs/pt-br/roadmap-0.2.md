# Plano 0.2.0: ergonomia e estabilidade da API

## Objetivo

Encurtar e tornar mais descoberto o caminho comum de JSON/linhas até
HTML/CSV/XLSX/PDF, sem quebrar usuários existentes. A release é **aditiva, com
depreciações documentadas**; nenhuma API pública é removida antes do `1.0`.

## Princípios

- Manter todas as funções atuais e aliases compatíveis com o Python funcionando.
- As APIs novas delegam ao service/pipeline existente; sem segunda
  implementação.
- Todo ponto de entrada novo tem rustdoc, doctest e nota de migração.
- Depreciações geram avisos com caminho de substituto e permanecem até o `1.0`.
- Checks de semver, cobertura e os gates de performance continuam verdes.

## Status

- **M1 implementado** (2026-12-03): `ReportBuilder`/`Report`, `RenderOptions`,
  `CsvOptions`, `TextOptions`, `XlsxOptions`, setters encadeáveis de `Meta` e
  re-exports na raiz. Os testes cobrem o builder, exportações
  HTML/CSV/texto/XLSX, aperto de quotas, erros de append em não-array, entradas
  JSON/TOON e o caminho PDF do Chromium (ignorado).
- **M2 implementado** (2026-12-03): `#![warn(missing_docs)]` está habilitado e
  reporta zero docs faltando para as features padrão e todas. Doctests cobrem o
  builder, `ReportService`/`prepare_report` e os adaptadores JSON/CSV/linhas.
  README, guia de migração e `quickstart` mostram o builder primeiro. Nenhum
  item público é depreciado no 0.2.0 (veja abaixo).
- **M3 lançado** (2026-12-03): testes all-features, 6 doctests, clippy, docs,
  pacote e checks de semver verdes; cobertura de linhas de 92,28% com
  `--include-ignored`. `0.2.0` foi publicada via Trusted Publishing com o SBOM
  anexado: [crates.io](https://crates.io/crates/isis-report-lib/0.2.0),
  [docs.rs](https://docs.rs/isis-report-lib/0.2.0/isis_report_lib/),
  [release do GitHub](https://github.com/thepaneb/rust-isis-report-lib/releases/tag/v0.2.0).
- **Próximo:** planejar o `0.3.0` quando pedido.

## Marcos

### M1: Pontos de entrada tipados (aditivo)

- [x] `ReportBuilder`/`Report`:
  - título, subtítulo, empresa, locale, moeda, direção
  - layout e dados de `Value`, `serde_json::Value`, linhas ou TOON
  - validação no `build()` com as regras de payload existentes
- [x] Structs de opção `RenderOptions`, `CsvOptions`, `TextOptions`,
  `XlsxOptions` com `Default` e igualdade por valor.
- [x] `MetaBuilder` ou setters encadeáveis de `Meta` para metadados comuns.
- [x] `impl From<serde_json::Value> for Value` e pequenas conversões escalares.
- [x] Re-exportar os tipos novos na raiz do crate e documentar os gates de
  feature.

Esboço de alvo:

```rust
use isis_report_lib::{CsvOptions, RenderOptions, Report};

let report = Report::builder()
    .title("Sales")
    .locale("en-US")
    .layout(serde_json::json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency"}
    }))
    .data(serde_json::json!([{"product": "Pen", "total": 12.5}]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
```

`inline_css: true` exige a feature `email`.

### M2: Documentação e depreciações

- [x] Habilitar `#![warn(missing_docs)]` e documentar os itens públicos.
- [x] Chegar a zero avisos de docs faltando (100% dos itens públicos) nas
  features padrão e todas, superando a meta de 80%.
- [x] Adicionar doctests para o builder, `ReportService`/`prepare_report` e os
  adaptadores de entrada JSON/CSV/linhas.
- [x] Atualizar README, guia de migração e exemplos para mostrar o caminho novo
  primeiro.
- [x] Depreciar só aliases claramente redundantes, nunca pontos de entrada de
  compatibilidade com o Python; manter todo item depreciado funcionando até o
  `1.0`.

#### Depreciações

Nenhum item público é depreciado no 0.2.0. Os aliases existentes são ou nomes
compatíveis com o Python (`agenerate_*`, `arender_*`, `TabularReportService`) ou
APIs de conveniência sem substituto estritamente melhor, então depreciá-los
agora criaria churn sem ganho de migração.

### M3: Validação e release

- [x] Adicionar cobertura de compilação/doctest para a API nova.
- [x] Rodar `cargo semver-checks` contra `0.1.1`; esperar apenas adições.
- [x] Manter a cobertura acima de 90% e os budgets de performance cumpridos.
- [x] Lançar `0.2.0` pelo workflow OIDC `Release` com SBOM.

## Política de compatibilidade

| Mudança | Permitida no 0.2.0 |
| --- | --- |
| Tipos/funções/opções novas | Sim |
| Implementações de trait novas | Sim |
| Aviso de depreciação com substituto | Sim |
| Remoção ou mudança de assinatura | Não, não antes do 1.0 |
| Mudança de comportamento na API existente | Só com nota de migração documentada |

## Fora do escopo

- Formatos de exportação novos (DOCX, PDF/A, WASM) e I/O streaming; ficam para
  um minor posterior.
- Adaptadores só do Python (pandas/DB-API) continuam N/A.
- Reescrever o modelo de `Value` ou de templates.

## Critérios de aceite

- [x] Testes, exemplos e aliases do Python inalterados.
- [x] `cargo semver-checks` não reporta quebra contra 0.1.1.
- [x] `cargo doc` sem avisos e cobertura de docs da API pública de pelo menos
  80%.
- [x] O builder novo tem doctests e é usado pelo exemplo quickstart.
- [x] Cobertura em 90% ou mais e budgets de performance passando.
- [x] `0.2.0` publicada via Trusted Publishing com o SBOM anexado.

## Riscos

- **Duplicação de API:** wrappers podem divergir do service canônico. Mitigar
  delegando cada método a `ReportService`/`prepare_report`.
- **Carga de documentação:** avisos de docs faltando expõem um backlog grande.
  Entregar docs módulo a módulo e manter o aviso habilitado.
- **Fadiga de depreciação:** só marcar aliases que tenham uma grafia canônica
  estritamente melhor; não depreciar nomes de paridade com o Python.
