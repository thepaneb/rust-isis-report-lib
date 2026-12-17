# ADR 0007: Testes e paridade com o Python

- Status: aceito
- Data: 2026-12-02

## Contexto

A biblioteca Python é a referência de comportamento. Portar seus testes um a um
é útil, mas igualdade de string é rígida demais para whitespace de HTML e fraca
demais para XLSX/PDF. Os testes precisam rodar em Linux, Windows e macOS,
enquanto o Chromium nem sempre está disponível e a stack completa
Polars/DuckDB/Arrow é cara de compilar.

## Decisão

- Gerar fixtures golden a partir da biblioteca Python em `parity/golden/`:
  payload, HTML, CSV e texto para `simple`, `nested`, `sections`, `formatting`,
  `rtl`, `missing` e `footnotes`.
- Comparar HTML após normalização de whitespace; comparar CSV/texto exatamente.
- Para XLSX, abrir o arquivo e comparar células/notas/estilos/formatos de número
  semanticamente contra expectativas geradas pelo openpyxl (valores,
  negrito/itálico, preenchimento, cor da fonte, borda superior, nomes de aba),
  além de painéis congelados, autofiltro, títulos de impressão, gráficos nativos
  e datas.
- Para PDF, verificar estrutura/texto/caixas de página com `lopdf` e o
  comportamento de artefatos/debug com Chrome real; manter esses testes
  `#[ignore]` e rodá-los em job dedicado da CI.
- Consolidar os testes de regressão em `tests/regressions.rs` (um binário) mais
  `parity.rs` e `cli_e2e.rs` para manter o tempo de link limitado. Incluir
  property tests com `proptest` e testes de CLI que executam o binário real.
- Rodar `fmt`, `clippy -D warnings`, `cargo-deny`, MSRV 1.89, testes all-features
  no Linux, testes `cli` em Windows/macOS, e o e2e de PDF com Chrome na CI.

## Consequências

- Falhas apontam para um fixture/célula/propriedade específica em vez de um diff
  gigante de bytes.
- Os testes de PDF continuam opcionais localmente, mas obrigatórios na CI.
- Os fixtures do Python são a fonte da verdade quando o comportamento é
  ambíguo.
