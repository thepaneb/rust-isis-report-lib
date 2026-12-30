# Roadmap

> Tradução do roadmap em inglês ([roadmap.md](../roadmap.md)), que é a versão
> canônica e continua sendo atualizado; os números de teste desta página podem
> ficar defasados até a próxima tradução.

Atualizado após a release `2.1.0`.

## Estado atual

- `isis-report-core 2.1.0`, `isis-report-pdf 2.1.0` e `isis-report-lib 2.1.0` estão publicados no crates.io (a biblioteca também no docs.rs).
- A release `v2.0.0` do GitHub inclui o SBOM CycloneDX e os binários da CLI para
  Linux x86_64, macOS arm64 e Windows x86_64; o workflow `Docker` publica a
  imagem no GHCR na mesma tag, e o workflow `Docs` publica o site mdBook no
  GitHub Pages.
- A `2.0.0` implementa o [plano 2.0](plan-2.0.md): a raiz do crate é o contrato
  curado (apenas `cli`, `inputs`, `pades`, `pdf_backend`, `signing`, `wasm` e
  `python` continuam módulos públicos) e as variantes de `Error` carregam
  `Detail { message, field }`. Veja o [guia de upgrade 2.0](upgrade-2.0.md).
- A `1.3.0` completa a família PDF/A (todas as variantes do veraPDF: 1a, 1b,
  2a, 2b, 2u, 3a, 3b, 3u, 4, 4e, 4f), estende a matriz de locales para 20,
  adiciona o site de documentação mdBook, templates de contribuição e um alvo
  de fuzz para o leitor de PDF, e endurece o PDF/A-1 contra transparência.
- A `0.2.1` está **yanked**: o build no docs.rs falhou porque o DuckDB baixa uma
  biblioteca pré-compilada no build; `0.2.2`, `0.3.0`, `0.4.0`, `0.5.0`,
  `0.6.0`, `0.6.1`, `0.6.2`, `0.8.0`, `0.9.0`, `0.10.0`, `0.11.0`, `1.0.0`,
  `1.1.0`, `1.2.0`, `1.3.0` e `2.0.0` a substituem. O trabalho do `0.7.0` saiu
  dentro do `0.8.0` e não foi publicado separadamente.
- Trusted Publishing (OIDC) está ativo; o token de longa duração do crates.io
  foi removido.
- Branch padrão: `main`; releases guiadas por tag (`vX.Y.Z`).
- **619 entradas de teste Rust**, incluindo **11 doctests**; a suíte Python tem
  **38 arquivos / 743 testes** mapeados na [auditoria de paridade](parity.md).
- Cobertura de linhas: **95,87%** localmente com `--include-ignored` (`pdf_backend` 91,17%, `structure.rs` 94,21%, `inspect.rs` 97,65%, `pool.rs` 91,10%, `render.rs` 88,79%, `weasyprint.rs` 96,27%, `pades.rs` 93,92%, `fulgur_backend.rs` 99,62%, `python.rs` 98,95%; a referência anterior da CI com os testes opcionais do veraPDF era 96,20%); o gate da CI é 90%.
- Rustdoc: `#![warn(missing_docs)]` com **zero docs faltando** nas features
  padrão e todas; os doctests cobrem o builder, o service e os adaptadores de
  entrada.
- CI: 14 jobs cobrindo fmt, clippy, semver, compilação dos alvos de fuzz, testes
  em Linux/Windows/macOS, build wasm32, MSRV, cargo-deny, e2e completo de PDF
  Chromium nas três plataformas, budgets de performance, matriz de features,
  cobertura e lint de workflows/Dockerfile. Um workflow `Docker` separado monta
  e envia a imagem GHCR nas tags.
- Distribuição: crate, imagem GHCR, GitHub Action composta, demo, galeria e
  quickstart em PT-BR.

## Agora

- A `2.0.0` entregou a superfície curada e erros tipados (veja o
  [plano 2.0](plan-2.0.md) e o [guia de upgrade](upgrade-2.0.md)), com os
  binários da CLI anexados à release do GitHub.
- Evoluções pós-2.0 no `main`: `diff`, `structure`, `skill`, `chart` na
  CLI/MCP, exportações Markdown/JSON/JSONL e entrada Markdown, gráficos
  treemap/funnel/bullet/box plot, XLSX reproduzível e as ferramentas de
  exportação no MCP.
- Endurecimento de PDF/UA-2 no `main`: tabelas com células mescladas
  (`ColSpan`/`RowSpan`), itens de lista com `LBody`, ordem de `Caption`,
  structure destinations via `ParentTree` e corpus de borda no veraPDF.
