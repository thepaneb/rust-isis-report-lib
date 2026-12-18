# Atualizando de 1.x para 2.0

`2.0.0` é a primeira release major depois do contrato `1.0`. Ela muda a forma
pública do crate de duas maneiras, ambas planejadas no
[plano 2.0](../plan-2.0.md): caminhos de módulo deixam de ser API pública, e as
variantes de erro passam a carregar um payload estruturado.

## O que quebra

### 1. Caminhos de módulo

A raiz do crate é agora o único contrato curado. Estes módulos são
`pub(crate)` e seus caminhos não resolvem mais:

`api`, `charts`, `codes`, `crosstab`, `error`, `export`, `formatting`,
`layout`, `logging`, `media`, `options`, `payload`, `pdf`, `pyops`, `rendering`,
`report`, `service`, `text`, `toon`, `value`.

Os itens continuam alcançáveis pelos re-exports da raiz:

```rust
// 1.x
use isis_report_lib::formatting::format_value;
use isis_report_lib::value::Value;

// 2.0
use isis_report_lib::{format_value, Value};
```

Módulos públicos que permanecem: `cli`, `inputs`, `pades`, `pdf_backend`,
`signing`, `wasm` e `python`.

Alguns itens que só eram alcançáveis pelos módulos escondidos sumiram; o
changelog os lista. Os helpers que valia manter foram para a raiz
(`inline_css_document`, `color_scale_fill`, `scale_fill`, `color_domain`,
`sanitize_html`, `sanitize_text`, `wrap_report_text`, `PREAMBLE`, `FOOTER`,
`log_value`, `log_value_with_limit`, `MAX_LOG_FIELD`).

### 2. Payloads de erro

`Error` mantém os nomes das variantes, mas `Payload`, `Layout`, `Option`,
`Template`, `Pdf` e `Signature` agora guardam um [`Detail`] em vez de `String`:

```rust
// 1.x
match error {
    Error::Payload(message) => eprintln!("bad payload: {message}"),
    other => return Err(other),
}

// 2.0
match error {
    Error::Payload(detail) => eprintln!("bad payload: {} ({:?})", detail.message, detail.field),
    other => return Err(other),
}
```

- A saída de `Display` não muda: `Detail` renderiza a mensagem.
- Os construtores (`Error::payload(msg)`, `Error::option(msg)`, ...) não mudam e
  criam um `Detail` sem campo.
- Os construtores novos `*_field` (`payload_field`, `layout_field`,
  `option_field`, `template_field`, `pdf_field`, `signature_field`) anexam o
  nome do campo, e muitos erros de validação já o preenchem.

## O que não muda

- Formatos de payload, semântica de layout, saídas (HTML, CSV, texto, XLSX,
  PDF) e perfis de conformidade.
- Features e MSRV (Rust 1.89).
- Os comandos e flags da CLI.
- O selo de assinatura de origem/integridade.

## Checklist de migração

1. Troque imports `isis_report_lib::<módulo>::` pelo caminho da raiz; o
   compilador lista cada caminho quebrado.
2. Atualize matches em variantes de `Error` que liam o payload string: use
   `detail.message` e `detail.field`.
3. Rode `cargo semver-checks` contra o último release 1.x para ver as quebras
   intencionais.
4. Mantenha a MSRV em Rust 1.89 ou mais nova.

Se faltar algum passo de migração neste guia, abra uma issue com o código que não
compila.
