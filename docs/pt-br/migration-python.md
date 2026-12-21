# Migrando da biblioteca Python

O crate Rust espelha intencionalmente a API do Python: o mesmo contrato de
payload, a mesma semântica de layout, as mesmas exportações, comandos de CLI e
envelope de assinatura. Este guia mapeia os pontos de entrada comuns e aponta as
diferenças.

## Instalação e features

```toml
[dependencies]
isis-report-lib = { version = "2", features = ["cli"] }
```

| Feature | Habilita |
| --- | --- |
| `pdf` | Backend de PDF Chromium/CDP |
| `xlsx` | Planilha Excel nativa, gráficos e data bars |
| `parquet` | `from_parquet`, `generate_parquet` / `write_parquet` (também implica `arrow`) |
| `email` | Inline de CSS para HTML de e-mail |
| `sign` | Assinaturas Ed25519 (HMAC-SHA256 está sempre disponível) |
| `barcode` | Helper SVG `qr_code` (CLI `qr`, MCP `qr_code`) |
| `arrow` | `from_arrow_batch` |
| `excel` | `from_excel` / `from_excel_reader` / `from_excel_with_options` |
| `xml` | `from_xml` / `from_xml_str` / `from_xml_reader` / `from_xml_with_options` |
| `polars` | `from_polars` |
| `duckdb` | `from_duckdb` / `from_duckdb_connection` |
| `sqlite` | `from_sqlite` / `from_sqlite_connection` |
| `schema` | JSON Schema do payload (padrão) |
| `mcp` | Servidor MCP stdio `isis-report-mcp` |
| `python` | Módulo de extensão PyO3 (`isis_report_rs`) |
| `weasyprint-cli` | Shim opcional do `weasyprint` externo |
| `cli` | Binário `isis-report` com PDF, XLSX, e-mail, assinatura e QR |

Os extras do Python mapeiam para features: `[xlsx]` → `xlsx`, `[email]` →
`email`, `[sign]` → `sign`, `[arrow]` → `arrow`, etc.

## Builder tipado

O builder `Report` é o ponto de entrada Rust recomendado: valida o payload no
`build()` e reusa o dataset, layout e metadados preparados em cada exportação.

```rust
use isis_report_lib::{CsvOptions, RenderOptions, Report};
use serde_json::json;

let report = Report::builder()
    .title("Sales")
    .locale("en-US")
    .layout(json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
    }))
    .data(json!([{"product": "Pen", "total": 12.5}]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
# Ok::<(), isis_report_lib::Error>(())
```

`Report::from_toon`, `Report::from_json`, `Report::from_value` e
`Report::from_rows` cobrem payloads que você já tem. `row()` e `section()`
adicionam apenas a valores de array; misturar com `data()`/`sections()` não-array
falha no `build()`. `TextOptions` controla a sanitização de texto e toda
estrutura de opções pode apertar os limites do operador. O `Report` também
exporta Markdown, JSON e JSON Lines (`export_markdown`, `export_json`,
`export_jsonl`) a partir do mesmo estado preparado. As funções livres abaixo
continuam disponíveis e inalteradas.

## Pontos de entrada

Python e Rust compartilham nomes, exceto que o Rust devolve `Result<T, Error>`
em vez de lançar exceções:

| Python | Rust |
| --- | --- |
| `render_html(payload)` | `render_html(&payload, None, "tabular.jinja", false, None)?` |
| `render_text(payload)` | `render_text(&payload, true, None)?` |
| `generate_csv(payload)` | `generate_csv(&payload, ',', false, None)?` |
| `generate_markdown(payload)` | `generate_markdown(&payload, None)?` |
| `generate_json(payload)` | `generate_json(&payload, None)?` |
| `generate_jsonl(payload)` | `generate_jsonl(&payload, None)?` |
| `generate_xlsx(payload)` | `generate_xlsx(&payload, None)?` |
| `generate_pdf(payload)` | `generate_pdf(&payload, None)?` |
| `write_parquet(payload, stream)` | `generate_parquet(&payload, None, None)?` / `write_parquet(&payload, None, writer, None)?` |
| `agenerate_csv(payload)` | `agenerate_csv(...)` (alias, síncrono no Rust) |
| `render_html_from_toon(text)` | `render_html_from_toon(text, ...) ?` |
| `prepare_report(payload)` | `prepare_report(&payload, None)?` |
| `collect_tables(dataset, layout)` | `collect_tables(&dataset, &layout, meta)` |

