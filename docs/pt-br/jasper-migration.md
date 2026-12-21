# Migrando do JasperReports

O JasperReports (`.jrxml`) é uma engine de template orientada a página: você descreve bandas, campos, expressões e estilos, e a engine posiciona tudo. O `isis-report-lib` é orientado a dados: você envia um payload (`meta` + `layout`/`sections` + `data`) e escolhe a saída (PDF, HTML, XLSX, CSV, texto, Markdown, JSON/JSONL ou Parquet). A tabela abaixo mapeia os conceitos usuais de JRXML para os equivalentes.

| JasperReports | isis-report-lib |
| --- | --- |
| Template `.jrxml` | Payload (`meta` + `layout` ou `sections` + `data`); um template MiniJinja via `RenderOptions::with_template_dir` quando precisar de marcação customizada |
| `<parameter>` | Uma chave de `meta` ou uma opção de campo |
| `<field>` | Um campo de `layout` (`label`, `format_mask`, `alignment`, ...) |
| `<variable calculation="Sum">` | Campo com `aggregate: sum` (exato para entradas `Int`/`UInt`/`Decimal`) |
| `<group>` | Um grupo aninhado no `layout` |
| Banda de cabeçalho do grupo | Campos daquele nível (`layout.<grupo>.<campo>`) |
| Banda de detalhe | Uma lista de detalhe (`layout.<grupo>.<filho>`) |
| Banda de sumário | O rodapé de `aggregate` (ou `meta.summary_side`) |
| `<textField pattern="#,##0.00">` | Padrão literal no `format_mask` (`#,##0.00`, `MM/yy`), arredondamento half-even |
| Totais `BigDecimal` | Agregação exata para entradas `Decimal`; `running_balance` mantém os decimais |
| `printWhenExpression` | `$print_when` ou `visible_when` do campo |
| Largura de coluna | `width: "12ch"` no campo (ou um percentual) |
| Nova página por grupo | `$page_break: "before"` ou `"after"` |
| `<image>` de arquivo ou URL | Seção `image` com data URI (caminhos e URLs nunca são lidos) |
| `<barcode>` / QR | Gere um SVG com `isis-report qr <value> -o qr.svg` (ou `qr_code()` com a feature `barcode`) e incorpore como data URI |
| `<crosstab>` | Seção `crosstab` |
| `<subreport>` | Entradas extras em `sections` (`table`, `text`, `kpi`, `chart`, `image`, `toc`, `html`) |
| JasperReports Server / agendador | A CLI, a imagem Docker ou a GitHub Action |
| Expressões Java | Expressões MiniJinja em templates; os dados do payload nunca são executados |
| Locale e formatos de data | `meta.locale` e os padrões de máscara |

## Exemplo

Um relatório JRXML com título, um grupo de pedidos, detalhe de itens e total do grupo:

```xml
<title><band height="40"><staticText><text>Orders</text></staticText></band></title>
<field name="order" class="java.lang.Integer"/>
<group name="OrderGroup">
  <groupExpression>$F{order}</groupExpression>
  <groupHeader><band height="20"><textField>$F{order}</textField></band></groupHeader>
  <detail><band height="20"><textField>$F{amount}</textField></band></detail>
  <groupFooter>
    <band height="20"><textField pattern="#,##0.00">
      <textFieldExpression>$V{OrderTotal}</textFieldExpression>
    </textField></band>
  </groupFooter>
</group>
```

vira:

```rust
use isis_report_lib::{Report, RenderOptions, Value};
use serde_json::json;

let payload = Value::from_json(json!({
    "meta": {"title": "Orders", "locale": "pt-BR"},
    "layout": {
        "orders": {
            "order": {"label": "Order", "format_mask": "int"},
            "items": {"amount": {"label": "Amount", "format_mask": "currency", "aggregate": "sum"}}
        }
    },
    "data": [{"orders": [{"order": 1, "items": [{"amount": 10.1}, {"amount": 20.2}]}]}]
}));
let report = Report::from_value(payload)?;
let html = report.render_html(&RenderOptions::default())?;
```

Dinheiro permanece exato: `10.1 + 20.2` soma `30.3` em `Decimal`, não
`30.299999999999997`.

## O que muda

