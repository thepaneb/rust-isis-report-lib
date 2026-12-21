# Vindo do ReportLab ou WeasyPrint

Esta biblioteca não é uma API de canvas: você descreve o relatório (metadados,
layout, dados) e ela renderiza HTML, PDF, XLSX, CSV, texto, Markdown, JSON/JSONL
e Parquet a partir da mesma descrição. Se você vem de uma biblioteca de PDF
imperativa, esta página mapeia os conceitos e mostra o mesmo documento em cada
ferramenta.

## Mapeamento de conceitos

| ReportLab | WeasyPrint | isis-report-lib |
| --- | --- | --- |
| Desenho com `canvas` | HTML + CSS | Um payload (`meta` + `layout` + `data`, ou `sections`) |
| Flowables do Platypus (`Paragraph`, `Table`) | Elementos HTML | Definições de campo no `layout` e registros em `data` |
| `ParagraphStyle`, `TableStyle` | Regras CSS | Opções de campo (`alignment`, `format_mask`, `cell_rules`) e templates MiniJinja |
| Callbacks `onPage` | Margin boxes `@page` | Templates de header/footer em `PdfOptions` e o rodapé localizado padrão |
| `canvas.drawString` para números de página | `counter(page)` | Template de footer do Chromium (`pageNumber`/`totalPages`) |
| Imagens do `matplotlib` para gráficos | Imagens externas | Seções `chart` (SVG inline, 16 tipos) e a máscara `sparkline` |
| Larguras de coluna manuais | Tabelas CSS | Layout automático a partir da definição do layout |
| `pdfencrypt` | - | `PdfEncryption` (AES-256) |
| Ghostscript para PDF/A | - | `PdfProfile::with_pdf_a(PdfAConformance::...)` |

## O mesmo documento em cada ferramenta

Um relatório pequeno: um título, uma tabela e um total.

**ReportLab**

```python
from reportlab.lib import colors
from reportlab.lib.styles import getSampleStyleSheet
from reportlab.platypus import Paragraph, SimpleDocTemplate, Table, TableStyle

styles = getSampleStyleSheet()
document = SimpleDocTemplate("report.pdf", title="Sales")
rows = [["Product", "Total"], ["Pen", "12.50"], ["Pencil", "3.00"], ["Total", "15.50"]]
table = Table(rows)
table.setStyle(TableStyle([("GRID", (0, 0), (-1, -1), 1, colors.grey)]))
document.build([Paragraph("Sales", styles["Title"]), table])
```

**WeasyPrint**

```python
from weasyprint import HTML

HTML(string="""
  <h1>Sales</h1>
  <table><tr><th>Product</th><th>Total</th></tr>
  <tr><td>Pen</td><td>12.50</td></tr><tr><td>Pencil</td><td>3.00</td></tr>
  <tr><td>Total</td><td>15.50</td></tr></table>
""").write_pdf("report.pdf")
```

**isis-report-lib (Rust)**

```rust
use isis_report_lib::{PdfOptions, Report};
use serde_json::json;

let report = Report::builder()
    .title("Sales")
    .layout(json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
    }))
    .data(json!([
        {"product": "Pen", "total": 12.5},
        {"product": "Pencil", "total": 3.0}
    ]))
    .build()?;
let pdf = report.export_pdf(&PdfOptions::default())?;
```

O total é calculado pelo `aggregate`, a moeda vem de `meta.locale`, e o mesmo
payload também produz HTML, CSV, XLSX, texto, Markdown, JSON/JSONL e Parquet.

## Header, footer e números de página

**ReportLab**: desenhe no `onPage`; **WeasyPrint**: `@bottom-center { content: counter(page) }`.

**isis-report-lib**: o rodapé padrão é localizado e mostra a contagem de
páginas; substitua-o com um template de footer do Chromium:

```rust
let options = PdfOptions::default().with_footer_template(
    "<div style='font-size:9px'>Page <span class='pageNumber'></span> of <span class='totalPages'></span></div>",
);
```

A saída PDF/UA desabilita os templates de header/footer porque esse conteúdo
não é marcado.

## Gráficos

**ReportLab/WeasyPrint** embutem uma imagem de gráfico gerada em outro lugar.
**isis-report-lib** desenha gráficos como SVG inline a partir de uma seção:

```json
{"type": "chart", "title": "Revenue",
 "chart": {"kind": "bar", "labels": ["Q1", "Q2"], "values": [310000, 355000]}}
```

Gráficos `bar` (vertical ou horizontal), `line`, `area`, `scatter`, `pie`,
`donut`, `gauge`, `stacked`, `heatmap`, `radar`, `waterfall`, `treemap`,
`funnel`, `bullet`, `boxplot` e `histogram` são suportados, além da máscara
`sparkline` e de códigos QR via feature `barcode` (`qr_code()`,
`isis-report qr` ou MCP `qr_code`).

## PDFs de arquivamento e criptografados

```rust
use isis_report_lib::{PdfAConformance, PdfEncryption, PdfOptions, PdfPermissions, PdfProfile};

let archival = PdfProfile::new().with_pdf_a(PdfAConformance::A3b);
let encrypted = PdfOptions::default().with_encryption(
    PdfEncryption::new("user-password", "owner-password")
        .with_permissions(PdfPermissions::none().with_print(true)),
);
```

PDF/A e PDF/UA não podem ser criptografados; a biblioteca rejeita a combinação
antes de renderizar.

## Trade-offs

- **Você abre mão do controle em nível de canvas.** O que o CSS não expressa
  precisa de um template customizado (`RenderOptions::with_template_dir`).
- **PDF precisa do Chromium** (ou do renderizador fulgur in-process
  experimental), enquanto ReportLab e WeasyPrint trazem o próprio renderizador.
- **Você ganha** um payload para todas as saídas (HTML, PDF, XLSX, CSV, texto,
  Markdown, JSON/JSONL e Parquet), tabelas, agregados, crosstab, notas,
  gráficos, quotas e selo de assinatura embutidos.
- A referência em Python tem o mesmo contrato de payload, então um payload pode
  transitar entre as duas implementações.

Depois: o [quickstart](index.md), o [cookbook](cookbook.md) e o
[guia de migração do Python](migration-python.md).
