# ADR 0009: Crates core, PDF e biblioteca

- Status: aceito
- Data: 2026-12-23
- Substitui: [ADR 0001](0001-workspace-and-publishing.md)

## Contexto

O ADR 0001 mantinha o backend de PDF dentro do `isis-report-lib` e deixava o
`isis-report-pdf` como fachada não publicada, porque o `cargo publish` rejeita
dependência de caminho sem versão publicada. Mover o Chromium para o crate de
PDF exige que o `isis-report-lib` dependa dele, o que só é possível se o crate
de PDF não depender do lib. O backend de PDF usava `Value`, `Meta`, `Limits`,
`pyops` e os helpers de logging do lib, o que formava um ciclo.

## Decisão

- Separar as peças compartilhadas e sem dependências no `isis-report-core`:
  `Value`, `pyops`, logging, `Meta`, `Limits` e o parser de limites.
- Mover o vocabulário de PDF (`pdf.rs`), os backends (`pdf_backend/*`, incluindo
  o pool do Chromium, o shim do WeasyPrint e o fulgur), o pós-processamento de
  conformidade e os helpers de anexos para o `isis-report-pdf`.
- O `isis-report-pdf` depende só do `isis-report-core` (mais crates de PDF).
  O `isis-report-lib` depende dos dois e reexporta os tipos de PDF em
  `pdf_backend` e na raiz, sem mudar caminhos públicos.
- Manter a versão do workspace sincronizada e publicar na ordem de
  dependência: `isis-report-core`, `isis-report-pdf`, `isis-report-lib`. O
  workflow `Release` faz isso.

## Consequências

- O backend de PDF evolui de forma independente e a porta `PdfRenderer` é o
  único ponto de acoplamento.
- Três crates por release, em ordem; um erro deixa a versão meio publicada.
- O `isis-report-pdf` mantém dev-dependência do `isis-report-lib` para os testes
  de integração entre crates (o Cargo permite ciclo via dev-dependência).
- A superfície pública não muda do ponto de vista de quem usa a biblioteca.
