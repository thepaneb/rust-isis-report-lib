# Guia rápido (PT-BR)

Este é um guia rápido em português. A documentação completa continua em inglês
no [README](https://github.com/thepaneb/rust-isis-report-lib/blob/main/README.md) e nos demais arquivos de `docs/`.

## Instalação

Como biblioteca:

```toml
[dependencies]
isis-report-lib = { version = "1", features = ["cli"] }
```

Como CLI:

```console
cargo install isis-report-lib --version 1 --features cli
```

O binário se chama `isis-report`.

## Primeiro relatório

```rust
use isis_report_lib::{CsvOptions, RenderOptions, Report};
use serde_json::json;

let report = Report::builder()
    .title("Vendas")
    .locale("pt-BR")
    .layout(json!({
        "produto": {"label": "Produto", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
    }))
    .data(json!([
        {"produto": "Caneta", "total": 12.5},
        {"produto": "Lápis", "total": 7.5}
    ]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
# Ok::<(), isis_report_lib::Error>(())
```

O builder valida o payload uma vez e reutiliza o dataset, o layout e os metadados
em todas as exportações. `Report::from_json`, `Report::from_toon`,
`Report::from_value` e `Report::from_rows` aceitam payloads já prontos.

## Exportações

| Formato | Chamada |
| --- | --- |
| HTML | `report.render_html(&RenderOptions::default())?` |
| Texto | `report.export_text(TextOptions::default())?` |
| CSV | `report.export_csv(CsvOptions::default())?` |
| XLSX | `report.export_xlsx(XlsxOptions::default())?` (feature `xlsx`) |
| PDF | `report.export_pdf(&PdfOptions::default())?` (feature `pdf`) |

## PDF corporativo

```rust
use isis_report_lib::{PdfProfile, PdfOptions};

let profile = PdfProfile::new().with_pdf_ua(true);
let pdf = report.export_pdf_with_profile(
    &Default::default(),
    &PdfOptions::default(),
    &profile,
)?;
# Ok::<(), isis_report_lib::Error>(())
```

O mesmo perfil gera PDF/A (`with_pdf_a`), anexos (`with_attachment`) e
criptografia AES-256 (`with_encryption`). PDF/A e PDF/UA não aceitam
criptografia.

- PDF/UA-1: `with_pdf_ua(true)` (padrão).
- PDF/UA-2: `with_pdf_ua2(true)`; exige PDF 2.0 e pode ser combinado com PDF/A-4.
- PDF/A-1b, 2b, 3b, 4, 4e e 4f: `with_pdf_a(PdfAConformance::...)`.

PDFs cifrados existentes podem ser inspecionados, decriptados e assinados:

```rust,no_run
# use isis_report_lib::{decrypt_pdf, inspect_pdf_security};
# let pdf = b"%PDF-1.7\n%%EOF\n";
let info = inspect_pdf_security(&pdf, Some("senha"))?;
let plain = decrypt_pdf(&pdf, "senha")?;
# let _ = (info, plain);
# Ok::<(), isis_report_lib::Error>(())
```

## CLI

```console
isis-report generate relatorio.json -o relatorio.pdf
isis-report generate relatorio.json --format xlsx -o relatorio.xlsx
isis-report generate relatorio.json --format csv --bom
isis-report render relatorio.toon --format html -o relatorio.html
isis-report generate relatorio.json -o relatorio.pdf --pdf-a 4e --attach dados.csv
cat linhas.jsonl | isis-report generate - --input-format jsonl --format csv -o -
```

`-` lê da entrada padrão e `-o -` escreve na saída padrão para CSV, texto e HTML.
PDF e XLSX exigem um caminho de arquivo.

Flags de PDF: `--pdf-ua`, `--pdf-ua-2`, `--pdf-a <1b|2b|3b|4|4e|4f>`,
`--user-password-env`, `--owner-password-env`, `--permissions`,
`--no-encrypt-metadata`, `--attach`, `--author`, `--subject`, `--keywords`,
`--debug-dir`.

Anexos e inspeção:

```console
isis-report attachments list relatorio.pdf --password-env PDF_PW
isis-report attachments extract relatorio.pdf --name dados.csv --password-env PDF_PW
isis-report inspect relatorio.pdf --password-env PDF_PW --json
isis-report sign relatorio.pdf --key-file chave.bin -o relatorio.assinado.pdf
isis-report verify relatorio.assinado.pdf --key-file chave.bin
```

## Entradas

- JSON, JSONL, TOON, CSV e tabelas Markdown por arquivo ou reader.
- Linhas em memória com `from_rows`.
- Arrow, Polars, DuckDB e SQLite com as features correspondentes.

## Saiba mais

- [Guia de migração do Python](migration-python.md)
- [Paridade com o Python](parity.md)
- [Roadmap](roadmap.md)
- [Galeria](gallery.md)
- [Política de suporte](support.md)