`Value` é o tipo de payload do Rust. Construa a partir de JSON com
`Value::from_json(serde_json::json!({...}))` ou parsee um documento TOON com
`parse_toon(text)`. Tanto `render_html` quanto `generate_*` validam o envelope do
payload, então chaves desconhecidas e valores com tipo errado falham fechado
antes da renderização.

### Exports, opções e toolbox adicionais

As adições pós-2.0 completam as exportações do Python e trazem um toolbox local;
o [toolbox de migração](migration-toolbox.md) indexa cada comando com a GitHub
Action e a configuração MCP. Os destaques:

- **Exports:** `generate_markdown`, `generate_json`, `generate_jsonl` e
  `generate_parquet` (`write_parquet`; feature `parquet`) batem com as saídas
  Markdown, JSON, JSON Lines e Parquet do Python. A CLI expõe
  `--format markdown|json|jsonl|parquet` e lê tabelas Markdown com
  `--input-format markdown` (ou um caminho `.md`/`.markdown`).
- **Pré-visualização e validação:** `isis-report serve <input> [--open] [--watch]`
  re-renderiza HTML localmente, `isis-report init [dir]` cria um projeto inicial,
  `isis-report init [dir] --from data.csv` infere um esqueleto de payload
  (também `.parquet`/`.xlsx` com as features `parquet`/`excel` habilitadas),
  `isis-report schema` imprime o JSON Schema do payload, `isis-report validate <input> [--json] [--template-dir DIR --template-name NAME]`
  valida o payload e o template selecionado em um relatório JSON consolidado
  (resumo do payload, limites efetivos, variáveis/desconhecidas do template e
  erros), e `isis-report lint <template> --input <payload>` checa um template
  contra o contexto de renderização.
- **Comparação e inspeção:** `isis-report diff <left> <right> [--format html|csv|text|markdown|json|jsonl]`
  imprime um diff unificado de dois payloads, `isis-report chart <spec.json>`
  renderiza qualquer spec de gráfico em SVG, `isis-report structure <pdf> [--json]`
  despeja a árvore de estrutura do PDF, e `isis-report skill [--output FILE]`
  imprime a skill de agente embutida.
- **MCP:** a feature `mcp` compila `isis-report-mcp`, expondo `render_html`,
  `render_text`, `generate_csv`, `generate_markdown`, `generate_json`,
  `generate_jsonl`, `render_chart`, `diff_payloads`, `validate_payload`,
  `export_xlsx`, `write_parquet` e `qr_code` (com `barcode`), além dos recursos
  `isis-report://skill` e `isis-report://payload-schema`.
- **QR codes:** `qr_code()` gera um QR code SVG com `scale`, `border`, `dark`,
  `light` e `error` (`l`/`m`/`q`/`h`); a CLI expõe `isis-report qr <value>`
  (alias `barcode`) e o servidor MCP expõe `qr_code` quando compilado com a
  feature `barcode`.
- **Extras de formatação e layout:** as opções de campo `hide_if_missing`,
  `markdown`, `rounding` e `decimal` funcionam como no Python. `meta.theme`
  aceita os sete nomes embutidos (`default`, `mono`, `forest`, `sunset`, `ocean`,
  `slate`, `midnight`) ou um objeto parcial de tokens mesclado sobre os padrões,
  com `meta.accent_color` ainda prevalecendo. Os tokens de tema valem para HTML
  e para o preenchimento de marca do cabeçalho XLSX. `meta.style` suporta
  `header`, `title`, `subtitle` e `summary` com `color`, `background`, `bold` e
  `italic` em HTML e XLSX (validado e normalizado; o fundo do cabeçalho usa o
  brand color do tema por padrão).
