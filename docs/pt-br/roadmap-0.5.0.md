# Plano 0.5.0: saída de arquivamento PDF/A

## Objetivo

Adicionar os alvos PDF/A-2b e PDF/A-3b ao pipeline de PDF corporativo, reusando
metadados, marcação, auditoria de fontes e CLI entregues no `0.4.0`.

## Status

- [x] M1 modelo de perfil, output intent ICC e XMP de PDF/A.
- [x] M2 validação estrutural e cobertura opcional com veraPDF.
- [x] M3 CLI, docs e testes e2e.
- [x] M4 release: `0.5.0` publicada com o SBOM.

## Decisões

- Alvos: **PDF/A-2b e PDF/A-3b**. PDF/A-1b, PDF/A-4 e PDF/X continuam fora.
- ICC: embutir o perfil `sRGB2014.icc`, cuja licença permite cópia, distribuição
  e embedding. Manter intactos os campos de copyright/identificação.
- veraPDF: manter como teste local/ignorado de validação, não como job
  obrigatório da CI.
- O suporte a PDF/A-3b não adiciona API de anexos nesta release; arquivos
  embutidos ficam fora do escopo.
- PDF/A e PDF/UA podem ser combinados. O pacote XMP carrega os marcadores
  `pdfaid` e `pdfuaid` quando os dois perfis estão habilitados.

## No escopo

- `PdfAConformance` (`A2b`, `A3b`) e `PdfProfile.pdf_a`.
- Um output intent ICC sRGB embutido (`/OutputIntents`, `/GTS_PDFA1`).
- XMP de PDF/A (`pdfaid:part`, `pdfaid:conformance`) e versão de PDF 1.7.
- Metadados Info/XMP consistentes, fontes embutidas e sem criptografia.
- `PdfProfile::with_pdf_a` e CLI `--pdf-a <2b|3b>`.
- Teste opcional com veraPDF para PDF/A-2b/3b; instruções claras de skip.
- Docs do perfil, licenciamento do asset ICC e fluxo de validação.

## Fora do escopo

- PDF/A-1b (restrições de transparência do PDF 1.4), PDF/A-4 e PDF/X.
- Geração de perfil ICC ou output intents fornecidos pelo usuário.
- Anexos/arquivos embutidos, criptografia, OCR e pós-processamento com
  Ghostscript.
- Job obrigatório de veraPDF na CI.

## Esboço de API

```rust
pub enum PdfAConformance {
    A2b,
    A3b,
}

pub struct PdfProfile {
    pub pdf_ua: bool,
    pub pdf_a: Option<PdfAConformance>,
    pub metadata: Option<PdfMetadata>,
}

impl PdfProfile {
    pub fn with_pdf_a(self, pdf_a: PdfAConformance) -> Self;
}
```

Os métodos existentes `Report::export_pdf_with_profile*` e
`ReportService::generate_pdf*_with_profile*` carregam o perfil novo sem mudar
`PdfOptions`.

## Marcos

### M1: Modelo de perfil e metadados PDF/A

- Adicionar `PdfAConformance`, `PdfProfile.pdf_a` e `with_pdf_a`.
- Adicionar o asset `sRGB2014.icc` com aviso de atribuição/licença.
- Definir a versão do PDF como 1.7 e adicionar o output intent e o stream ICC.
- Escrever XMP `pdfaid:part`/`pdfaid:conformance` e manter Info/XMP em sincronia.
- Testes: serialização, conteúdo do XMP, output intent no catálogo e versão do
  PDF.

### M2: Validação estrutural

- Checar requisitos de PDF/A-2b/3b que afetam o pipeline: fontes embutidas,
  metadados, ausência de criptografia e output intent.
- Adicionar testes ignorados com veraPDF para `--flavour 2b` e `--flavour 3b`;
  imprimir instruções quando `VERAPDF` não estiver disponível.
- Exercitar PDF/A e PDF/UA juntos e verificar os dois marcadores XMP.
- Validado com veraPDF 1.30.4 (Docker) para PDF/A-2b e PDF/A-3b.

### M3: CLI e docs

- CLI: `--pdf-a <2b|3b>` com a mesma guarda de PDF-only do `--pdf-ua`.
- e2e: gerar um PDF/A pelo binário, abrir a saída e verificar output intent,
  XMP e fontes.
- Docs: README, guia de migração, seção de PDF/A, atribuição do ICC e notas da
  release.

### M4: Release

- Rodar testes, clippy, docs, pacote, semver, cobertura e budgets de performance.
- Publicar `0.5.0` via Trusted Publishing com o SBOM.

## Critérios de aceite

- [x] `PdfProfile::with_pdf_a(A2b/A3b)` produz o marcador PDF/A-2b/3b e um output
  intent sRGB.
- [x] Metadados Info e XMP consistentes; todas as fontes continuam embutidas.
- [x] PDF/A e PDF/UA podem ser habilitados juntos sem XMP conflitante.
- [x] A validação com veraPDF está documentada e passa quando a ferramenta está
  disponível (validado com veraPDF 1.30.4).
- [x] CLI `--pdf-a` coberta por teste e2e.
- [x] Cobertura acima de 90%, docs sem avisos e checks de semver passando (92,31%
  de cobertura de linhas).
- [x] `0.5.0` publicada via Trusted Publishing com o SBOM.

## Riscos

- **Diferenças da saída do Chromium:** PDF/A-2b permite transparência, mas
  algumas construções do Chromium ainda podem precisar de pós-processamento; o
  veraPDF é o gate honesto.
- **Licença do ICC:** manter o `sRGB2014.icc` original inalterado e preservar
  seus campos de copyright/identificação.
- **Drift de XMP:** metadados de PDF/A e Info devem sair de um único valor
  resolvido de `PdfMetadata`.
- **Expectativas de PDF/A-3b:** sem API de anexos, o 3b é um marcador de
  conformidade, não uma feature de arquivos embutidos.
