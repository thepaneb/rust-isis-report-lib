# Plano para 2.0: superfície curada e erros tipados

O contrato 1.x congela a API: nada público pode desaparecer antes de um release major. Esta página é o plano para esse release major e para os passos preparatórios, sem quebra, que podem sair antes na 1.x.

## Objetivos

- A raiz do crate passa a ser o único contrato curado; caminhos de módulo deixam de ser API pública.
- As variantes de `Error` carregam payloads estruturados em vez de só strings.
- Nenhuma mudança de comportamento documentado: os mesmos payloads produzem a mesma saída.

## Onde estamos

`parity/public-api.txt` registra **537 itens públicos** (a CI falha quando muda). Por módulo:

| Módulo | Itens | Módulo | Itens |
| --- | ---: | --- | ---: |
| `pdf` | 91 | `service` | 20 |
| `payload` | 54 | `layout` | 19 |
| re-exports da raiz (`lib`) | 47 | `pdf_backend` | 14 |
| `report` | 40 | `signing` | 13 |
| `formatting` | 35 | `options` | 12 |
| `inputs` | 30 | `error` | 11 |
| `value` | 23 | `export` | 9 |
| `api` | 22 | `pdf_attachments` | 8 |
| `pyops` | 22 | `media`, `charts`, `rendering` | 7 cada |
| `cli` | 21 | `text`, `wasm`, `crosstab` | 5 cada |
| | | `toon` 4, `logging` 3, `pades` 3 | |

A maioria desses itens também é re-exportada pela raiz do crate: os caminhos de módulo são uma segunda porta não curada para a mesma API.

## Parte 1: esconder a superfície não curada

### Camadas

1. **Caminhos de módulo que duplicam os re-exports da raiz** (`pdf`, `formatting`, `payload`, `value`, `options`, ...): manter os tipos, parar de exportar os módulos.
2. **Helpers internos documentados em lugar nenhum do livro** (`pyops` 22, `service` 20, `layout` 19, `export` 9, internos de `media`/`rendering`): esconder.
3. **Continuam públicos:** os re-exports da raiz, os adaptadores de `inputs`, `signing`, `pades`, os tipos de CLI que o binário precisa e os bindings `wasm`/`python`.

### Processo (preparação na 1.x, execução no 2.0)

1. **Na 1.x (sem quebra):** marcar cada item não curado com
   `#[doc(hidden)]` e
   `#[deprecated(since = "x.y.z", note = "use the crate root; this path is hidden in 2.0")]`.
   A página de suporte já promete um minor de depreciação antes da remoção.
   Um achado: `#[deprecated]` em um módulo que o próprio crate usa gera 117
   warnings dentro do crate (`clippy -D warnings` falha), e `#[doc(hidden)]`
   falha no `cargo semver-checks` (itens escondidos somem do rustdoc JSON e
   parecem removidos). Nenhum dos dois atributos pode entrar na 1.x: o
   esconderijo, as notas de depreciação e a troca para `pub(crate)` acontecem
   juntos no branch 2.0.
2. **No 2.0 (com quebra):** trocar os módulos para `pub(crate) mod` e remover os
   itens depreciados, depois atualizar `parity/public-api.txt` e a linha de base
   do semver.
3. Atualizar todo o livro, exemplos e o guia de migração do Python para usar os
   caminhos da raiz.

### Riscos

- Alguns usuários importam caminhos de módulo; a janela de depreciação é a mitigação.
- O crate fachada `isis-report-pdf` re-exporta `pdf_backend::*`; ele deve ser atualizado junto com a mudança (é `publish = false`).

## Parte 2: payloads de erro tipados

### Onde estamos

`Error` é `#[non_exhaustive]` e hoje mistura:

- variantes de string: `Payload(String)`, `Layout(String)`, `Option(String)`,
  `Template(String)`, `Pdf(String)`, `Signature(String)`, `Message(String)`;
- variantes tipadas: `FeatureDisabled(&'static str)`,
  `TemplateDirNotFound(PathBuf)`, `Io`, `Json`, `Csv`, `Xlsx`, `Arrow`,
  `Polars`, `DuckDb`, `Sqlite`;
- `ErrorKind` para classificação grossa e `source()` para as causas dos adaptadores.

### Proposta

Manter os nomes das variantes e dar às de string um tipo interno estruturado:

```rust
/// Uma falha de validação com o campo a que se refere, quando conhecido.
#[non_exhaustive]
pub struct Detail {
    /// Mensagem legível (o texto atual).
    pub message: String,
    /// Campo do payload ou nome da opção, quando conhecido.
    pub field: Option<String>,
}

pub enum Error {
    Payload(Detail),
    Layout(Detail),
    Option(Detail),
    // ... o mesmo para Template, Pdf e Signature
}
```

- `Display` mantém o texto atual, então as mensagens não mudam.
- Os construtores continuam estáveis: `Error::payload(msg)` cria
  `Detail { message, field: None }`; um novo `Error::payload_field(field, msg)`
  registra o campo.
- Código que faz matching continua compilando (`Error::Payload(inner)`), mas
  `inner` não é mais `String` - essa é a parte que quebra.

### Processo (preparação na 1.x, execução no 2.0)

1. **Na 1.x:** adicionar os construtores `*_field` e migrar os call sites que
   conhecem o campo (validação de payload, layout). Nenhuma mudança de tipo.
2. **No 2.0:** trocar os payloads das variantes por `Detail`, manter os
   construtores e atualizar o `ErrorKind` (inalterado) e os docs.

## Checklist de release do 2.0

- [ ] Toda depreciação da 1.x saiu por pelo menos um minor.
- [ ] `parity/public-api.txt` revisado linha a linha e os itens removidos
      listados no changelog.
- [ ] `cargo semver-checks` roda contra o último release 1.x e as quebras são
      intencionais.
- [ ] O livro (inglês e PT-BR) usa apenas caminhos curados.
- [ ] Os exemplos de formatação e de matching de erro nos docs foram atualizados.

## Status (branch 2.0)

- [x] Parte 1: 20 módulos são `pub(crate)`; os módulos públicos são `cli`,
      `inputs`, `pades`, `pdf_backend`, `signing`, `wasm` e `python`. Os helpers
      úteis foram para os re-exports da raiz.
- [x] Parte 2: `Detail { message, field }` e os construtores `*_field`, com
      migrações em formatting, service, media, payload, layout, rendering,
      export, inputs, toon, api, charts e signing.
- [x] `docs/upgrade-2.0.md` e a seção `[2.0.0]` do changelog.
- [x] Todos os call sites de produção e exemplos usam os construtores
      `*_field`; apenas os testes de construtores legados em `error.rs` chamam
      `Error::payload`, `Error::option` etc. diretamente, e o PR roda a CI
      completa.
