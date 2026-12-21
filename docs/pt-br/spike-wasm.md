# Spike: alvo wasm para as saídas sem navegador

Status: avaliado e parcialmente implementado. O núcleo compila para
`wasm32-unknown-unknown` e o wrapper existe; falta empacotar o pacote JS.

## O que foi testado

```console
rustup target add wasm32-unknown-unknown
$env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
cargo check -p isis-report-lib --target wasm32-unknown-unknown `
  --no-default-features --features "getrandom/wasm_js,<feature>"
```

## Resultados

| Conjunto de features | wasm32-unknown-unknown |
| --- | --- |
| nenhuma | **OK** |
| `schema` (padrão) | **OK** |
| `xlsx` | **OK** |
| `email` | **OK** |
| `sign` | **OK** |
| `cli` (puxa `pdf`) | **falha**: mio/tokio net não são suportados neste alvo |

Ou seja, a superfície sem navegador (HTML, CSV, texto, XLSX, inline de CSS para
e-mail e o selo de assinatura) é compatível com wasm em tempo de compilação. O
backend de PDF é o único bloqueio duro, e ele já está atrás da feature `pdf`.

## Bloqueios e ressalvas

1. **`getrandom`**: a versão 0.3 se recusa a compilar para este alvo a menos que
   a feature `wasm_js` esteja habilitada *e* o build consumidor passe
   `--cfg getrandom_backend="wasm_js"`. Em runtime ele espera glue JavaScript
   (`crypto.getRandomValues`). A dependência do workspace precisaria da feature e
   o crate de um bloco `[target.'cfg(target_arch = "wasm32")']`.
2. **`chrono`**: `Local::now()` (`payload.rs`, o `printed_at` padrão) e
   `Utc::now()` (`signing.rs`) entram em panic neste alvo a menos que a feature
   `wasmbind` esteja habilitada (o que puxa `js-sys`/`wasm-bindgen`). Um build
   wasm precisa habilitá-la ou evitar `now()` no wasm.
3. **APIs de filesystem e tempo**: entradas por arquivo (`from_json(path)`,
   diretórios de template) compilam mas falham em runtime; só APIs em memória ou
   de reader fazem sentido. Nada no caminho sem navegador precisa de
   `std::time`.
4. **Faltava um entry point**: o crate exporta funções Rust puras. Um alvo wasm
   precisa de uma feature `wasm` (ou crate separada) com wrappers
   `wasm-bindgen` como `render_html(payload) -> String`,
   `generate_csv(payload) -> String`, `render_text(payload) -> String` e
   `generate_xlsx(payload) -> Vec<u8>`, além de uma forma de aceitar payloads
   JSON.
5. **Testes**: `wasm-bindgen-test` no Node cobre os wrappers; a suíte nativa já
   cobre a lógica.

## Recomendação

Viável para HTML, CSV, texto, XLSX, e-mail e assinatura, com um crate de wrapper
dedicado e glue JavaScript para aleatoriedade e tempo. Não valia adicionar à CI
antes de o wrapper existir; o caminho de PDF continua nativo.

## Implementado

A feature `wasm` agora entrega o wrapper em `src/wasm.rs` (compilado apenas para
`wasm32`), expondo bindings JSON-in/JSON-out:

| Nome JS | Export Rust | Saída |
| --- | --- | --- |
| `renderHtml` | `wasm::render_html` | HTML intermediário |
| `renderText` | `wasm::render_text` | texto visível, sanitizado |
| `generateCsv` | `wasm::generate_csv` | texto CSV (`delimiter`, `bom`) |
| `generateMarkdown` | `wasm::generate_markdown` | texto Markdown no estilo GitHub |
| `generateJson` | `wasm::generate_json` | documento JSON do dataset |
| `generateJsonl` | `wasm::generate_jsonl` | linhas JSON Lines |
| `generateXlsx` | `wasm::generate_xlsx` | bytes XLSX (com a feature `xlsx`) |
| `payloadSchema` | `wasm::payload_schema` | JSON Schema do payload |

Erros são lançados como exceções JS com a mensagem de erro. O crate gera um
`cdylib` válido para o alvo (77 KB em debug no primeiro build) e o job
`wasm32 check` da CI mantém a compilação e roda a suíte `wasm-bindgen-test` no
Node (`wasm-pack test --node`), que cobre os bindings de HTML/texto/CSV/
Markdown/JSON/JSONL e o schema. `playground/build.sh` (ou `wasm-pack build
--target web --features wasm`) produz o pacote JS; a página consumidora ainda
precisa dos shims JavaScript de `getrandom`/`chrono` descritos acima.
