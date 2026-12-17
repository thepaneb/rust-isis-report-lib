# Plano 0.8.0: PDF/A-4f

## Objetivo

Adicionar PDF/A-4f como alvo de conformidade aditivo: saída PDF 2.0 com arquivos embutidos, mantendo as saídas PDF/A-2b/3b e PDF/UA inalteradas.

## Status

- [x] M1 variante de conformidade, cabeçalho PDF 2.0 e identificação XMP.
- [x] M2 exigência de anexo e metadados de PDF/A-4f.
- [x] M3 validação veraPDF 4f e flag de CLI.
- [x] M4 docs e release `0.8.0`.

## Decisões

- PDF/A-4f usa cabeçalho PDF 2.0 (`%PDF-2.0`), `pdfaid:part=4`,
  `pdfaid:conformance=F` e `pdfaid:rev=2020`.
- PDF/A-4f exige pelo menos um arquivo embutido; lista de anexos vazia é
  rejeitada antes de o Chromium rodar.
- PDF/A-4f escreve metadados XMP mas omite o dicionário Info legado, como a
  ISO 19005-4 exige.
- PDF/A-4f mantém o output intent sRGB do PDF/A-2b/3b.
- PDF/A-4f não pode ser combinado com PDF/UA-1: UA1 exige cabeçalho PDF 1.7.
  PDF/UA continua disponível com PDF/A-2b/3b. PDF/UA-2 está fora do escopo.
- Anexos reusam `PdfAttachment` e a estrutura `/Names/EmbeddedFiles` e `/AF`
  existente.
- PDF/A-2b continua rejeitando anexos; PDF/A-3b não muda.

## API

`PdfAConformance` é `#[non_exhaustive]`, então a variante nova é aditiva:

```rust
pub enum PdfAConformance {
    A2b,
    A3b,
    A4f,
}
```

```rust
let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A4f)
    .with_attachment(PdfAttachment::new(
        "data.csv",
        "text/csv",
        b"a,b\n1,2\n".to_vec(),
    ));
```

CLI: `--pdf-a 4f` junto com pelo menos um `--attach`.

## No escopo

- `PdfAConformance::A4f`, `part() == 4`, `conformance() == "F"`.
- Versão PDF 2.0, `pdfaid:rev=2020`, sem dicionário Info.
- Validação da exigência de anexo e erros claros.
- CLI `--pdf-a 4f`.
- Testes unitários para versão, XMP, remoção do Info e validação de anexos.
- Validação veraPDF 4f com anexo.
- Atualizações de README, guia de migração, roadmap e changelog.

## Fora do escopo

- PDF/A-4 base ou PDF/A-4e.
- PDF/UA-2.
- PDF/A-1b, PDF/X, criptografia e OCR.
- Mudar a saída PDF/A-2b/3b ou PDF/UA.

## Critérios de aceite

- [x] PDF/A-4f com anexo passa no veraPDF `4f`.
- [x] PDF/A-4f sem anexos falha antes de renderizar.
- [x] O XMP de PDF/A-4f contém part 4, conformance F e rev 2020.
- [x] A saída PDF/A-4f tem cabeçalho PDF 2.0 e nenhum dicionário Info.
- [x] A validação e os anexos de PDF/A-2b/3b continuam passando.
- [x] PDF/A-4f + PDF/UA-1 falha com erro claro.
- [x] Cobertura acima de 90% e `pdf_backend` acima de 90%
      (92,37% total, `pdf_backend` 91,74%).
- [x] `0.8.0` publicada via Trusted Publishing com o SBOM.
