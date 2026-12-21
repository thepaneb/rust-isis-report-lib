# Toolbox de migração

Um índice único das ferramentas locais que ajudam a migrar um pipeline de
relatórios para o `isis-report-lib`: criar um projeto inicial, validar payloads,
pré-visualizar HTML, comparar saídas, inspecionar PDFs, renderizar gráficos e
expor a biblioteca para agentes ou CI. Tudo roda localmente e falha fechado com
entrada inválida; rode `isis-report <command> --help` para ver as opções da
versão instalada.

## Visão geral

| Tarefa | Ferramenta ou comando | Detalhes |
| --- | --- | --- |
| Criar um projeto | `isis-report init [dir] [--from <file>] [--force]` | Grava `payload.json` (opcionalmente inferido de dados CSV/Parquet/Excel), `templates/report.jinja` e `README.md` |
| Imprimir o JSON Schema do payload | `isis-report schema [--output schema.json]` | Schema do contrato `meta` + `layout`/`sections` + `data` |
| Validar payload, template e limites de quota | `isis-report validate <input> [--json] [--template-dir DIR --template-name NAME]` | Relatório consolidado com resumo do payload, limites efetivos, variáveis/desconhecidas do template e erros |
| Pré-visualizar HTML ao vivo | `isis-report serve <input> [--open] [--watch] [--port N]` | Escuta em `127.0.0.1`; `--watch` recarrega quando a entrada ou os templates mudam |
| Lint de template customizado | `isis-report lint <template> --input <payload> [--template-dir DIR]` | Informa variáveis e nomes desconhecidos |
| Comparar dois payloads | `isis-report diff <left> <right> [--format ...] [--context N]` | Diff unificado de HTML, CSV, texto, Markdown, JSON ou JSONL |
| Renderizar um spec de gráfico | `isis-report chart <spec.json> [-o chart.svg]` | Qualquer tipo de gráfico suportado, sem depender de um relatório; `-` lê stdin |
| Gerar um QR code | `isis-report qr <value> [-o qr.svg]` | SVG QR code (feature `barcode`, habilitada por `cli`); `--scale`, `--border`, `--dark`, `--light`, `--error l/m/q/h`; `-` lê stdin |
| Inspecionar PDFs | `isis-report inspect` / `structure` | Criptografia/permissões e árvore de estrutura (papéis, alt text, MCIDs) |
| Imprimir a skill de agente | `isis-report skill [--output SKILL.md]` | `SKILL.md` embutido para assistentes de código |
| Servidor MCP | `isis-report-mcp` (feature `mcp`) | [Servidor MCP](mcp.md) |
| Renderizar em CI | GitHub Action ou container GHCR | [Action README](https://github.com/thepaneb/rust-isis-report-lib/blob/main/action/README.md) |

## Scaffold e descrição

```console
isis-report init my-report
cd my-report
isis-report generate payload.json -o report.pdf --template-dir templates --template-name report.jinja
isis-report schema --output schema.json
```

Para inferir `payload.json` de um arquivo de dados real:

```console
isis-report init sales --from data.csv --sample-rows 10
```

`init --from data.csv` (ou `.parquet`/`.xlsx`) infere `payload.json` de um
arquivo de dados real: o título vem do nome do arquivo, o `layout` plano recebe
labels e máscaras de formato (`str`, `int`, `float`, `bool`, `date`) e até cinco
linhas de amostra são embutidas (`--sample-rows N`; `--sheet NAME` escolhe uma
aba do Excel e `--delimiter CHAR` o delimitador CSV). Entrada Parquet e Excel
exige as features `parquet`/`excel` (`--features cli,parquet,excel`); CSV
funciona com a CLI padrão. `init` não sobrescreve arquivos existentes sem
`--force`. Use `isis-report skill` para imprimir o contrato de payload,
máscaras, opções e guardrails para um agente.

## Validar e pré-visualizar

`validate` checa a forma do payload, quotas, campos obrigatórios e o template
selecionado; payloads de seções escolhem `sections.jinja` quando o padrão
`tabular.jinja` é mantido. `--template-dir` coloca templates customizados por
cima dos embutidos e `--template-name` seleciona um. Passe `--json` para CI: o
relatório consolidado contém `valid`, o resumo do payload, os `limits`
efetivos, `template` (`name`, `valid`, `variables`, `unknown_variables`) e
`errors`, incluindo achados de template e falhas de payload. Outras flags são
`--max-rows`, `--max-bytes`, `--unlimited`, `--delimiter` e `--input-format`
(detectado por `.json`, `.jsonl`, `.toon`, `.csv`, `.md` ou `.markdown`).
Falhas de validação saem com código 1; `--json` ainda devolve o relatório com
`valid: false`.

```console
isis-report validate report.json --json
isis-report validate report.json --template-dir templates --template-name report.jinja --json
isis-report validate rows.csv --max-rows 10000
isis-report serve report.json --open --watch
```

`serve` renderiza o HTML de novo a cada requisição e recarrega o navegador
quando a entrada ou os templates mudam.

## Comparar, lint e inspecionar

```console
isis-report diff before.json after.json --format html
isis-report diff left.json right.json --format csv --context 5
isis-report lint tabular.jinja --input report.json
isis-report chart chart-spec.json -o chart.svg
cat chart-spec.json | isis-report chart - > chart.svg
isis-report qr "https://example.com/order/42" --scale 4 --border 2 --error m -o qr.svg
isis-report inspect report.pdf --json
isis-report structure report.pdf --json
```

- `diff` devolve 0 quando as saídas renderizadas são idênticas, 1 quando
  diferem, e imprime um diff unificado por linhas; `--format` aceita `html`,
  `csv`, `text`, `markdown`, `json` e `jsonl`.
- `lint` checa a sintaxe do template e lista variáveis e nomes desconhecidos.
- `chart` renderiza qualquer spec de gráfico (`kind`, `labels`/`values`,
  `series`, ...) em SVG; `-` lê o spec do stdin.
- `qr` (alias `barcode`) renderiza um QR code em SVG com `--scale`, `--border`,
  `--dark`, `--light` e `--error` (`l`/`m`/`q`/`h`); `-` lê o valor do stdin. A
  feature `cli` habilita `barcode`; o servidor MCP expõe `qr_code` quando
  compilado com `barcode`.
- `inspect` informa criptografia, cifra, versão, tamanho de chave e permissões;
  `structure` despeja papéis, alt text e MCIDs. PDFs criptografados recebem
  senha apenas via `--password-env VAR`.

## Servidor MCP

```console
cargo install isis-report-lib --features mcp
```

O `isis-report-mcp` fala MCP por stdio e expõe `render_html`, `render_text`,
`generate_csv`, `generate_markdown`, `generate_json`, `generate_jsonl`,
`render_chart`, `validate_payload`, `diff_payloads`, `export_xlsx`,
`write_parquet`, `qr_code` (com `barcode`) e `payload_schema`, além dos recursos
`isis-report://skill` e `isis-report://payload-schema` e do prompt
`render_report`. Aponte um cliente para o binário:

```json
{
  "mcpServers": {
    "isis-report": {
      "command": "isis-report-mcp"
    }
  }
}
```

Compile com `--features mcp,xlsx,parquet` para habilitar `export_xlsx` e
`write_parquet`. Veja o [servidor MCP](mcp.md) para argumentos e notas.

## GitHub Action e container

```yaml
steps:
  - uses: actions/checkout@v4
  - uses: thepaneb/rust-isis-report-lib/action@v2.0.0
    with:
      payload: reports/board.json
      output: out/board.pdf
      format: pdf
      args: --pdf-a 3b
  - uses: actions/upload-artifact@v4
    with:
      name: board-pack
      path: out/board.pdf
```

As entradas da Action são `payload` (obrigatória), `output` (obrigatória),
`format` (`pdf` por padrão, ou `html`, `csv`, `text`, `xlsx`, `markdown`, `json`
ou `jsonl`), `input-format` (quando não for possível inferir), `version`
(versão do crate instalada quando a CLI não está no `PATH`, padrão `2`) e
`args` (flags extras de `isis-report generate`). Ela roda em runners Linux,
macOS e Windows via `bash` e instala a CLI com `cargo install` só quando ela
não existe. PDF exige Chromium/Chrome; `ubuntu-latest` já tem. Veja o
[Action README](https://github.com/thepaneb/rust-isis-report-lib/blob/main/action/README.md)
e o [workflow de exemplo](https://github.com/thepaneb/rust-isis-report-lib/blob/main/action/example.yml).

A imagem GHCR traz a CLI com Chromium e roda como usuário não-root:

```console
docker run --rm -v "$PWD:/data" ghcr.io/thepaneb/rust-isis-report-lib:2.0.0 \
  generate report.json -o report.pdf --pdf-a 3b
```

## Sequência sugerida de migração

1. **Modele o payload.** Comece com `isis-report init` (ou
   `isis-report init --from data.csv`) ou mapeie seu template e fonte de dados
   para `meta` + `layout`/`sections` + `data`; use `isis-report schema` como
   referência.
2. **Valide cedo.** Rode `isis-report validate payload.json --json` no CI antes
   de renderizar; mantenha senhas fora de payloads e argumentos.
3. **Pré-visualize e itere.** Use `serve --watch` ao editar o payload ou um
   template customizado (`components.jinja` é embutido) e `lint` para templates.
4. **Compare refatorações.** Rode o diff com `--format html` (`isis-report diff
   before.json after.json --format html`; ou `csv`/`json`/`markdown`) para pegar
   mudanças inesperadas.
5. **Produza todas as saídas.** Use `isis-report generate` com o `--format`
   necessário; adicione `--pdf-a`, `--pdf-ua`/`--pdf-ua-2`, `--attach` ou
   `--factur-x` quando precisar e valide a conformidade PDF com o veraPDF (veja
   [Conformidade PDF](pdf-conformance.md)).
6. **Entregue e arquive.** Assine com `sign`/`verify` só se precisar de selo de
   origem (não é PAdES), automatize a renderização com a Action ou o container e
   arquive o template antigo só depois que um ciclo completo de relatórios bater.

## Referências

- [Guia de migração do Python](migration-python.md)
- [Migração do JasperReports](jasper-migration.md)
- [Vindo do ReportLab ou WeasyPrint](coming-from-reportlab-weasyprint.md)
- [Conformidade PDF](pdf-conformance.md)
- [Servidor MCP](mcp.md)
- [Cookbook](cookbook.md)
- [Modelo de segurança](security-model.md)
