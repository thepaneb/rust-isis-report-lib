# Servidor MCP

A feature `mcp` compila o `isis-report-mcp`, um pequeno servidor
[Model Context Protocol](https://modelcontextprotocol.io) sobre stdio. Ele
envolve a biblioteca para que um agente renderize relatórios sem lançar a CLI:

| Ferramenta | Argumentos | Resultado |
| --- | --- | --- |
| `render_html` | `payload` (string JSON) | o HTML do relatório |
| `render_text` | `payload` | a exportação em texto puro, só do visível |
| `generate_csv` | `payload` | texto CSV |
| `payload_schema` | - | o JSON Schema do payload |

O transporte é JSON-RPC delimitado por linha em stdin/stdout: uma mensagem por
linha. O servidor implementa `initialize`, `ping`, `tools/list` e `tools/call`;
métodos desconhecidos retornam erro `-32601`.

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
- O backend de PDF não é exposto pelas ferramentas MCP.
