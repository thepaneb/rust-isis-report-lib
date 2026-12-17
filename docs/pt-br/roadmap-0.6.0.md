# Plano 0.6.0: anexos de PDF (PDF/A-3b)

## Objetivo

Completar o alvo PDF/A-3b com arquivos embutidos e expor anexos também para PDFs
regulares, sem mudar `PdfOptions`.

## Status

- [x] M1 modelo de anexo, validação e estrutura de PDF.
- [x] M2 validação PDF/A-3b com veraPDF.
- [x] M3 CLI `--attach`, docs e testes e2e.
- [x] M4 release: `0.6.0` publicada com o SBOM.

## Decisões

- Anexos ficam em `PdfProfile.attachments` e são adicionados com
  `with_attachment`.
- Anexos são aceitos em PDFs regulares e PDF/A-3b. PDF/A-2b rejeita anexos com
  erro claro.
- Sintaxe da CLI: `--attach <path>`, repetível. O nome do anexo é o basename do
  arquivo; o MIME é inferido pela extensão com `application/octet-stream` como
  fallback.
- O `AFRelationship` do PDF/A-3b é `/Unspecified` por padrão e pode ser
  sobrescrito pela API.
- Criptografia, OCR e extração de arquivos embutidos continuam fora do escopo.

## No escopo

- `PdfAttachment` (`name`, `description`, `mime_type`, `data`, `relationship`).
- Serde em base64 para os bytes do anexo.
- Streams `/Names/EmbeddedFiles`, `/AF`, `/Filespec` e `/EmbeddedFile` no
  catálogo.
- Validação: nomes vazios, nomes duplicados e incompatibilidade com PDF/A-2b.
- CLI `--attach` com caminhos repetíveis e inferência de MIME.
- Validação veraPDF de PDF/A-3b com anexo.
- Docs, changelog e notas da release.

## Fora do escopo

- Criptografia e permissões.
- Anexos em PDF/A-2b ou PDF/A-1b.
- Extrair, listar ou atualizar arquivos embutidos existentes.
- OCR, PDF/A-4, PDF/X e pós-processamento com Ghostscript.

## Esboço de API

```rust
pub enum PdfAttachmentRelationship {
    Unspecified,
    Data,
    Source,
    Alternative,
    Supplement,
    EncryptedPayload,
    FormData,
    Schema,
}

pub struct PdfAttachment {
    pub name: String,
    pub description: Option<String>,
    pub mime_type: String,
    pub data: Vec<u8>,
    pub relationship: PdfAttachmentRelationship,
}

impl PdfAttachment {
    pub fn new(name: impl Into<String>, mime_type: impl Into<String>, data: impl Into<Vec<u8>>) -> Self;
    pub fn with_description(self, description: impl Into<String>) -> Self;
    pub fn with_relationship(self, relationship: PdfAttachmentRelationship) -> Self;
}

pub struct PdfProfile {
    pub attachments: Vec<PdfAttachment>,
    // campos existentes...
}

impl PdfProfile {
    pub fn with_attachment(self, attachment: PdfAttachment) -> Self;
    pub fn with_attachments(self, attachments: impl IntoIterator<Item = PdfAttachment>) -> Self;
}
```

O renderizador de baixo nível recebe uma função aditiva nova:

```rust
pub async fn render_html_to_pdf_with_metadata_and_attachments(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
) -> Result<Vec<u8>, PdfError>;
```

As funções existentes delegam com uma fatia vazia de anexos.

## Marcos

### M1: Modelo e estrutura de PDF

- Adicionar `PdfAttachment`, `PdfAttachmentRelationship`, serde e builders.
- Adicionar `PdfProfile.attachments`, `with_attachment` e `with_attachments`.
- Validar nomes, MIME types e compatibilidade com PDF/A-2b.
- Escrever `/Names/EmbeddedFiles`, `/AF`, `/Filespec` e `/EmbeddedFile`.
- Testes: serialização, estrutura do catálogo, conteúdo do stream e validação.

### M2: Validação PDF/A-3b

- Gerar um PDF/A-3b real com anexo pelo Chromium.
- Validar com veraPDF `--flavour 3b`; manter o teste local/ignorado.
- Verificar um anexo em PDF regular e o caminho de rejeição em PDF/A-2b.

### M3: CLI e docs

- CLI: `--attach <path>` repetível com basename e inferência de MIME.
- e2e: gerar PDF/A-3b com anexo e inspecionar `/Names`, `/AF` e o stream
  embutido.
- Docs: README, guia de migração, seção de anexos em PDF/A-3b e notas da
  release.

### M4: Release

- Rodar testes, clippy, docs, pacote, semver, cobertura e budgets de performance.
- Publicar `0.6.0` via Trusted Publishing com o SBOM.

## Critérios de aceite

- [x] `PdfProfile::with_attachment` escreve um arquivo embutido válido e a
  associação no catálogo.
- [x] PDF/A-3b com anexo passa no veraPDF `3b`.
- [x] PDF/A-2b com anexo falha antes de lançar o Chromium.
- [x] PDFs regulares carregam anexos sem perfil PDF/A.
- [x] CLI `--attach` coberta por teste e2e e inferência de MIME.
- [x] Cobertura acima de 90%, docs sem avisos e checks de semver passando (92,37%
  de cobertura de linhas).
- [x] `0.6.0` publicada via Trusted Publishing com o SBOM.

## Riscos

- **Detalhes de PDF/A-3:** `/AFRelationship`, `/Names` e `/AF` precisam
  concordar; o veraPDF é o gate.
- **Codificação de nome de arquivo:** nomes não-ASCII precisam de uma string de
  texto PDF válida; começar com strings literais e adicionar UTF-16BE se a
  validação exigir.
- **Tamanho:** anexos podem ser grandes; a API aceita bytes e a CLI lê arquivos,
  então limites continuam responsabilidade do chamador.
- **Conflito de conformidade:** anexos são inválidos em PDF/A-2b e devem falhar
  fechado.
