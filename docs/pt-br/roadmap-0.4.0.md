# Plano 0.4.0: PDF corporativo (metadados + PDF/UA)

## Objetivo

Deixar os PDFs gerados prontos para empresas: metadados de documento
consistentes, estrutura marcada adequada a PDF/UA, semântica HTML acessível e uma
auditoria de que as fontes estão embutidas. PDF/A é deliberadamente adiado para
uma release posterior.

## Status

- [x] M1 modelo de metadados: chaves meta `author`/`subject`/`keywords`,
  `PdfMetadata` e `PdfProfile` (PDF/UA + metadados aditivos).
- [x] M2 estrutura PDF/UA: pós-processamento Info/XMP, entradas de catálogo e
  semântica HTML acessível.
- [x] M3 fontes, validação e CLI: auditoria de fontes embutidas, teste opcional
  com veraPDF e flags `--pdf-ua`/metadados.
- [x] M4 release: `0.4.0` publicada com o SBOM.

## No escopo

- Metadados do documento: título, autor, assunto, palavras-chave, criador,
  produtor, idioma, datas de criação/modificação.
- Estrutura PDF/UA: PDF marcado, `/Lang`, `/MarkInfo`, `/ViewerPreferences`
  (`DisplayDocTitle`), metadados XMP e outline quando habilitado.
- Semântica HTML acessível usada pelo Chromium: `<title>` do título do
  relatório, legendas de tabela, cabeçalhos `scope="col"`, alt text de imagens e
  `lang`/`dir`.
- Auditoria de embedding de fontes dos templates padrão.
- `PdfProfile` (PDF/UA + metadados) e override opcional de `PdfMetadata`.
- Chaves meta opcionais `author`/`subject`/`keywords` e helpers no
  `ReportBuilder`.
- Flags de CLI para PDF/UA e overrides de metadados.
- Validação opcional com veraPDF quando a ferramenta está instalada localmente.

## Fora do escopo

- PDF/A (1b/2b/3b), output intents ICC, pós-processamento com Ghostscript.
- OCR, criptografia, anexos e licenciamento/empacotamento de fontes.
- Reescrever o backend Chromium ou adicionar outra engine de PDF.

## Esboço de API

```rust
pub struct PdfMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub language: Option<String>,
}

pub struct PdfProfile {
    pub pdf_ua: bool,
    pub metadata: Option<PdfMetadata>,
}

impl PdfProfile {
    pub fn new() -> Self;
    pub fn with_pdf_ua(self, pdf_ua: bool) -> Self;
    pub fn with_metadata(self, metadata: PdfMetadata) -> Self;
}

impl ReportBuilder {
    pub fn author(self, author: impl Into<String>) -> Self;
    pub fn subject(self, subject: impl Into<String>) -> Self;
    pub fn keywords(self, keywords: impl Into<String>) -> Self;
}

impl Report {
    pub fn export_pdf_with_profile(
        &self,
        render: &RenderOptions,
        options: &PdfOptions,
        profile: &PdfProfile,
    ) -> Result<Vec<u8>>;
    pub async fn export_pdf_with_profile_async(
        &self,
        render: &RenderOptions,
        options: &PdfOptions,
        profile: &PdfProfile,
    ) -> Result<Vec<u8>>;
}

pub struct PdfFontAudit {
    pub fonts: Vec<PdfFontInfo>,
}

pub struct PdfFontInfo {
    pub name: String,
    pub subtype: Option<String>,
    pub embedded: bool,
    pub font_file: Option<String>,
}

pub fn audit_pdf_fonts(pdf: &[u8]) -> Result<PdfFontAudit, PdfError>;
```

`PdfMetadata` substitui valores derivados de `meta`; campos ausentes caem para
os metadados do payload. `pdf_ua = true` implica saída marcada e escreve o
marcador XMP de PDF/UA, mas não alega certificação por si só. Chamadas simples
de `export_pdf`/`generate_pdf` resolvem um perfil padrão, então os metadados do
payload são aplicados automaticamente.

## Marcos

