# Atualizando de 0.9 para 1.0

`1.0.0` é a primeira release estável. Ela introduz o contrato de API pública
descrito em [stability.md](stability.md) e uma mudança mecânica que quebra,
entregue no `0.10.0`: structs e enums públicos de opção são
`#[non_exhaustive]`.

Não há mudanças de comportamento. Payloads, templates e invocações da CLI
existentes continuam funcionando.

## A única mudança que quebra: `#[non_exhaustive]`

Código externo não pode mais construir um struct não exaustivo com literal de
struct, e precisa adicionar um braço curinga ao fazer `match` em um enum não
exaustivo.

### Literais de struct

Antes:

```rust
use isis_report_lib::{Margins, PdfOptions};

let options = PdfOptions {
    landscape: true,
    margin: Margins { top: "0.5in".into(), ..Default::default() },
    ..PdfOptions::default()
};
```

Depois:

```rust
use isis_report_lib::{Margins, PdfOptions};

let options = PdfOptions::default()
    .with_landscape(true)
    .with_margin(Margins::default().with_top("0.5in"));
```

O mesmo vale para `RenderOptions`, `CsvOptions`, `XlsxOptions`, `TextOptions`,
`ReadOptions`, `Limits`, `PdfMetadata`, `PdfProfile`, `PdfEncryption`,
`PdfPermissions`, `PdfAttachment`, `ReportService` e os demais tipos de
configuração listados em [stability.md](stability.md).

Novos builders foram adicionados para deixar a migração mecânica:

- `PdfOptions::with_*` para cada opção (`with_format`, `with_landscape`,
  `with_margin`, `with_page_ranges`, `with_outline`, `with_tagged`,
  `with_allowed_hosts`, `with_debug_dir`, entre outros).
- `Margins::with_top`, `with_bottom`, `with_left`, `with_right` e
  `Margins::all`.
- `Limits::with_max_rows` e `with_max_bytes`.
- `SummaryRow::new`, `Footnote::new`/`with_mark`, `ColorScale::new`.

Se um tipo não tem builder para um campo, mute um valor padrão:

```rust
let mut options = isis_report_lib::PdfOptions::default();
options.prefer_css_page_size = true;
```

### Matches de enum

Antes:

```rust
match format {
    PageFormat::A4 => "a4",
    PageFormat::Letter => "letter",
    PageFormat::Custom { .. } => "custom",
}
```

Depois:

```rust
match format {
    PageFormat::A4 => "a4",
    PageFormat::Letter => "letter",
    PageFormat::Custom { .. } => "custom",
    _ => "other",
}
```

Isso vale para `PageFormat`, `PdfAConformance`, `PdfAttachmentRelationship`,
`PdfBackend`, `SignatureAlg`, `KeyMaterial`, `Error`, `PdfError` e os enums da
CLI.

### Structs de saída

`SignatureInfo`, `PdfFontInfo`, `PdfFontAudit`, `PdfPoolStats`,
`PdfAttachmentInfo`, `PreparedReport`, `Table`, `Column`, `SummaryRow`,
`Crosstab`, `Footnote`, `ColorScale`, `CellStyle` e `Watermark` também são não
exaustivos. Leia os campos como antes; só a construção e a desestruturação
exaustiva são afetadas. Use os construtores (`Table::new`, `Column::new`,
`SummaryRow::new`, `Footnote::new`, `ColorScale::new`) ou as funções que os
devolvem.

## Checklist

1. Troque literais de struct externos por `Default` mais builders ou mutação
   de campo.
2. Adicione `_ => ...` aos matches dos enums públicos.
3. Rode `cargo semver-checks` ou um build completo para pegar qualquer literal
   restante.
4. Revise [stability.md](stability.md) para o comportamento garantido entre
   minors.
5. Mantenha a MSRV em Rust 1.89 ou mais novo.

## O que não mudou

- Formatos de payload, semântica de layout, exportações, locales e validação.
- As flags e comandos da CLI.
- Comportamento de PDF/A, PDF/UA, criptografia e anexos.
- As variantes de erro e seu significado; só o match exaustivo mudou.

Se faltar um passo de migração neste guia, abra uma issue com o código que não
compila.
