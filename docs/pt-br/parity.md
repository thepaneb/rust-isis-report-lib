# Auditoria de paridade Python → Rust

> Tradução da auditoria em inglês ([parity.md](../parity.md)), que é a versão
> canônica; as contagens podem ficar defasadas até a próxima tradução.

Referência: `tests/test_*.py` do Python em
[`thepaneb/isis-report-lib`](https://github.com/thepaneb/isis-report-lib/tree/main/tests).

A suíte Python tem **31 arquivos de teste / 549 funções de teste**. O workspace
Rust tem hoje **476 entradas de teste** (incluindo 11 doctests); as contagens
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
| `test_api_docs.py` | 1 | rustdoc/docs.rs; `cargo doc -D warnings`, quickstart no nível do crate | N/A |
| `test_charts.py` | 8 | `charts::tests`, `charts::extra_tests` | Covered |
| `test_cli.py` | 43 | `cli::tests`, `cli::extra_tests`, `tests/cli_e2e.rs` | Covered |
| `test_crosstab.py` | 9 | `crosstab::tests`, `crosstab::extra_tests`, testes de export/service | Covered |
| `test_demo.py` | 1 | `examples/quickstart`, exemplos do README | N/A |
| `test_email.py` | 5 | `tests/regressions/email.rs` | Exact |
| `test_export.py` | 47 | `export::tests`, `export_edges`, testes XLSX de paridade, `expressiveness` | Covered |
| `test_expressiveness.py` | 8 | `tests/regressions/expressiveness.rs` | Exact |
| `test_footnotes.py` | 5 | `parity::footnotes`, `formatting`, `layout` | Covered |
| `test_formatting.py` | 33 | `formatting::tests`, `formatting::extra_tests`, matriz de locales | Covered |
| `test_inputs.py` | 27 | `inputs::tests`, `inputs_edges`; pandas/DBAPI são N/A | Partial |
| `test_layout.py` | 27 | `layout::tests`, `layout_edges`, fixtures de paridade | Covered |
| `test_logging_utils.py` | 10 | `logging::tests` (só `log_value`) | Partial |
| `test_media.py` | 13 | `media::tests`, `media::extra_tests`, `regressions/media.rs` | Covered |
| `test_missing_data.py` | 5 | `parity::missing_data`, `layout_edges` | Covered |
| `test_pdf_backends.py` | 16 | `pdf_backend::tests`; stubs de Playwright/WeasyPrint são N/A | Partial |
| `test_pdf_debug.py` | 13 | `pdf_backend::tests` (diretório de debug, tamanho, artefatos, limpeza em falha) | Covered |
| `test_pdf_e2e.py` | 13 | testes e2e de `pdf_backend` ignorados, testes PDF de `api_aliases` | Covered |
| `test_pdf_optional.py` | 3 | O gating por feature do Cargo substitui imports opcionais | N/A |
| `test_pdf_options.py` | 6 | `pdf_backend::tests`, `service::tests` | Covered |
| `test_pdf_metadata.py` | 63 | `pdf_backend::tests` (Info/XMP, variantes PDF/A, criptografia, auditoria de fontes, assinatura) | Covered |
| `test_pdf_metadata_service.py` | 13 | `service::tests`, `pdf_backend::tests` | Covered |
| `test_pdf_pool.py` | 19 | `pdf_backend::tests` (reuso do pool, limites, ociosidade, recuperação) | Covered |
| `test_properties.py` | 5 | `tests/regressions/properties.rs` | Exact |
| `test_rtl.py` | 3 | `parity::rtl`, `rendering::tests` | Covered |
| `test_security.py` | 16 | `regressions/security.rs`, testes de permissão em rendering/email/signing/CLI | Covered |
| `test_service.py` | 74 | `service::tests`, `service_edges`, `api_aliases`, testes de PDF/payload/export | Distributed |
| `test_signing.py` | 31 | `signing::tests`, `signing_edges`, testes de sign/verify da CLI | Covered |
| `test_sparkline.py` | 5 | `charts`, `formatting`, `expressiveness` | Covered |
| `test_text_export.py` | 7 | `text::tests`, `regressions/text_export.rs`, aliases async | Covered |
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

A suíte Python cresceu para 31 arquivos / 549 testes com o trabalho de metadados
de PDF e leitura criptografada; a suíte Rust agora cobre o mesmo comportamento,
incluindo `audit_pdf_fonts_with_password` e `decrypt_pdf` para documentos só com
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

A suíte Rust está em **476 entradas** sem mudar os status da matriz: os testes
novos cobrem limites de anexos e leitura criptografada, validação de seções,
caminhos de erro da CLI, fallbacks de formatação, padrões de payload e falhas de
assinatura.

## Fuzzing diferencial

`parity/differential.py --python-repo <checkout>` gera payloads aleatórios a
partir de uma seed, renderiza com a referência Python e com o binário Rust e
compara HTML, CSV e texto byte a byte (divergências vão para
`target/differential/`). Trinta casos nos três formatos são idênticos depois do
alinhamento de templates de dezembro de 2026.

Duas diferenças são normalizadas porque vêm das engines de template, não dos
templates: o MiniJinja escapa `/` como `&#x2f;` e aspas como `&quot;`, enquanto o
Jinja2/markupsafe deixa `/` intacto e usa `&#34;`. Ambos são HTML válido. Uma
diferença semântica que o harness encontrou: o Python levanta erro em uma linha
sem uma chave do layout, enquanto o Rust renderiza vazio.

## Como manter esta matriz

Ao adicionar ou mudar um teste Python:

1. Adicione o teste Rust correspondente no módulo mais próximo ou em
   `tests/regressions/`.
2. Atualize esta tabela e as contagens.
3. Para diferenças intencionais, atualize o ADR e adicione um teste que trave o
   comportamento Rust.
4. Mantenha `cargo test --workspace --all-features` e o gate de cobertura
   verdes.
