# Auditoria de paridade Python → Rust

> Tradução da auditoria em inglês ([parity.md](../parity.md)), que é a versão
> canônica; as contagens podem ficar defasadas até a próxima tradução.

Referência: `tests/test_*.py` do Python em
[`thepaneb/isis-report-lib`](https://github.com/thepaneb/isis-report-lib/tree/main/tests).

A suíte Python tem **38 arquivos de teste / 743 funções de teste**. O workspace
Rust tem hoje **610 entradas de teste** (incluindo 11 doctests); as contagens
não são diretamente comparáveis porque vários testes Python são parametrizados
ou cobrem integrações só de Python, enquanto o Rust agrupa casos relacionados em
testes maiores.

Legenda de status:

- **Exact**: port direto com os mesmos casos de comportamento.
- **Covered**: comportamento exercitado por um ou mais testes Rust, às vezes
  espalhados por módulos.
- **Partial**: caminhos principais cobertos; restam casos só de Python ou de
  falha.
- **Distributed**: o arquivo Python cobre vários subsistemas; os testes Rust são
  divididos por módulo.
- **N/A**: comportamento específico do Python que não se aplica ao desenho Rust.

## Matriz

| Arquivo de teste Python | Testes | Cobertura Rust | Status |
| --- | ---: | --- | --- |
| `test_accessibility.py` | 4 | `rendering::tests` (estrutura, níveis de heading, cabeçalhos de spanner, rótulos de logo/gráfico e contraste WCAG da paleta) | Covered |
| `test_api_docs.py` | 1 | rustdoc/docs.rs; `cargo doc -D warnings`, quickstart no nível do crate | N/A |
| `test_artifacts.py` | 8 | `pdf_backend::tests` (marca/envolve conteúdo sem tag como artefato e idempotência) | Covered |
| `test_charts.py` | 18 | `charts::tests`, `charts::extra_tests` | Covered |
| `test_cli.py` | 63 | `cli::tests`, `cli::extra_tests`, `tests/cli_e2e.rs` | Covered |
| `test_codes.py` | 3 | `codes::tests`, testes CLI `qr` e MCP `qr_code` (feature `barcode`) | Covered |
| `test_concurrency.py` | 1 | `tests/regressions/export_edges.rs` (CSV, XLSX reproduzível e HTML concordam entre threads) | Covered |
| `test_crosstab.py` | 9 | `crosstab::tests`, `crosstab::extra_tests`, testes de export/service | Covered |
| `test_demo.py` | 1 | `examples/quickstart`, exemplos do README | N/A |
| `test_email.py` | 5 | `tests/regressions/email.rs` | Exact |
| `test_errors.py` | 7 | `error::tests` (construtores, kinds, campos) e caminhos de erro em service/CLI; hierarquia de exceções e TypedDicts do Python viram `ErrorKind` e structs de opções | Covered |
| `test_export.py` | 80 | `export::tests`, `export_edges`, testes XLSX de paridade, `expressiveness` | Covered |
| `test_expressiveness.py` | 8 | `tests/regressions/expressiveness.rs` | Exact |
| `test_footnotes.py` | 5 | `parity::footnotes`, `formatting`, `layout` | Covered |
| `test_formatting.py` | 50 | `formatting::tests`, `formatting::extra_tests`, matriz de locales; `Formatter`/`formatter_for`, exports raiz de `match_rule`/`sparkline_text` | Covered |
| `test_inputs.py` | 38 | `inputs::tests`, `inputs_edges`; `ExcelOptions` (índice de aba, linha de cabeçalho, limite, cabeçalhos duplicados) e `XmlOptions` (controle de coerção, reader); pandas/DBAPI são N/A | Partial |
| `test_layout.py` | 40 | `layout::tests`, `layout_edges`, fixtures de paridade | Covered |
| `test_logging_utils.py` | 10 | `logging::tests` (só `log_value`) | Partial |
| `test_media.py` | 15 | `media::tests`, `media::extra_tests`, `regressions/media.rs` | Covered |
| `test_missing_data.py` | 5 | `parity::missing_data`, `layout_edges` | Covered |
| `test_pdf_backends.py` | 16 | `pdf_backend::tests` (resolução do backend por `ISIS_REPORT_PDF_BACKEND`, validações fail-closed do shim WeasyPrint, CSS de página/rodapé e rejeição de perfil); stubs Playwright/WeasyPrint da API Python são N/A | Partial |
| `test_pdf_debug.py` | 13 | `pdf_backend::tests` (diretório de debug, tamanho, artefatos, limpeza em falha) | Covered |
| `test_pdf_e2e.py` | 15 | testes e2e de `pdf_backend` ignorados, testes PDF de `api_aliases` | Covered |
| `test_pdf_optional.py` | 3 | O gating por feature do Cargo substitui imports opcionais | N/A |
| `test_pdf_options.py` | 11 | `pdf_backend::tests`, `service::tests` | Covered |
| `test_pdf_metadata.py` | 77 | `pdf_backend::tests` (Info/XMP, variantes PDF/A, criptografia, auditoria de fontes, assinatura) | Covered |
| `test_pdf_metadata_service.py` | 13 | `service::tests`, `pdf_backend::tests` | Covered |
| `test_pdf_pool.py` | 19 | `pdf_backend::tests` (reuso do pool, limites, ociosidade, recuperação) | Covered |
| `test_properties.py` | 13 | `tests/regressions/properties.rs` | Exact |
| `test_report.py` | 8 | `report::tests` (builder, reuso de preparação, exports Markdown/JSON/JSONL, TOON/JSON/value, limites, pipeline PDF); repr de Jupyter e context manager são só Python | Covered |
| `test_rtl.py` | 3 | `parity::rtl`, `rendering::tests` | Covered |
| `test_security.py` | 18 | `regressions/security.rs`, testes de permissão em rendering/email/signing/CLI | Covered |
| `test_service.py` | 96 | `service::tests`, `service_edges`, `api_aliases`, testes de PDF/payload/export, macros de componentes | Distributed |
| `test_signing.py` | 31 | `signing::tests`, `signing_edges`, testes de sign/verify da CLI | Covered |
| `test_sparkline.py` | 5 | `charts`, `formatting`, `expressiveness` | Covered |
| `test_text_export.py` | 7 | `text::tests`, `regressions/text_export.rs`, aliases async | Covered |
| `test_themes.py` | 5 | `themes::tests`, `rendering::tests` (tokens HTML e `accent_color`), `tests/regressions/export_edges.rs` (preenchimento de marca do cabeçalho XLSX) | Covered |
| `test_toon.py` | 19 | `toon::tests`, `toon_edges`, exemplo completo | Covered |

## Diferenças restantes

Estas são as diferenças concretas encontradas pela auditoria; são intencionais
ou acompanhadas para depois.

1. **Filtro de logger do Python** - o Python instala um filtro de logging que
   codifica valores. O Rust expõe o helper seguro `log_value`, deixando a
   instalação do logger para a aplicação; a integração do filtro é N/A por
   desenho.
2. **Pandas / DB-API arbitrária** - só Python. O Rust oferece `from_rows`,
   Arrow, Polars, DuckDB e SQLite no lugar.
3. **Teste da referência da API** - o Python checa uma referência Markdown da
   API; o Rust usa rustdoc e docs.rs, verificado com `cargo doc -D warnings`.

A suíte Python cresceu para os atuais 38 arquivos / 743 testes, cobrindo
metadados de PDF e leitura criptografada, além de acessibilidade HTML,
artefatos PDF/UA, códigos QR, concorrência de exportações puras, erros tipados,
fachada `Report` e temas de relatório. A suíte Rust agora cobre o mesmo
comportamento, incluindo
`audit_pdf_fonts_with_password` e `decrypt_pdf` para documentos só com
permissões.

O caminho HTML/CSV/XLSX do crosstab, o repasse de flags de PDF na CLI
(`--header-template`, `--footer-template`, `--allowed-hosts`, `--debug-dir`) e a
limpeza de artefatos de debug em falha de render agora têm testes de integração
dedicados. Se a finalização do trace falhar depois de um PDF bem-sucedido, o PDF
ainda é retornado e a falha é logada. A suíte e2e de PDF com Chromium roda em
Linux, Windows e macOS.

A matriz de formatação cobre agora 20 locales e bate com o Babel para números,
moeda, percentuais e datas, incluindo o agrupamento de 4 dígitos que o CLDR deixa
sem agrupar por padrão, os símbolos e posicionamento de moeda por locale, e o
calendário gregoriano (o CLDR usaria o calendário budista para `th-TH` e o persa
para `fa-IR`).

A suíte Rust está em **610 entradas**: os testes cobrem limites de anexos e
leitura criptografada, validação de seções, caminhos de erro da CLI, fallbacks de
formatação, padrões de payload, falhas de assinatura, os exports e ferramentas
pós-2.0 e os novos tipos de gráfico e temas.

## Fuzzing diferencial

`parity/differential.py --python-repo <checkout>` gera payloads aleatórios a
partir de uma seed, renderiza com a referência Python e com o binário Rust e
compara HTML, CSV, texto, Markdown, JSON e JSONL byte a byte (divergências vão
para `target/differential/`). Trinta casos nos seis formatos são idênticos
depois do alinhamento de templates de dezembro de 2026. O gerador insere um
float em cada coluna numérica agregada para que ambos os lados usem o caminho
de float em vez de divergir na agregação exata com `Decimal` intencional do
port Rust.

Duas diferenças são normalizadas porque vêm das engines de template, não dos
templates: o MiniJinja escapa `/` como `&#x2f;` e aspas como `&quot;`, enquanto o
Jinja2/markupsafe deixa `/` intacto e usa `&#34;`. Ambos são HTML válido. Linhas
sem uma chave do layout renderizam células vazias nas duas implementações, como
trava `parity::missing_layout_key_renders_empty_like_python`.

## Como manter esta matriz

Ao adicionar ou mudar um teste Python:

1. Adicione o teste Rust correspondente no módulo mais próximo ou em
   `tests/regressions/`.
2. Atualize esta tabela e rode `python parity/update_parity_counts.py --python-repo <checkout> --check`
   para atualizar as contagens EN/PT e confirmar que todo arquivo Python
   `tests/test_*.py` tem uma linha na matriz.
3. Para diferenças intencionais, atualize o ADR e adicione um teste que trave o
   comportamento Rust.
4. Mantenha `cargo test --workspace --all-features` e o gate de cobertura
   verdes.