- **Opções de XLSX:** `XlsxOptions` adiciona `reproducible`, `excel_table`,
  `totals_formula`, `merge_title` e `native_sparklines` (flags da CLI
  `--reproducible`, `--excel-table`, `--totals-formula`, `--merge-title`,
  `--native-sparklines`), e gráficos nativos aceitam os tipos `area`, `scatter`,
  `radar` e `stacked` além de `x_title`, `y_title`, `width`, `height`, `style` e
  `legend`.

### Async

```rust
let pdf = isis_report_lib::generate_pdf_async(&payload, None).await?;
let many = isis_report_lib::agenerate_many(&payloads, 4, None).await?;
```

As APIs síncronas `generate_pdf`/`generate_many` são seguras dentro de um
runtime Tokio; elas despacham o trabalho de PDF para threads dedicadas do pool.
Use `generate_pdf_async` quando você já tem um runtime assíncrono e quer evitar a
thread extra.

### Opções de PDF

`meta.page`, `pdf_options` e argumentos do Playwright do Python mapeiam para
`PdfOptions`:

```rust
use isis_report_lib::{generate_pdf_with, PdfOptions};

let options = PdfOptions::default()
    .with_format(isis_report_lib::PageFormat::Letter)
    .with_landscape(true)
    .with_margin(isis_report_lib::Margins::default().with_top("0.5in"))
    .with_display_header_footer(false);
let pdf = generate_pdf_with(&payload, &options, None, "tabular.jinja", None)?;
```

- O Chromium é agrupado por processo: PDFs consecutivos reusam navegadores.
- `ISIS_REPORT_PDF_WORKERS` (1-8) e `ISIS_REPORT_PDF_IDLE_SECS` (padrão 300, `0`
  desabilita) ajustam o pool.
- `pdf_pool_stats()` reporta workers, jobs em voo, lançamentos, renders e
  fechamentos por ociosidade.
- Chame `shutdown_pdf_pool()` quando um processo de vida longa terminar; a CLI
  faz isso automaticamente.
- `debug_dir` grava `report.html`, `report.png` e `trace.json`.
- `allowed_hosts` é deny-by-default; HTTP(S) externo é bloqueado a menos que
  listado.
- O WeasyPrint é um shim externo opcional (`weasyprint-cli`); selecione-o
  explicitamente com `PdfOptions::with_backend(PdfBackend::ExternalWeasyPrint)`
  ou `ISIS_REPORT_PDF_BACKEND=weasyprint` (o backend explícito vence; valor
  inválido falha fechado). Ele rejeita RTL, `allowed_hosts`, `debug_dir`, page
  ranges/scale/timeout, templates de header/footer, `prefer_css_page_size`,
  `print_background=false`, PDF/A, PDF/UA, overrides de metadados, anexos,
  criptografia e recursos externos, e gera o CSS de rodapé compartilhado com o
  rótulo localizado.

### Metadados do documento e PDF/UA

Os metadados do payload mapeiam para o dicionário Info e o XMP:

- `meta.title`
- `meta.author`, com fallback para `meta.company`
- `meta.subject`, com fallback para `meta.sub_title`
- `meta.keywords`
- `meta.locale` como idioma do documento

Substitua qualquer campo e habilite a marcação PDF/UA com `PdfProfile`:

```rust
use isis_report_lib::{PdfMetadata, PdfProfile};

let profile = PdfProfile::new()
    .with_pdf_ua(true)
    .with_metadata(
        PdfMetadata::new()
            .with_author("ACME")
            .with_keywords("finance, quarterly"),
    );
let pdf = report.export_pdf_with_profile(&render, &options, &profile)?;
```

O perfil escreve `/Lang`, `/MarkInfo`, `/ViewerPreferences` (`DisplayDocTitle`),
metadados XMP e o marcador `pdfuaid:part`, e renderiza o HTML com legendas de
tabela acessíveis, cabeçalhos `scope="col"`, títulos de gráfico e logo marcado
como imagem. Links do sumário continuam clicáveis e recebem descrições
`/Contents` reais a partir dos títulos das seções. O header/footer gerado pelo
Chromium é desabilitado no modo PDF/UA, então o conteúdo da página é marcado ou
vira artefato. Ele não alega certificação PDF/UA; rode o veraPDF quando a
ferramenta estiver disponível. O `render_html` simples mantém a marcação
compatível com o Python.

