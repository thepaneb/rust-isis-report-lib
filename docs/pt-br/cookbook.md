# Receitas

Receitas curtas para relatórios comuns. Todo payload é um documento JSON (veja
o [contrato de payload](../migration-python.md)); os trechos em Rust usam o
builder tipado [`Report`](https://docs.rs/isis-report-lib).

## Um relatório tabular com totais

```json
{
  "meta": {"title": "Sales", "locale": "en-US", "currency": "USD"},
  "layout": {
    "product": {"label": "Product", "format_mask": "str", "alignment": "left"},
    "units": {"label": "Units", "format_mask": "int", "alignment": "right", "aggregate": "sum"},
    "total": {"label": "Total", "format_mask": "currency", "alignment": "right", "aggregate": "sum"}
  },
  "data": [
    {"product": "Pen", "units": 10, "total": 12.5},
    {"product": "Pencil", "units": 4, "total": 3.0}
  ]
}
```

```rust
use isis_report_lib::{CsvOptions, Report};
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
let csv = report.export_csv(CsvOptions::default())?;
```

`aggregate` aceita `sum`, `count`, `avg`, `min`, `max`, `median` e `distinct`;
os totais aparecem nos rodapés de grupo, no rodapé da tabela e no resumo.

## Um board pack a partir de seções

O [board pack de demonstração](https://github.com/thepaneb/rust-isis-report-lib/blob/main/demo/board_pack.json)
combina sumário, texto, KPIs, tabela, gráfico e tabela cruzada.

```console
isis-report generate demo/board_pack.json -o board-pack.pdf
```

```rust
use isis_report_lib::{from_json_str, Report};

let payload = from_json_str(&std::fs::read_to_string("demo/board_pack.json")?, None, None)?;
let report = Report::from_value(payload)?;
let html = report.render_html_default()?;
```

As seções são `table`, `text`, `kpi`, `chart`, `image`, `toc`, `crosstab` e `html`.

## Uma tabela cruzada (crosstab)

```json
{
  "meta": {"title": "Orders by region"},
  "sections": [{
    "type": "crosstab",
    "title": "Orders by region",
    "rows": "region",
    "columns": "quarter",
    "measure": "orders",
    "function": "sum",
    "data": [
      {"region": "North", "quarter": "Q3", "orders": 210},
      {"region": "North", "quarter": "Q4", "orders": 260},
      {"region": "South", "quarter": "Q3", "orders": 180}
    ]
  }]
}
```

Linhas e colunas são agrupadas, a medida é agregada por célula e os totais de
linha, de coluna e geral são incluídos.

## RTL e números localizados

```json
{
  "meta": {"title": "التقرير", "locale": "ar-EG", "direction": "rtl"},
  "layout": {"total": {"label": "الإجمالي", "format_mask": "currency", "alignment": "right"}},
  "data": [{"total": 1234.5}]
}
```

`meta.direction` inverte a direção do documento e o alinhamento lógico das
tabelas; `locale` comanda números, moeda, percentuais e datas (20 locales
batem com o Babel exatamente).

## PDF/A com anexo e PDF/UA-2

```rust
use isis_report_lib::{PdfAConformance, PdfAttachment, PdfOptions, PdfProfile, RenderOptions};

let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A3b)
    .with_attachment(PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec()));
let pdf = report.export_pdf_with_profile(&RenderOptions::default(), &PdfOptions::default(), &profile)?;

let accessible = PdfProfile::new().with_pdf_ua2(true);
```

PDF/A-3b/4e/4f aceitam arquivos embutidos; PDF/A-1/2 e o perfil 4 base não.
Criptografia não pode ser combinada com PDF/A ou PDF/UA.

## Uma nota fiscal Factur-X

```rust
use isis_report_lib::{FacturX, FacturXLevel, PdfOptions, PdfProfile, RenderOptions};

let invoice = FacturX::new(std::fs::read_to_string("factur-x.xml")?).with_level(FacturXLevel::En16931);
let profile = PdfProfile::new().with_factur_x(invoice);
let pdf = report.export_pdf_with_profile(&RenderOptions::default(), &PdfOptions::default(), &profile)?;
```

Ou pela CLI: `isis-report generate invoice.json -o invoice.pdf --factur-x factur-x.xml`.
`with_factur_x` seleciona PDF/A-3b, embute o XML como `factur-x.xml` com a
relação `/Data` e o declara nos metadados XMP.

## Streaming de um CSV grande

`export_csv` devolve a saída inteira em memória; as variantes de writer fazem
streaming:

```rust
use std::io::BufWriter;

use isis_report_lib::CsvOptions;

let mut writer = BufWriter::new(std::fs::File::create("out.csv")?);
report.write_csv(&mut writer, CsvOptions::default().with_delimiter(';'))?;
```

`write_text` e `write_xlsx` seguem o mesmo formato. `XlsxOptions` também
habilita tabelas do Excel, fórmulas `SUBTOTAL` nas linhas de total, títulos
mesclados e sparklines nativas:

```rust
use isis_report_lib::XlsxOptions;

let options = XlsxOptions::new()
    .with_excel_table(true)
    .with_totals_formula(true)
    .with_merge_title(true)
    .with_native_sparklines(true);
let bytes = report.export_xlsx(options)?;
```

## Ler Parquet e Excel

```rust
use isis_report_lib::{from_excel, from_parquet};

let from_parquet_file = from_parquet("sales.parquet", None, None)?;
let from_workbook = from_excel("sales.xlsx", Some("Orders"), None, None)?;
```

As features são `parquet` (implica `arrow`) e `excel`; veja
[entradas por feature](../feature-gated-inputs.md).

## Assinar e verificar um PDF

```rust
use isis_report_lib::{generate_hmac_key, sign_pdf, verify_pdf_with_key, SignatureAlg};

let key = generate_hmac_key(32)?;
let signed = sign_pdf(&pdf, &key, SignatureAlg::HmacSha256, Some("portal-1"), None)?;
let info = verify_pdf_with_key(&signed, &key, SignatureAlg::HmacSha256);
assert!(info.valid);
```

O selo é um envelope de origem/integridade anexado depois do `%%EOF`, não uma
assinatura PAdES. A verificação nunca entra em panic: confira `info.valid` e
`info.reason`.

## Estilos de cabeçalho, título, subtítulo e resumo

`meta.style` define cores e tipografia para quatro locais do relatório. Cores
aceitam `#rgb` ou `#rrggbb` (normalizadas em minúsculas), flags são booleanos, e
chaves ou cores inválidas falham na validação.

```json
{
  "meta": {
    "title": "Sales",
    "sub_title": "FY26",
    "style": {
      "header": {"background": "#123456", "color": "#ffffff", "bold": true, "italic": false},
      "title": {"color": "#0a2f46", "italic": true},
      "subtitle": {"color": "#646c79"},
      "summary": {"background": "#f5f5f5", "bold": true}
    }
  },
  "layout": {"v": {"label": "V", "format_mask": "int", "aggregate": "sum"}},
  "data": [{"v": 1}]
}
```

No HTML os estilos mapeiam para as células de cabeçalho, título, subtítulo e o
bloco `.summary`. No XLSX valem para as linhas de cabeçalho de todas as
planilhas, linhas de título, linhas de subtítulo das tabelas e linhas de dados
da planilha Summary; o fundo do cabeçalho usa o brand color do tema (ou
`#0A2F46`) quando não definido.

## Templates customizados e componentes

Coloque seus próprios templates sobre os embutidos com `--template-dir` (ou
`RenderOptions::with_template_dir`). O crate traz `components.jinja` com macros
reutilizáveis:

```jinja
{% from 'components.jinja' import cover, disclaimer, kpi_grid, signature_block %}
{{ cover('Annual report', subtitle='2026', company='ACME', lines=[('Period', 'FY26')]) }}
{{ kpi_grid([{'label': 'Revenue', 'value': 1234.5, 'format_mask': 'currency'}], fmt) }}
{{ signature_block('Gil Barboza', role='CFO', date='2026-12-17') }}
{{ disclaimer('Figures are unaudited.') }}
```

As macros recebem os dados como argumentos (macros importadas não veem o
contexto de quem chama); `fmt` é o formatador ciente de locale do relatório e
todo valor é autoescapado como dado do relatório. Selecione um template
customizado com
`isis-report generate report.json --template-dir templates --template-name report.jinja`
ou `RenderOptions::default().with_template_dir("templates").with_template_name("report.jinja")`.

## Comandos de uma linha

```console
isis-report generate report.json -o report.pdf
isis-report generate report.json --format xlsx -o report.xlsx
isis-report generate report.json --format xlsx --reproducible -o report.xlsx
isis-report generate report.json --format xlsx --excel-table --totals-formula --merge-title --native-sparklines -o report.xlsx
isis-report generate report.json --format csv --bom -o report.csv
isis-report generate report.json --format markdown -o report.md
isis-report generate report.json --format json -o report.out.json
isis-report generate report.json --format jsonl -o rows.out.jsonl
isis-report generate report.json --format parquet -o report.parquet
isis-report render report.toon --format html -o report.html
isis-report generate table.md --format csv -o table.csv
isis-report generate report.json -o report.pdf --pdf-a 3b --attach data.csv
isis-report generate report.json -o invoice.pdf --factur-x factur-x.xml
isis-report lint tabular.jinja --input report.json
isis-report validate report.json --json
isis-report diff antes.json depois.json --format csv
isis-report sign report.pdf --key-file secret.key -o signed.pdf
isis-report verify signed.pdf --key-file secret.key
isis-report structure report.pdf --json
isis-report chart spec.json --output chart.svg
isis-report qr "https://example.com/order/42" --output qr.svg
isis-report skill --output SKILL.md
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
isis-report completions zsh > _isis-report   # bash | fish | powershell | elvish
isis-report man > isis-report.1
```
