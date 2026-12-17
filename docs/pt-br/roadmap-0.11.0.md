# Plano 0.11.0: features pós-release-candidate, docs e escala

## Objetivo

Entregar o trabalho deixado de fora deliberadamente no release candidate `0.10.0`: leitura de PDFs criptografados, as variantes de PDF/A-4 restantes, um spike de PDF/UA-2, a superfície de docs/adoção, medições de performance e o próximo aperto de cobertura. Tudo continua aditivo.

## Escopo

1. **Leitura de PDFs criptografados**
   - `list_pdf_attachments_with_password` e
     `extract_pdf_attachment_with_password`.
   - `decrypt_pdf` devolve bytes sem criptografia.
   - CLI `attachments list|extract --password-env`.
2. **Conformidade PDF**
   - `PdfAConformance::A4` (base) e `A4e`: PDF 2.0, `pdfaid:part=4`,
     `pdfaid:conformance` opcional (`E`/`F`), `pdfaid:rev=2020`, sem dicionário
     Info.
   - Base `4` rejeita anexos; `4e` e `4f` os permitem.
   - PDF/A-4 de qualquer nível não combina com PDF/UA-1.
   - Um spike documentado de PDF/UA-2 ([spike-pdf-ua-2.md](spike-pdf-ua-2.md)).
3. **Docs e adoção**
   - Quickstart PT-BR, galeria com saídas commitadas, payload de demonstração
     executável, Dockerfile + workflow GHCR e uma GitHub Action composta.
4. **Performance e escala**
   - Listar anexos nunca descomprime os dados do payload.
   - Budgets de performance para listagem/extração de anexos.
   - Um benchmark criterion para o leitor de anexos.
5. **Qualidade**
   - Testes novos de casos extremos nos módulos.
   - Cobertura acima de 95% com gate de 90% na CI.

## Decisões

- A leitura criptografada é aditiva: as funções existentes continuam falhando
  fechado com entrada criptografada, e as variantes `*_with_password` recebem
  `Option<&str>`.
- Senhas na CLI vêm só de variáveis de ambiente, como no `0.9.0`.
- A conformidade PDF/A-4 base não tem elemento `pdfaid:conformance`;
  `conformance()` devolve string vazia para ela.
- PDF/UA-2 continua um spike: a lista empírica de gaps está documentada, mas
  nenhuma saída alega UA-2 ainda.
- Os assets de docs são saída real da CLI a partir de `demo/board_pack.json`.

## Fora do escopo

- Alegar conformidade PDF/UA-2.
- PDF/A-1b (o Chromium emite PDF 1.7 com transparência).
- Paridade de logger/pandas/DB-API do Python.

## Critérios de aceite

- [ ] `cargo test --workspace --all-features` passa.
- [ ] `cargo clippy --workspace --all-features --all-targets -- -D warnings`
      passa.
- [ ] `cargo fmt --all -- --check` passa.
- [ ] Matriz de features passa (`--no-default-features`, cada feature,
      `--all-features`).
- [x] O veraPDF aceita `2b`, `3b`, `4`, `4e`, `4f` e `ua1` localmente.
- [x] PDFs criptografados podem ser listados, extraídos e descriptografados com
      a senha de usuário ou proprietário; senha errada falha fechado.
- [x] `perf_check` passa com os budgets novos de anexos.
- [x] Cobertura total de linhas de 95,82% com os testes opcionais de veraPDF
      (95,16% sem); o gate da CI é 90%, `pdf_backend` 95,15% (92,56% sem
      veraPDF) e `cli` 95,50%.
- [x] A imagem Docker compila, roda `isis-report --version` e gera um relatório
      PDF/UA.
- [x] A action e o demo estão documentados e reproduzíveis.
- [x] `0.11.0` publicada via Trusted Publishing com o SBOM.