`with_pdf_ua2(true)` seleciona PDF/UA-2 em vez de PDF/UA-1. Ele escreve
`pdfuaid:part=2` e `rev=2024`, eleva o PDF para 2.0 e repara a árvore de
estrutura (namespace, wrappers de agrupamento, linhas de tabela e structure
destinations) até o veraPDF `ua2` aceitar. Pode ser combinado com PDF/A-4;
PDF/UA-1 não pode.

`audit_pdf_fonts(&pdf)?` reporta cada fonte e se ela embute um stream
`FontFile`/`FontFile2`/`FontFile3`. Os templates padrão embutem suas fontes.
Fontes customizadas precisam ser fornecidas como data URIs para o Chromium
embutir.

As mesmas opções existem na CLI (apenas saída PDF):

```console
isis-report generate report.json -o report.pdf \
  --pdf-ua --author "ACME" --subject "Quarterly results" \
  --keywords "finance,quarterly"
```

Valide com o veraPDF quando instalado:

```console
VERAPDF=/path/to/verapdf cargo test -p isis-report-lib --features pdf \
  verapdf_accepts_pdf_ua_output -- --ignored --test-threads=1
```

### PDF/A

PDF/A-1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e e 4f usam o mesmo perfil:

```rust
use isis_report_lib::{PdfAConformance, PdfProfile};

let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A2b)
    .with_pdf_ua(true);
let pdf = report.export_pdf_with_profile(&render, &options, &profile)?;
```

A saída carrega um output intent sRGB do `sRGB2014.icc` embutido e metadados
XMP `pdfaid`. PDF/A-1b usa PDF 1.4 e adiciona streams CIDSet para fontes
subset; PDF/A-2a/2b/2u/3a/3b/3u usam PDF 1.7; PDF/A-4, 4e e 4f usam PDF 2.0 e
escrevem `pdfaid:rev=2020`. PDF/A-4f exige pelo menos um arquivo embutido.
PDF/A-3a, PDF/A-3b, PDF/A-4e e PDF/A-4f suportam arquivos embutidos via
`PdfAttachment`; PDF/A-1a, PDF/A-1b, PDF/A-2a, PDF/A-2b, PDF/A-2u e PDF/A-4 base
os rejeitam. PDF/A-2a/2b/2u/3a/3b/3u podem ser combinados com PDF/UA-1; PDF/A-4
pode ser combinado com PDF/UA-2 porque ambos são PDF 2.0. PDF/A-4 omite o
dicionário Info legado. Rode `verapdf_accepts_pdfa_output` com `VERAPDF` para
validar as variantes.

CLI:

```console
isis-report generate report.json -o report.pdf --pdf-a 2b
isis-report generate report.json -o report.pdf --pdf-a 4f --attach data.csv
```

Valide PDF/A localmente:

```console
VERAPDF=/path/to/verapdf cargo test -p isis-report-lib --features pdf \
  verapdf_accepts_pdfa_output -- --ignored --test-threads=1

docker run --rm -v "$PWD/target:/data" verapdf/cli \
  --flavour 2b --format text /data/report.pdf
```

### Anexos

`PdfAttachment` embute arquivos em PDF/A-3b, PDF/A-4f ou PDFs comuns:

```rust
use isis_report_lib::{PdfAConformance, PdfAttachment, PdfProfile};

let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
    .with_description("Source data");
let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A3b)
    .with_attachment(attachment);
```

PDF/A-2b rejeita anexos. A CLI lê o arquivo, usa o basename como nome do anexo e
infere o MIME type pela extensão:

```console
isis-report generate report.json -o report.pdf --pdf-a 3b \
  --attach data.csv --attach notes.txt
```

PDFs existentes podem ser inspecionados ou extraídos:

```rust
use isis_report_lib::{extract_pdf_attachment, list_pdf_attachments};

let pdf = std::fs::read("report.pdf")?;
let attachments = list_pdf_attachments(&pdf)?;
let data = extract_pdf_attachment(&pdf, "data.csv")?;
```

