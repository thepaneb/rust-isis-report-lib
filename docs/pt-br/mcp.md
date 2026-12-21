# Servidor MCP

A feature `mcp` compila o `isis-report-mcp`, um pequeno servidor
[Model Context Protocol](https://modelcontextprotocol.io) sobre stdio. Ele
envolve a biblioteca para que um agente renderize relatórios sem lançar a CLI:

| Ferramenta | Argumentos | Resultado |
| --- | --- | --- |
| `render_html` | `payload` (string JSON) | o HTML do relatório |
| `render_text` | `payload` | a exportação em texto puro, só do visível |
| `generate_csv` | `payload` | texto CSV |
| `generate_markdown` | `payload` | texto Markdown compatível com GitHub |
| `generate_json` | `payload` | documento JSON do dataset |
| `generate_jsonl` | `payload` | linhas JSON Lines |
| `render_chart` | `spec` (objeto de spec de gráfico) | o SVG do gráfico |
| `validate_payload` | `payload`, `template_name`, `template_dir`, `max_rows`, `max_bytes` opcionais | relatório JSON consolidado (validade, resumo do payload, limites efetivos, variáveis/desconhecidas do template, erros) |
| `diff_payloads` | `left`, `right`, `format` opcional | diff unificado das saídas renderizadas (ou `identical`) |
| `export_xlsx` | `payload` | `.xlsx` em base64 (feature `xlsx`) |
| `write_parquet` | `payload`, `table` opcional | arquivo Parquet em base64 (feature `parquet`) |
| `qr_code` | `value`, `scale`, `border`, `dark`, `light`, `error` opcionais | SVG de QR code (feature `barcode`) |
| `payload_schema` | - | o JSON Schema do payload |

O transporte é JSON-RPC delimitado por linha em stdin/stdout: uma mensagem por
linha. O servidor implementa `initialize`, `ping`, `tools/list`, `tools/call`,
`resources/list`, `resources/read`, `prompts/list` e `prompts/get`; métodos
desconhecidos retornam `-32601` e recursos/prompts desconhecidos `-32602`.
`initialize` anuncia as capacidades `tools`, `resources` e `prompts`.

## Recursos e prompts

| URI do recurso | Conteúdo |
| --- | --- |
| `isis-report://skill` | a skill de agente embutida (`SKILL.md`, Markdown) |
| `isis-report://payload-schema` | o JSON Schema do payload do relatório |

| Prompt | Argumentos | Propósito |
| --- | --- | --- |
| `render_report` | `format` (opcional, padrão `html`) | orienta um agente a ler a skill/schema, montar um payload e chamar a ferramenta correspondente |

## Instalar e configurar

```console
cargo install isis-report-lib --features mcp
```

Aponte um cliente MCP para o binário:

```json
{
  "mcpServers": {
    "isis-report": {
      "command": "isis-report-mcp"
    }
  }
}
```

## Notas

- O servidor não precisa nem faz acesso à rede.
- Os payloads são não confiáveis: passam pela mesma validação da biblioteca, e
  um payload inválido volta como erro de ferramenta (`isError: true`) com
  mensagem clara.
- `validate_payload` também faz lint do template selecionado (o embutido por
  padrão, escolhendo `sections.jinja` para payloads de seções). O `template_dir`
  opcional lê templates de um diretório local confiável; variáveis
  desconhecidas, erros de limite e falhas de template voltam juntos em um único
  relatório JSON.
- O backend de PDF não é exposto pelas ferramentas MCP.
- `export_xlsx` e `write_parquet` só aparecem quando o servidor é compilado com
  as features `xlsx` / `parquet`; os resultados são texto em base64.
- `qr_code` só aparece quando o servidor é compilado com a feature `barcode`
  (`cargo install isis-report-lib --features mcp,barcode`). Aceita `scale`,
  `border`, `dark`, `light` e `error` (`l`/`m`/`q`/`h`) e devolve texto SVG.
