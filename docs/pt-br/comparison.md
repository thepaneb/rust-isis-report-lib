# Como se compara

Não existe a melhor biblioteca de PDF - a escolha certa depende de onde o layout
vive, quais saídas você precisa e quanto de runtime pode embarcar. Esta página é
um resumo justo das principais alternativas para um projeto Rust, revisado em
dezembro de 2026. WeasyPrint, ReportLab e fpdf2 são maduras e ativamente
mantidas; este projeto é mais novo, então pese maturidade e ecossistema. A
referência em Python tem sua própria
[página de comparação](https://thepaneb.github.io/isis-report-lib/comparison/).

|  | **isis-report-lib** | [WeasyPrint](https://weasyprint.org/) | [Typst](https://typst.app/) | [genpdf](https://docs.rs/genpdf)/[printpdf](https://docs.rs/printpdf) | [ReportLab](https://www.reportlab.com/) |
| --- | --- | --- | --- | --- | --- |
| **Modelo de layout** | HTML MiniJinja + dados hierárquicos | HTML/CSS | Markup Typst | API Rust | API Python |
| **Engine de PDF** | Chromium via CDP (padrão); fulgur in-process (experimental) | engine própria | engine própria | writer próprio | engine própria |
| **Precisa de navegador** | Só para PDF; as demais saídas rodam in-process | Não | Não | Não | Não |
| **Suporte a CSS** | Chromium completo | CSS Paged Media | estilos Typst, não CSS | Nenhum | Estilos próprios |
| **JavaScript** | Desabilitado na renderização | Não executa | Não aplicável | Não aplicável | Não aplicável |
| **Saídas** | PDF, HTML, XLSX, CSV, texto puro, Markdown, JSON/JSONL, Parquet | PDF, PNG | PDF, PNG, SVG | PDF | PDF (+ bitmap) |
| **Registros aninhados** | Embutido (grupos → seções/tabelas) | Manual | Manual | Manual | Manual |
| **Tabelas + totais** | Embutido (`aggregate`, crosstab) | HTML manual | Manual | Manual | Tabelas Platypus |
| **Gráficos** | SVG inline (PDF/HTML); gráficos nativos do Excel (XLSX) | Externo/HTML | Nativo | Externo | Externo |
| **PDF/A e PDF/UA** | Família PDF/A completa e PDF/UA-1/2 (validado com veraPDF) | Parcial | Exportação PDF/A e PDF/UA | Nenhum | Limitado |
| **Assinatura** | Selo HMAC-SHA256 / Ed25519 (+ PAdES opcional) | - | - | - | - |
| **Footprint de runtime** | Instalação base sem navegador; PDF adiciona Chromium (ou fulgur) | Pango/fontconfig | binário de ~40 MB | Rust puro | Python puro |

## Quando escolher cada um

**isis-report-lib** - relatórios com muitos dados feitos de registros aninhados,
quando o mesmo payload também precisa virar XLSX/CSV/texto/Markdown/JSON/Parquet, e quando você quer
quotas, um selo à prova de adulteração, PDF/A ou PDF/UA sem escrever o
pós-processamento. O custo do PDF é o Chromium (ou o renderer fulgur
experimental); o resto roda sem navegador.

**WeasyPrint** - um design HTML/CSS que precisa virar PDF sem navegador.
Excelente suporte a CSS Paged Media e um runtime bem menor que o Chromium. A
partir do Rust ela só é alcançável como executável externo (a feature
`weasyprint-cli`), e modelagem de dados aninhados, planilhas e assinatura ficam
por conta da aplicação.

**Typst** - tipografia bonita com uma engine in-process rápida, determinística
e um binário pequeno. Você escreve Typst, não HTML: não há entrada HTML (o
suporte a HTML é exportação, ainda experimental), então um template HTML
existente precisa ser portado.

**genpdf / printpdf** - escrita de PDF de baixo nível em Rust quando você quer
controle total e nenhum navegador. Layout, paginação, tabelas e acessibilidade
são seus para construir.

**ReportLab** - controle programático preciso e longo histórico em pipelines de
notas e extratos, mas é uma API Python: um serviço Rust precisaria de um
interpretador embutido ou de um processo separado.

## Notas sobre a comparação

- "Assinatura" significa um selo de origem/integridade em nível de aplicação.
  Este projeto **não** é uma implementação PAdES e não substitui uma assinatura
  eletrônica qualificada.
- A saída do Chromium não é idêntica byte a byte entre versões do navegador. O
  [renderer fulgur](../spike-pure-rust-html-pdf.md) experimental é o caminho para
  saída determinística; ele ainda não suporta PDF/A, anexos ou criptografia.
- Footprint é qualitativo: meça tamanho de instalação e cold start para o seu
  próprio deployment.
- O formato de entrada `.toon` é específico deste projeto; JSON e CSV são o
  caminho portável.