- PAdES B-T: `sign_pdf_pades_with_timestamp` embute o atributo não assinado
  `signatureTimeStampToken` RFC 3161.
- A `1.2.0` entregou o endurecimento do corpus PDF/UA-2 (`LBody` sob `LI`, alt
  text de fallback para `Figure`), uma checagem de quota com counting writer que
  evita o buffer JSON completo, budgets de HTML/texto grandes e PDF concorrente,
  e `audit_pdf_fonts_with_password` para documentos criptografados.
- A `1.1.0` entregou PDF/UA-2 atrás de `--pdf-ua-2` (namespace PDF 2.0, reparos
  da árvore de estrutura, structure destinations), PDF/A-1b com streams CIDSet,
  inspeção de PDFs criptografados (`isis-report inspect`) e sign/verify em
  documentos criptografados. O veraPDF aceita `1b`, `ua2` e a combinação
  PDF/A-4e + UA-2. PDF/UA-1 continua o padrão. A galeria cobre os modos novos e
  os caminhos de anexo, segurança e conformidade têm budgets de performance.
- A `1.0.0` entregou a primeira release estável: sem mudanças de código desde
  `0.11.0`, com as políticas de semver, suporte, MSRV, features e depreciação em
  vigor.
- A `0.11.0` entregou leitura de PDFs criptografados (`*_with_password`,
  `decrypt_pdf`, CLI `--password-env`), PDF/A-4 base/4e, o spike de PDF/UA-2, um
  quickstart PT-BR, uma galeria, um demo, uma imagem Docker, uma GitHub Action,
  budgets de anexos e uma suíte maior.
- A `0.10.0` entregou o congelamento do contrato público: `#[non_exhaustive]` em
  opções e enums, documentação de suporte/estabilidade/upgrade e gate de 90% na
  CI.
- A `0.9.0` entregou criptografia AES-256 com senhas de usuário/proprietário e
  permissões, senhas via ambiente na CLI e conflitos PDF/A/PDF/UA fail-closed.
- A `0.8.0` entregou PDF/A-4f (PDF 2.0 + arquivos embutidos) e o trabalho do
  `0.7.0`: links clicáveis do sumário PDF/UA e listagem/extração de anexos na API
  e CLI.
- A `0.6.2` entregou cobertura e paridade: 91,33% de cobertura de linhas no
  `pdf_backend`, 92,59% no total, e a auditoria de paridade com 348 entradas de
  teste Rust.
- A `0.6.1` entregou as correções de conformidade achadas em `0.6.0`: schema de
  extensão XMP `pdfuaid`, supressão de header/footer do Chromium e envelope de
  artefatos para PDF/UA, markup acessível de logo/gráfico e sumário PDF/UA só
  em texto.
- A `0.6.0` entregou anexos de PDF: `PdfAttachment`, arquivos embutidos em
  PDF/A-3b, anexos regulares, CLI `--attach` e validação veraPDF 3b.
- A `0.5.0` entregou PDF/A-2b/3b: output intent ICC sRGB, PDF 1.7 com IDs de
  trailer, XMP `pdfaid`, CLI `--pdf-a` e validação opcional com veraPDF.
- A `0.4.0` entregou PDF corporativo: metadados Info/XMP, marcação PDF/UA,
  renderização acessível, `audit_pdf_fonts`, flags de metadados na CLI e teste
  opcional com veraPDF.
- A `0.3.0` entregou I/O incremental: entradas por reader com limites cedo,
  exportações CSV/texto/XLSX por writer, stdin/stdout na CLI e benchmarks de 100k
  linhas.
- Manter a CI verde e monitorar a release `2.0.0` no crates.io/docs.rs.

## Próximo

- Coletar feedback do `2.0` e planejar o próximo minor.
- Continuar endurecendo o PDF/UA-2 contra documentos reais de clientes.
- Manter a cobertura total acima de 95% e o gate em 90%.
- Revisar os status da matriz de paridade quando um teste Python mudar; as
  contagens são atualizadas por `parity/update_parity_counts.py` (aplicado na
  CI).
- Manter o [checklist de release](release.md) atualizado após cada release.

### Arquitetura

- O workspace está dividido em `isis-report-core` (modelo de valor, metadata,
  limites), `isis-report-pdf` (backends e pós-processamento de conformidade) e
  `isis-report-lib`; os três crates devem ser publicados nessa ordem. Veja o
  [ADR 0009](adr/0009-workspace-split.md).