```console
isis-report attachments list report.pdf
isis-report attachments extract report.pdf --name data.csv -o data.csv
```

O leitor prefere nomes `/UF`, suporta name trees aninhadas e arquivos só com
`/AF`, e falha fechado com entrada criptografada, malformada ou grande demais.

PDFs criptografados são lidos com senha através das funções `*_with_password`, ou
descriptografados antes:

```rust,no_run
# use isis_report_lib::{decrypt_pdf, extract_pdf_attachment_with_password, list_pdf_attachments_with_password};
# let pdf = b"%PDF-1.7\n%%EOF\n";
let attachments = list_pdf_attachments_with_password(&pdf, Some("secret"))?;
let data = extract_pdf_attachment_with_password(&pdf, "data.csv", Some("secret"))?;
let plain = decrypt_pdf(&pdf, "secret")?;
# Ok::<(), isis_report_lib::Error>(())
```

A CLI lê a senha de uma variável de ambiente, nunca de um argumento de linha de
comando:

```console
isis-report attachments list report.pdf --password-env PDF_PASSWORD
isis-report attachments extract report.pdf --name data.csv --password-env PDF_PASSWORD
```

### Criptografia

PDFs comuns podem usar criptografia AES-256 com senhas de usuário/proprietário e
permissões:

```rust
use isis_report_lib::{PdfEncryption, PdfPermissions, PdfProfile};

let encryption = PdfEncryption::new("user-password", "owner-password")
    .with_permissions(PdfPermissions::all().with_copy(false));
let profile = PdfProfile::new().with_encryption(encryption);
```

As permissões padrão liberam tudo; `PdfPermissions::none()` mais os builders
`with_*` criam um conjunto restrito. Metadados XMP são criptografados por
padrão; use `with_encrypt_metadata(false)` para deixá-los legíveis. Saídas
PDF/A e PDF/UA rejeitam criptografia.

A CLI lê senhas de variáveis de ambiente:

```console
export USER_PW="user-password"
export OWNER_PW="owner-password"
isis-report generate report.json -o report.pdf \
  --user-password-env USER_PW --owner-password-env OWNER_PW \
  --permissions print,copy --no-encrypt-metadata
```

PDFs criptografados existentes podem ser lidos, inspecionados e
descriptografados:

```rust,no_run
# use isis_report_lib::{decrypt_pdf, inspect_pdf_security};
# let pdf = b"%PDF-1.7\n%%EOF\n";
let info = inspect_pdf_security(&pdf, Some("user-password"))?;
let plain = decrypt_pdf(&pdf, "user-password")?;
# let _ = (info, plain);
# Ok::<(), isis_report_lib::Error>(())
```

O selo de assinatura é anexado depois do corpo do PDF, então
`sign_pdf`/`verify_pdf` e os comandos `sign`/`verify` da CLI funcionam em
documentos criptografados sem a senha.

```console
isis-report inspect report.pdf --password-env PDF_PASSWORD
isis-report inspect report.pdf --password-env PDF_PASSWORD --json
```

## Usando a implementação Rust a partir do Python

O crate também compila como extensão Python (a feature `python`, um módulo
`abi3` para Python 3.11+) chamada `isis_report_rs`:

| Python | Rust |
| --- | --- |
| `isis_report_rs.render_html(payload_json)` | `render_html` |
| `isis_report_rs.render_text(payload_json)` | `render_text` |
| `isis_report_rs.generate_csv(payload_json, delimiter=",", bom=False)` | `generate_csv` |
| `isis_report_rs.generate_markdown(payload_json)` | `generate_markdown` |
| `isis_report_rs.generate_json(payload_json)` | `generate_json` |
| `isis_report_rs.generate_jsonl(payload_json)` | `generate_jsonl` |
| `isis_report_rs.generate_xlsx(payload_json)` | `generate_xlsx` (precisa da feature `xlsx`) |
| `isis_report_rs.write_parquet(payload_json, table=None)` | bytes Parquet de `generate_parquet` (precisa da feature `parquet`) |
| `isis_report_rs.payload_schema()` | `payload_schema` |