### M1: Modelo de metadados

- Adicionar `author`, `subject` e `keywords` às chaves meta aceitas e à validação
  do payload.
- Adicionar `PdfMetadata` e `PdfProfile { pdf_ua, metadata }` com `Default`.
- Adicionar helpers no `ReportBuilder` e setters encadeáveis em `Meta`.
- Testes: schema/validação, defaults, overrides e serialização.

### M2: Estrutura PDF/UA

- Manter o `generate_tagged_pdf` e o outline do Chromium.
- Pós-processar com `lopdf` (promovê-lo de dev-dependency a dependência
  opcional habilitada por `pdf`):
  - Definir o dicionário Info e os metadados XMP.
  - Definir `/Lang`, `/MarkInfo`, `/ViewerPreferences` e `/Metadata`,
    preservando ditos de catálogo existentes.
  - Adicionar XMP de PDF/UA (`pdfuaid:part`) só quando `pdf_ua` está habilitado.
- Corrigir a semântica HTML no modo PDF/UA: `<title>`, `<caption>` de tabela,
  `th scope`, alt de imagem e `lang`/`dir` do documento. O HTML padrão mantém a
  marcação compatível com o Python.
- Expor o perfil por `Report::export_pdf_with_profile*` e
  `ReportService::generate_pdf*_with_profile*`.
- Testes: abrir o PDF gerado e verificar estrutura e chaves de metadados,
  incluindo um render real com Chromium.

### M3: Fontes, validação e CLI

- Auditar embedding de fontes com `lopdf` (`FontFile2`/`FontFile3`) via
  `audit_pdf_fonts`; documentar o requisito de data-URI para fontes
  customizadas.
- Adicionar teste ignorado com veraPDF que roda quando `VERAPDF` aponta para um
  binário; imprimir instruções quando indisponível.
- CLI: `--pdf-ua`, `--author`, `--subject`, `--keywords`, com guarda de
  PDF-only e cobertura e2e.
- Docs: README, guia de migração, seção de PDF e notas da release.

### M4: Release

- Rodar todos os testes, clippy, docs, pacote, semver contra `0.3.0`, cobertura e
  budgets de performance.
- Publicar `0.4.0` via Trusted Publishing com o SBOM.

## Critérios de aceite

- [x] PDFs carregam título/autor/assunto/palavras-chave/idioma e metadados XMP.
- [x] `pdf_ua = true` produz saída marcada com `/Lang`, `/MarkInfo` e
  `/ViewerPreferences`, e um marcador XMP de PDF/UA.
- [x] Tabelas PDF/UA têm legendas e `scope="col"`; imagens têm alt text.
- [x] PDFs de template padrão embutem suas fontes (`FontFile2`/`FontFile3`);
  `audit_pdf_fonts` reporta arquivos faltando.
- [ ] A validação com veraPDF está documentada e passa quando a ferramenta está
  disponível (teste ignorado pronto; rodar com `VERAPDF` definido).
- [x] Flags de metadados/PDF-UA da CLI são cobertas por testes e2e.
- [x] Cobertura acima de 90%, docs sem avisos e checks de semver passando
  (92,44% de cobertura de linhas).
- [x] `0.4.0` publicada via Trusted Publishing com o SBOM.

## Riscos

- **Limites de marcação do Chromium:** a saída marcada do Chromium é um bom
  ponto de partida, mas não uma garantia completa de PDF/UA; checagens internas
  de estrutura mais o veraPDF opcional são o gate honesto.
- **Mutações com lopdf:** editar um PDF do Chromium deve preservar conteúdo de
  página, assinaturas e criptografia; manter o pós-processamento aditivo e
  testado.
- **Disponibilidade de fontes:** a CI pode não ter fontes customizadas; usar os
  templates padrão nos testes de embedding e documentar fontes data-URI.
- **Drift de metadados:** meta do payload e overrides de `PdfMetadata` precisam
  de uma regra única de precedência e testes.
- **Alegações de PDF/UA:** não rotular a saída como "certified" sem validação
  externa.
