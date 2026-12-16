# Estabilidade da API

Esta página define o que o `isis-report-lib` promete entre releases. É o
contrato por trás da [política de suporte](../support.md) e do
[guia de atualização para 1.0](../upgrade-1.0.md).

## O que conta como API pública

A API pública é tudo o que é alcançável a partir da raiz do crate e de módulos
`pub`: funções, tipos, traits, constantes, métodos, flags de feature e o
comportamento documentado da CLI. Itens marcados `#[doc(hidden)]` não são API
pública.

O seguinte **não** faz parte do contrato estável, mesmo quando é observável:

- Marcação HTML e CSS, nomes de classe e internos de template.
- O layout de bytes de PDFs, planilhas XLSX e CSVs gerados além do que o
  formato exige.
- Texto de mensagens de erro, mensagens de log e ajuda da CLI.
- Artefatos de depuração (`report.html`, `report.png`, `trace.json`).
- Números de benchmark e características de desempenho.
- As versões exatas de dependências transitivas.

Comportamento documentado (formatação por locale, tratamento de valores
ausentes, enforcement de quotas, validação fail-closed) faz parte do contrato e
é coberto por testes.

## Superfície curada

Os re-exports da raiz do crate são a superfície curada: estão documentados
neste livro e são usados pelos exemplos. Todo o resto alcançável por um módulo
`pub` segue as mesmas regras 1.x (sem remoção dentro da 1.x), mas não é curado:
é revisado no próximo major e pode ser escondido ou movido.

`parity/public-api.txt` registra cada item público do crate, e a CI falha
quando a superfície muda. Adicionar um item `pub` ou um `pub use` é, portanto,
uma decisão deliberada: regenere o snapshot com
`python parity/public_api.py` mantendo a lista curada em mente.

## Versionamento

- **Patch** (`x.y.Z`): correções de bug e segurança; sem API nova e sem
  mudanças de comportamento, exceto quando o comportamento anterior era bug.
- **Minor** (`x.Y.z`): API aditiva, features novas, flags novas, aumento de
  MSRV. Código existente continua compilando.
- **Major** (`X.y.z`): mudanças que quebram, incluindo remoções e mudanças de
  comportamento documentado.

Antes de `1.0`, releases minor podiam quebrar; `0.10.0` foi o release candidate
e `1.0.0` congelou o contrato. A partir de `1.0.0` valem as regras acima. A
única quebra planejada foi a varredura de `#[non_exhaustive]` descrita abaixo.

## `#[non_exhaustive]`

Structs de configuração e enums públicos são marcados `#[non_exhaustive]`.
Isso permite adicionar campos ou variantes em uma release minor sem quebrar
código downstream. Muda como código externo constrói e faz `match` nesses
tipos:

```rust
use isis_report_lib::{Margins, PdfOptions};

// Antes: literal de struct com sintaxe de atualização funcional.
// let options = PdfOptions { landscape: true, ..Default::default() };

// Depois: comece do default e use builders ou mutação de campo.
let options = PdfOptions::default()
    .with_landscape(true)
    .with_margin(Margins::default().with_top("0.5in"));
```

```rust
match format {
    PageFormat::A4 => { /* ... */ }
    // Um enum não exaustivo exige um braço curinga.
    _ => { /* ... */ }
}
```

O atributo é aplicado a:

- Opções e configuração: `RenderOptions`, `CsvOptions`, `XlsxOptions`,
  `TextOptions`, `ReadOptions`, `Limits`, `PdfOptions`, `PdfMetadata`,
  `PdfProfile`, `PdfEncryption`, `PdfPermissions`, `PdfAttachment`, `Margins`,
  `ReportService`.
- Modelos de entrada/saída: `Payload`, `PreparedReport`, `Table`, `Column`,
  `SummaryRow`, `Crosstab`, `SignatureInfo`, `PdfFontInfo`, `PdfFontAudit`,
  `PdfPoolStats`, `PdfAttachmentInfo`, `Footnote`, `FootnoteState`,
  `ColorScale`, `CellStyle`, `Watermark`.
- Enums: `PageFormat`, `PdfAConformance`, `PdfAttachmentRelationship`,
  `PdfBackend`, `SignatureAlg`, `KeyMaterial`, `Error`, `PdfError`.
- Tipos da CLI: `Cli`, `Command`, `InputFormat`, `OutputFormat`, `KeyKind`,
  `AlgArg`, `GenerateArgs`, `PdfCliOptions`, `ParsedCli`, `AttachmentsCli`,
  `AttachmentsCommand`, `AttachmentsListArgs`, `AttachmentsExtractArgs`,
  `RenderArgs`.

Tipos com campos privados (`Report`, `ReportBuilder`, `Meta`) já são fechados e
não recebem a anotação. `Value` espelha o modelo de dados JSON e é
intencionalmente exaustivo; `ToonParser` é um unit struct.

## Flags de feature

Features são aditivas. Uma feature pode ser adicionada em release minor;
remover ou renomear é uma mudança que quebra. Habilitar uma feature não pode
mudar o comportamento de código que não a usa. A feature `cli` é um pacote de
conveniência: habilita `pdf`, `xlsx`, `email`, `sign` e `schema`.

A matriz de features é construída na CI com `--no-default-features`, cada
feature isolada e `--all-features`.

## MSRV

Rust 1.89 é a MSRV da linha `1.x`. Ela pode subir em release minor e é
anunciada no changelog. Releases patch mantêm a MSRV atual.

## Depreciação

Um item depreciado continua funcionando por pelo menos uma release minor e
traz um substituto na sua nota `#[deprecated]`. A remoção é reservada para um
release major. Correções de segurança que não cabem sem quebra são destacadas
no advisory.

## Se algo quebrar inesperadamente

Se uma release minor quebra código que só usa API pública documentada, isso é
um bug da release, não do seu código. Abra uma issue com a versão, o conjunto
de features e uma reprodução mínima; a correção sai como patch quando possível.