Os argumentos são strings JSON e erros lançam `ValueError`. Compile com
`maturin develop --features python` e `PYO3_BUILD_EXTENSION_MODULE=1` (ou nomeie
a biblioteca gerada como `isis_report_rs.pyd`/`isis_report_rs.so`). O backend de
PDF não é exposto.

## Entradas

| Python | Rust |
| --- | --- |
| `from_json(path)` | `from_json(path, meta, layout)` |
| `from_json(handle)` | `from_json_str(text, meta, layout)` |
| `from_csv(path)` | `from_csv(path, meta, layout, delimiter)` |
| `from_csv(handle)` | `from_csv_reader(reader, meta, layout, delimiter)` |
| `from_jsonl(path)` | `from_jsonl(path, meta, layout)` |
| `from_markdown(path)` | `from_markdown(path, meta, layout, table, coerce)` / `from_markdown_str(text, meta, layout, table, coerce)` |
| `from_parquet(path)` | `from_parquet(path, meta, layout)` (precisa da feature `parquet`) |
| `from_excel(path, sheet, header_row, limit)` | `from_excel(path, sheet, meta, layout)` / `from_excel_with_options(path, ExcelOptions, meta, layout)` (precisa da feature `excel`) |
| `from_xml(path, record_tag, coerce)` | `from_xml(path, meta, layout, record_tag)` / `from_xml_with_options(path, meta, layout, XmlOptions)` (precisa da feature `xml`) |
| `from_dataframe(df)` | não fornecido (pandas é só Python) |
| `from_polars(df)` / `from_arrow(t)` | `from_polars(df)` / `from_arrow_batch(&[RecordBatch])` |
| `from_duckdb(conn, sql)` | `from_duckdb(conn, sql)` / `from_duckdb_connection(...)` |
| `from_dbapi(conn, sql)` | `from_sqlite(conn, sql)` / `from_sqlite_connection(...)` |

`from_rows(columns, rows, meta, layout)` é a saída portável para qualquer outro
adaptador de banco. Datas e decimais de entradas colunares/banco continuam
nativos; datas JSON/TOON continuam strings.

`from_polars`, `from_duckdb*`, `from_parquet`, `from_excel` e `from_xml` são
condicionados por feature e intencionalmente não são compilados no docs.rs. Veja
[adaptadores de entrada por feature](../feature-gated-inputs.md) para assinaturas,
exemplos e a limitação do docs.rs.

## Assinatura

```rust
use isis_report_lib::{generate_hmac_key, sign_pdf, verify_pdf, KeyMaterial, SignatureAlg};

let key = generate_hmac_key(32)?;
let signed = sign_pdf(&pdf, &key, SignatureAlg::HmacSha256, Some("key-1"), None)?;
let info = verify_pdf(&signed, KeyMaterial::Single(&key), SignatureAlg::HmacSha256);
assert!(info.valid);
```

Ed25519 está disponível com a feature `sign`. A verificação nunca entra em panic
com entrada malformada; inspecione `SignatureInfo::valid` e `reason`.

## CLI

O binário se chama `isis-report` e mantém os comandos do Python:

```console
cargo install isis-report-lib --features cli
isis-report generate report.json -o report.pdf
isis-report generate report.json --format xlsx -o report.xlsx
isis-report generate report.json --format csv --bom
isis-report generate report.json --format markdown -o report.md
isis-report generate report.json --format json -o report-data.json
isis-report render report.toon --format html -o report.html
isis-report render report.json --format text
isis-report validate report.json --json
isis-report diff before.json after.json --format html
isis-report chart chart-spec.json -o chart.svg
isis-report structure report.pdf --json
isis-report schema --output schema.json
isis-report lint tabular.jinja --input report.json
isis-report init my-report
isis-report serve report.json --open --watch
isis-report skill --output SKILL.md
isis-report keygen --kind hmac --output key.bin
isis-report sign report.pdf --key-file key.bin -o report.signed.pdf
isis-report verify report.signed.pdf --key-file key.bin --json
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
cat report.json | isis-report render - --input-format json -o -
```