- A migração 2.0 `*_field` está completa em produção e nos exemplos; apenas os
  testes de `error.rs` que exercitam os construtores legados os chamam
  diretamente.

### Paridade com o Python

- Contribuir upstream com o suporte faltante a PDF/A, PDF/UA-2, anexos e
  criptografia no fulgur em vez de escrever uma engine própria (o
  [spike](spike-pure-rust-html-pdf.md) compara as opções); o shim do WeasyPrint
  permanece como fallback externo.

### Produto e estratégia

- Publicar o pacote JS do wasm (npm): os metadados e o script de build estão
  prontos em `playground/` (`package.json`, `build.sh`, `smoke.js`).

### Performance e determinismo

- Fechar o gap de conformidade do fulgur (board pack/RTL/long/media/notes passam no veraPDF UA-1 e o board pack passa PDF/A-2a/2b/3b e PDF/UA-2 após pós-processamento compartilhado; o validador UA do próprio fulgur é contornado porque rejeita headings opcionais vazios; anexos e criptografia agora usam o pós-processamento compartilhado) e adotá-lo como backend alternativo oficial.

### Documentação e comunidade

- Manter a tradução PT-BR atualizada para novas páginas.

## Adiado ou fora de escopo

- **Filtro de logging do Python:** o Python instala um filtro de logging; o Rust
  expõe o helper seguro `log_value` e deixa a configuração para a aplicação
  (N/A).
- **Pandas / DB-API arbitrária:** só Python; o Rust oferece `from_rows`,
  Arrow, Polars, DuckDB e SQLite.
- **Teste da referência da API:** o Python checa uma referência Markdown; o Rust
  usa rustdoc e docs.rs.
- **Matriz de navegadores:** PDF é só Chromium por desenho; Firefox/WebKit estão
  fora de escopo.
- **Locales adicionais:** a matriz de 20 locales bate com o Babel; outros locales
  usam ICU4X/CLDR e podem diferir em casos extremos.

## Contínuo

- Workflow semanal de `cargo-fuzz`.
- `cargo-semver-checks` contra o crate publicado mais recente.
- `cargo-deny`, MSRV 1.89 e jobs de teste multiplataforma.
- Cobertura e budgets de performance em cada push/PR.

## Links

- [Site da documentação](https://thepaneb.github.io/rust-isis-report-lib/book/)
- [Checklist de release](release.md)
- [Política de suporte](support.md)
- [Conformidade PDF](pdf-conformance.md)
- [Desempenho](performance.md)
- [Estabilidade da API](stability.md)
- [Guia de upgrade 1.0](upgrade-1.0.md)
- [Quickstart (PT-BR)](../quickstart-pt-br.md)
- [Galeria](gallery.md)
- [Board pack de demonstração](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/README.md)
- [Spike de PDF/UA-2](spike-pdf-ua-2.md)
- [Plano 0.2.0 (entregue)](roadmap-0.2.md)
- [Tentativa docs.rs do 0.2.1](roadmap-0.2.1.md)
- [Correção docs.rs do 0.2.2 (entregue)](roadmap-0.2.2.md)
- [Plano 0.3.0: I/O incremental e escala (entregue)](roadmap-0.3.0.md)
- [Plano 0.4.0: PDF corporativo (entregue)](roadmap-0.4.0.md)
- [Plano 0.5.0: PDF/A-2b/3b (entregue)](roadmap-0.5.0.md)
- [Plano 0.6.0: anexos de PDF (entregue)](roadmap-0.6.0.md)
- [Plano 0.6.1: correções PDF/A + PDF/UA (entregue)](roadmap-0.6.1.md)
- [Plano 0.7.0: links PDF/UA e leitura de anexos (entregue no 0.8.0)](roadmap-0.7.0.md)
- [Plano 0.8.0: PDF/A-4f (entregue)](roadmap-0.8.0.md)
- [Plano 0.9.0: AES-256 e permissões (entregue)](roadmap-0.9.0.md)
- [Plano 0.10.0: release candidate do 1.0 (entregue)](roadmap-0.10.0.md)
- [Plano 0.11.0: leitura criptografada, PDF/A-4 base/4e, docs e escala (entregue)](roadmap-0.11.0.md)
- [Adaptadores de entrada por feature](feature-gated-inputs.md)
- [Auditoria de paridade](parity.md)
- [Guia de migração do Python](migration-python.md)
- [Toolbox de migração](migration-toolbox.md)
- [Migração do JasperReports](jasper-migration.md)
- [ADRs](adr/README.md)
- [Changelog](https://github.com/thepaneb/rust-isis-report-lib/blob/main/CHANGELOG.md)
