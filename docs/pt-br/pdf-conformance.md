# Matriz de conformidade PDF

O crate emite todas as variantes de PDF/A aceitas pelo veraPDF, além de
PDF/UA-1 e PDF/UA-2. Esta página lista o que cada perfil garante e quais
combinações são aceitas.

## Perfis

| Perfil | Valor | Observações |
| --- | --- | --- |
| PDF/A-1a | `PdfAConformance::A1a` | PDF 1.4, estrutura marcada, Unicode, streams CIDSet |
| PDF/A-1b | `PdfAConformance::A1b` | PDF 1.4, preservação visual, streams CIDSet |
| PDF/A-2a | `PdfAConformance::A2a` | PDF 1.7, marcado e acessível |
| PDF/A-2b | `PdfAConformance::A2b` | PDF 1.7, básico |
| PDF/A-2u | `PdfAConformance::A2u` | PDF 1.7, mapeamento Unicode |
| PDF/A-3a | `PdfAConformance::A3a` | PDF/A-2a com arquivos embutidos |
| PDF/A-3b | `PdfAConformance::A3b` | PDF/A-2b com arquivos embutidos |
| PDF/A-3u | `PdfAConformance::A3u` | PDF/A-2u com arquivos embutidos |
| PDF/A-4 | `PdfAConformance::A4` | PDF 2.0, base |
| PDF/A-4e | `PdfAConformance::A4e` | PDF 2.0, engenharia (`pdfaid:conformance=E`) |
| PDF/A-4f | `PdfAConformance::A4f` | PDF 2.0, exige arquivos embutidos (`F`) |
| PDF/UA-1 | `PdfProfile::with_pdf_ua(true)` | Acessibilidade em PDF 1.7 (`pdfuaid:part=1`) |
| PDF/UA-2 | `PdfProfile::with_pdf_ua2(true)` | Acessibilidade em PDF 2.0 (`part=2`, `rev=2024`) |

Perfis nível A forçam saída marcada e marcação de artefatos mesmo sem PDF/UA, e
renderizam o HTML acessível. O nível U depende apenas dos mapeamentos ToUnicode
das fontes, que o Chromium já embute.

## Combinações

| Combinação | Aceita |
| --- | --- |
| PDF/A-1a/1b + PDF/UA | Não: PDF/A-1 é 1.4 e PDF/UA-1 exige 1.7 |
| PDF/A-2a/2b/2u/3a/3b/3u + PDF/UA-1 | Sim |
| PDF/A-2a/2b/2u/3a/3b/3u + PDF/UA-2 | Não: PDF/UA-2 exige 2.0 |
| PDF/A-4 + PDF/UA-1 | Não: PDF/UA-1 exige 1.7 |
| PDF/A-4 + PDF/UA-2 | Sim |
| Qualquer PDF/A ou PDF/UA + criptografia | Não |
| PDF/A-3a/3b/3u/4e/4f + anexos | Sim |
| PDF/A-1a/1b/2a/2b/2u/4 + anexos | Não |
| PDF/A-4f sem anexo | Não |

Criptografia existe apenas para PDFs comuns (AES-256, senhas de usuário/proprietário
e permissões).

## Factur-X / ZUGFeRD

`PdfProfile::with_factur_x(FacturX::new(xml))` (ou
`isis-report generate report.json -o invoice.pdf --factur-x invoice.xml`)
produz um PDF híbrido Factur-X: seleciona PDF/A-3b, embute o XML CII como
`factur-x.xml` com a relação `/Data` e declara a nota fiscal no schema de
extensão XMP (`fx:DocumentType`, `fx:DocumentFileName`, `fx:Version`,
`fx:ConformanceLevel`). O nível padrão é EN16931 e pode ser alterado com
`--factur-x-level minimum|basic-wl|basic|en16931|extended`.

O XML precisa corresponder ao nível declarado; o crate não o valida contra o
schema Factur-X. O veraPDF aceita a saída como PDF/A-3b.

## Exemplos de CLI

```console
isis-report generate report.json -o report.pdf --pdf-a 1a
isis-report generate report.json -o report.pdf --pdf-a 2u
isis-report generate report.json -o report.pdf --pdf-a 3u --attach data.csv
isis-report generate report.json -o report.pdf --pdf-a 4e --pdf-ua-2
isis-report generate report.json -o report.pdf --pdf-ua-2
```

## Validação

O veraPDF é o oráculo. Ele continua opcional e local; os testes ignorados rodam
quando `VERAPDF` aponta para o executável, ou via Docker com o exemplo
`verapdf_docker`:

```console
cargo build -p isis-report-lib --features pdf --example verapdf_docker
VERAPDF=target/debug/examples/verapdf_docker cargo test -p isis-report-lib --features pdf \
  verapdf_ -- --ignored --test-threads=1
```

Os testes cobrem PDF/A (`1a`, `1b`, `2a`, `2b`, `2u`, `3a`, `3b`, `3u`, `4`,
`4e`, `4f`), PDF/UA-1, PDF/UA-2 (simples, board pack, um corpus de cinco
documentos e um corpus de borda com tabelas de células mescladas, listas
aninhadas, legendas e links internos) e o caminho nível A `2a`/`3a` pelo
`Report`. Um teste separado de Chromium verifica que links do sumário e outlines
gerados apontam para elementos de estrutura.

## Limites

- PDF/A-1 rejeita transparência de antemão: alfa, modos de mesclagem, máscaras
  suaves e grupos de transparência (por exemplo marca d'água ou opacidade CSS)
  e imagens JPEG 2000 retornam um erro acionável em vez de um arquivo inválido.
  Use PDF/A-2 ou posterior para esses documentos.
- PDF/A é sobre o arquivo, não sobre o HTML. Um template customizado que gera
  marcação malformada pode falhar um perfil nível A mesmo que os padrões da
  biblioteca passem.
- PDF/UA não é uma certificação; é uma afirmação que o veraPDF consegue
  validar.
