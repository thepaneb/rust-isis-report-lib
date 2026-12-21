# Introdução

`isis-report-lib` é uma porta em Rust da biblioteca Python de mesmo nome:
relatórios tabulares com layouts hierárquicos, renderizados em HTML, PDF, XLSX,
CSV, texto puro, Markdown, JSON/JSONL e Parquet. A biblioteca Python continua
sendo a referência de comportamento.

O crate também traz um backend de PDF com perfis de conformidade (PDF/A,
PDF/UA), anexos, criptografia AES-256 e um selo de assinatura à prova de
adulteração.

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
    .data(json!([{"produto": "Caneta", "total": 12.5}]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
# Ok::<(), isis_report_lib::Error>(())
```

## Para onde ir

- [Guia rápido (PT-BR)](../quickstart-pt-br.md) para um passo a passo curto em
  português.
- [Migração do Python](../migration-python.md) para o mapeamento de APIs.
- [Toolbox de migração](migration-toolbox.md) para receitas de scaffold,
  validação, preview, comparação, MCP e CI.
- [Conformidade PDF](pdf-conformance.md) para a matriz PDF/A e PDF/UA.
- [Galeria](../gallery.md) para saídas reais de cada formato.
- [Estabilidade da API](../stability.md) e [política de suporte](../support.md)
  para o contrato de versionamento.

O código-fonte fica em
[thepaneb/rust-isis-report-lib](https://github.com/thepaneb/rust-isis-report-lib)
e o crate em [crates.io](https://crates.io/crates/isis-report-lib).