`-` lê do stdin e `-o -` escreve saídas de texto no stdout. O stdin exige um
`--input-format` explícito; PDF/XLSX exigem um caminho de arquivo, e Parquet
exige a feature `parquet` (instale com `--features cli,parquet`).

Flags de PDF: `--page-format`, `--header-template`, `--footer-template`,
`--allowed-hosts` (repetível), `--debug-dir`, `--pdf-ua`, `--pdf-ua-2`,
`--pdf-a <1a|1b|2a|2b|2u|3a|3b|3u|4|4e|4f>`, `--user-password-env`,
`--owner-password-env`, `--permissions <list>`, `--no-encrypt-metadata`,
`--author`, `--subject`, `--keywords`, `--attach <path>` (repetível). As flags de
perfil, metadados e anexos exigem saída PDF.

Código que faz parse de argumentos da CLI pode usar `cli::parse_from` e
inspecionar `ParsedCli { cli, pdf }`; `Cli::try_parse_from` só faz parse dos
campos compartilhados.

## Exemplos executáveis

Os exemplos do repositório mapeiam direto o guia de migração:

```console
cargo run -p isis-report-lib --example quickstart   # HTML, CSV, texto
cargo run -p isis-report-lib --example inputs       # JSON, CSV e adaptadores de linha
cargo run -p isis-report-lib --features xlsx --example xlsx
cargo run -p isis-report-lib --example signing      # assinar/verificar HMAC
cargo run -p isis-report-lib --features pdf --example pdf_throughput
```

## Diferenças conhecidas

Veja a [auditoria de paridade com o Python](../parity.md) para o mapeamento completo
dos arquivos de teste e as diferenças intencionais abaixo.

- **Identidade de bytes do PDF:** os PDFs são estrutural e textualmente
  equivalentes, não idênticos byte a byte à saída do Playwright.
- **Pool de PDF:** o pool de navegadores Playwright do Python é substituído por
  threads de trabalho dedicadas, com navegador/perfil próprios. O comportamento
  público (reuso, isolamento, shutdown) é preservado.
- **Pandas / DBAPI:** pandas e conexões DB-API arbitrárias são só Python; use
  `from_rows`, `from_arrow_batch`, Polars, DuckDB ou SQLite no Rust.
- **WeasyPrint:** exige um binário `weasyprint` externo e intencionalmente
  rejeita opções que não consegue honrar.
- **Locales:** a matriz de 20 locales bate com o Babel para números, moeda,
  percentuais e datas médias; outros locales usam ICU4X/CLDR e podem diferir em
  casos extremos.
- **Erros/logs:** devolvidos como valores `Error`; valores do payload não são
  ecoados.
- **Templates customizados:** templates minijinja compatíveis com Jinja, mas
  introspecção de objetos Python e construções inseguras são bloqueadas; as
  macros embutidas de `components.jinja` (`cover`, `kpi_grid`, `signature_block`,
  `disclaimer`) estão disponíveis (veja o [cookbook](cookbook.md)).
- **Temas:** tokens de `meta.theme` valem para HTML e para o preenchimento de
  marca do cabeçalho XLSX; faixas, contraste de cabeçalho e fonte continuam só
  no HTML, como no Python.
- **Opções não exaustivas:** structs e enums públicos de opção são
  `#[non_exhaustive]` desde `0.10.0`. Use `Default` mais builders (ou mutação de
  campo) em vez de literais de struct, e adicione um braço curinga ao dar match
  em enums públicos. Veja o [guia de upgrade para 1.0](upgrade-1.0.md).

## Checklist de migração

1. Adicione o crate e habilite as features correspondentes aos extras que você
   usava no Python.
2. Troque payloads `dict` por `Value::from_json(json!({...}))` ou `parse_toon`.
3. Troque `try/except ValueError` por `?` / `Result`.
4. Troque os adaptadores pandas/DBAPI por `from_rows` ou um adaptador suportado.
5. Mova os argumentos de lançamento específicos do Playwright para `PdfOptions`.
6. Chame `shutdown_pdf_pool()` no encerramento de processos de vida longa.
7. Valide payloads migrados com `isis-report validate --json` e compare saídas
   com `isis-report diff` (ou as ferramentas MCP).