- **Bandas viram um formato de dados.** Não existe lista de bandas orientada a página: os grupos repetem cabeçalho, detalhes e rodapé, e a engine cuida da paginação.
- **Não há linguagem de expressão sobre os dados.** Valores de campo são formatados com máscaras e agregados; lógica (filtros, ordenação) usa os parâmetros declarativos (`$print_when`, `$order_by`, `visible_when`).
- **Imagens só como data URIs**, por desenho: o renderizador nunca lê um caminho nem busca uma URL a partir de um payload.

## O que não mapeia

- Código Java em expressões ou scriptlets: não há scripting embutido. Efeitos colaterais pertencem à aplicação que monta o payload.
- Posicionamento de bandas com precisão de pixel: a saída é HTML/CSS, então o layout flui em vez de ser absoluto.
- Agendamento e repositórios do lado do servidor: use a CLI, o Docker ou a GitHub Action.

## Checklist de migração

Use esta sequência para cada relatório JRXML; o
[toolbox de migração](migration-toolbox.md) indexa cada comando.

- [ ] **Inventarie o relatório.** Registre parâmetros, fonte/consulta de dados,
  campos, grupos, bandas de detalhe, variáveis/expressões, subrelatórios,
  gráficos/imagens/QR, locales, formatos de saída e qualquer agendamento no
  servidor; anote quais saídas os consumidores ainda usam.
- [ ] **Mapeie a forma dos dados.** Transforme cabeçalhos/detalhes/rodapés de
  grupo em grupos aninhados no `layout` ou em `sections`; mapeie variáveis
  `Sum`/`Count`/`Average` para `aggregate`; troque expressões Java por opções
  declarativas (`$print_when`, `$order_by`, `visible_when`, `format_mask`,
  `$row_rules`).
- [ ] **Crie e valide o payload.**
  ```console
  isis-report init my-report
  # edite my-report/payload.json ou monte em código com from_csv/from_rows
  isis-report validate my-report/payload.json --json
  isis-report schema --output schema.json
  ```
  O schema documenta `meta` + `layout`/`sections` + `data`; `validate --json` é
  seguro em CI e aplica quotas cedo.
- [ ] **Pré-visualize e itere.** Rode
  `isis-report serve my-report/payload.json --open --watch`, compare com uma
  renderização de referência do Jasper e rode `isis-report lint` para templates
  customizados. Leve o carregamento de dados para a aplicação com
  JSON/JSONL/TOON/CSV/Markdown, `from_rows`, Arrow/Polars/DuckDB/SQLite ou as
  features de Parquet/Excel/XML.
- [ ] **Verifique as saídas.** Renderize cada formato exigido (`isis-report
  generate payload.json --format ... -o ...`) e compare com a renderização
  legada; use `isis-report diff before.json after.json --format html` (ou
  `csv`/`json`/`markdown`) para proteger refatorações de payload ou locale e
  confira totais, RTL, estados vazios e campos ausentes (`hide_if_missing`).
- [ ] **Valide a conformidade.** Para relatórios de arquivamento ou acessíveis,
  adicione as flags de perfil (`--pdf-a 3b`, `--pdf-ua`, `--pdf-ua-2`,
  `--attach`, `--factur-x`) e rode o veraPDF; veja
  [Conformidade PDF](pdf-conformance.md) para as combinações aceitas. Use
  `isis-report structure report.pdf --json` para inspecionar a marcação e
  `inspect` para criptografia.
- [ ] **Ligue a entrega e proteja.** Mantenha senhas em variáveis de ambiente
  (`--user-password-env`/`--owner-password-env`, ou `--password-env` para
  inspeção), assine com `isis-report sign`/`verify` só quando um selo de origem
  for necessário (não é PAdES), e renderize no CI com a GitHub Action ou o
  container GHCR. Nunca carregue templates de fontes não confiáveis nem caminhos
  ou URLs vindos do payload.
- [ ] **Descomissione.** Mantenha o JRXML/servidor Jasper legado em somente
  leitura até um ciclo completo de relatórios bater, depois arquive os arquivos
  `.jrxml` e jobs agendados e remova suas credenciais.

## Segurança

Expressões JRXML são código e rodam dentro da JVM. Aqui, os dados do payload são tratados como não confiáveis e escapados, e os templates são MiniJinja com autoescape HTML: veja o [modelo de segurança](security-model.md). Nunca carregue templates de uma fonte não confiável.
