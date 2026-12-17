# ADR 0001: Layout do workspace e publicação

- Status: aceito
- Data: 2026-12-02

## Contexto

O projeto é uma porta em Rust da biblioteca Python `isis-report-lib`. Ele precisa
expor um único crate que os usuários possam publicar e usar como dependência,
enquanto o backend de PDF Chromium/CDP puxa uma árvore de dependências grande
(`chromiumoxide`, Tokio, Reqwest). O backend começou como crate separado, mas o
`cargo publish` rejeita dependências de caminho sem versão publicada.

## Decisão

- Manter um workspace Cargo com dois membros:
  - `crates/isis-report-lib`: o crate público (`isis-report-lib`, lib
    `isis_report_lib`, binário `isis-report`).
  - `crates/isis-report-pdf`: uma fachada de compatibilidade com
    `publish = false`.
- Implementar o backend de PDF dentro do crate público em
  `src/pdf_backend.rs`, condicionado pela feature `pdf`.
- Publicar apenas `isis-report-lib`. A fachada depende de um `isis-report-lib`
  versionado por caminho, para continuar funcionando dentro do workspace.
- Fixar a MSRV do workspace em Rust 1.89 (exigida pela versão do `zip` usada pelo
  `rust_xlsxwriter`).

## Consequências

- Um único `cargo publish -p isis-report-lib` entrega a biblioteca, a CLI e o
  backend de PDF.
- As dependências de PDF continuam opcionais; quem não usa PDF não paga pelo
  Chromium.
- A fachada serve aos consumidores existentes do workspace, mas não é publicada.
- A MSRV é verificada na CI com `cargo check -p isis-report-lib --features cli`.
