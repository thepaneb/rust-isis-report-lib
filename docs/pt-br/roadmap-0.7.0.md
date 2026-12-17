# Plano 0.7.0: links PDF/UA e leitura de anexos

## Objetivo

Restaurar links clicáveis do sumário na saída PDF/UA sem quebrar o UA1, e permitir que chamadores listem e extraiam arquivos embutidos de PDFs existentes. As duas features são aditivas e mantêm as assinaturas atuais da API funcionando.

## Status

- [x] M1 sumário clicável com `/Contents` nas anotações.
- [x] M2 API de listagem e extração de anexos.
- [x] M3 CLI `attachments list|extract`.
- [x] M4 testes e docs; release incorporada ao `0.8.0`.

## Decisões

- Os links do sumário em PDF/UA são restaurados. Cada anotação `/Link` recebe
  uma entrada `/Contents` com o título real do sumário; um rótulo genérico não é aceitável.
- O mapa de títulos do sumário é derivado das seções preparadas do relatório e passado ao backend de PDF por um parâmetro privado do crate. Funções públicas de render mantêm suas assinaturas.
- O Chromium não emite `LBody` para conteúdo `<ul><li>`, então sumários PDF/UA usam um `<nav>` com links em parágrafos. A marcação fora de PDF/UA mantém a lista.
- Títulos de anotação não-ASCII são escritos como strings UTF-16BE com BOM.
- A leitura de anexos falha fechado: PDFs criptografados, streams ausentes, name trees inválidas e dados descomprimidos grandes demais retornam erro claro.
- O leitor suporta name trees aninhadas e arquivos só com `/AF`, e limita cada extração a 64 MiB (`PDF_ATTACHMENT_MAX_BYTES`).
- A CLI expõe um subcomando dedicado `attachments`:
  `attachments list <pdf>` e `attachments extract <pdf> --name <name> [-o <path>]`.
- A extração escreve bytes crus; `-o -` escreve no stdout. Saída de texto nunca se mistura com dados binários.
- PDF/A-4f e criptografia AES-256 continuam agendados para `0.8.0` e `0.9.0`.

## Esboço de API

```rust
/// Metadados de um arquivo embutido, sem seus bytes.
#[non_exhaustive]
pub struct PdfAttachmentInfo {
    pub name: String,
    pub description: Option<String>,
    pub mime_type: String,
    pub size: usize,
    pub relationship: PdfAttachmentRelationship,
}

pub fn list_pdf_attachments(pdf: &[u8]) -> Result<Vec<PdfAttachmentInfo>, PdfError>;
pub fn extract_pdf_attachment(pdf: &[u8], name: &str) -> Result<Vec<u8>, PdfError>;
```

As duas funções aceitam PDFs produzidos por este crate e por outras ferramentas. A busca na name tree é sensível a maiúsculas e usa o nome `/F` ou `/UF`, preferindo `/UF`.

## No escopo

- `/Contents` nas anotações de link do sumário, casadas por destino nomeado.
- Remover o ramo de sumário PDF/UA só em texto e manter a marcação `<ul><li><a>`.
- `list_pdf_attachments` e `extract_pdf_attachment` com limites de tamanho.
- CLI `attachments list` e `attachments extract`, incluindo `--json` no list.
- Testes unitários para name trees, arquivos ausentes, filtros, PDFs criptografados e limites.
- Um teste Chromium + veraPDF para um sumário PDF/UA com links clicáveis.
- Atualizações de README, guia de migração, roadmap e changelog.

## Fora do escopo

- Atualizar ou apagar anexos dentro de um PDF.
- Extrair anexos de PDFs criptografados; descriptografe antes.
- PDF/A-4f (0.8.0) e criptografia/permissões (0.9.0).
- OCR, PDF/X e PDF/A-1b.

## Marcos

### M1: Links do sumário PDF/UA

- Coletar pares âncora-título das seções preparadas.
- Passar o mapa ao backend de PDF sem mudar assinaturas públicas.
- Definir `/Contents` nas anotações `/Link` por destino.
- Restaurar a macro de sumário com links para PDF/UA.
- Validar UA1 e garantir que toda anotação de link tenha `/Contents` não vazio.

### M2: Leitura de anexos

- Implementar travessia de name tree e resolução de `/Filespec`.
- Ler streams `/EF/F` com FlateDecode e aplicar limite de tamanho descomprimido.
- Retornar metadados em `list_pdf_attachments` e bytes em
  `extract_pdf_attachment`.
- Testar PDFs regulares, PDF/A-3b, name trees aninhadas, nomes ausentes, arquivos malformados e entrada criptografada.

### M3: CLI

- Adicionar `attachments list <pdf> [--json]`.
- Adicionar `attachments extract <pdf> --name <name> [-o <path>]`.
- Rejeitar `-o -` na saída do list e manter stdout binário só para extração.

### M4: Release

- Rodar testes, clippy, docs, semver, cobertura, performance e checagens de pacote.
- Publicar `0.7.0` via Trusted Publishing com o SBOM após aprovação.

## Critérios de aceite

- [x] PDF/UA com sumário passa no veraPDF UA1 e todo link tem `/Contents` real.
- [x] A marcação do sumário fora de PDF/UA não muda.
- [x] `list_pdf_attachments` lê arquivos regulares e PDF/A-3b.
- [x] `extract_pdf_attachment` devolve os bytes embutidos idênticos.
- [x] Anexos ausentes, duplicados, malformados e grandes demais falham fechado.
- [x] List/extract da CLI cobertos por testes e2e.
- [x] Sem mudança de API que quebre; checks de semver passam.
- [x] Cobertura acima de 90% e `pdf_backend` acima de 90%
      (92,35% total, `pdf_backend` 91,76%).
- [x] As features do 0.7.0 saem com o `0.8.0`.

## Riscos

- **Mapeamento de estrutura:** o mapa âncora-título precisa cobrir todo link do sumário; qualquer link sem correspondência fica com o fallback só em texto.
- **Bombas de descompressão:** aplicar limites de bytes antes de devolver os dados extraídos.
- **Codificação de nomes:** strings de texto PDF podem ser UTF-16BE; decodificar `/UF` primeiro.
- **Entrada criptografada:** retornar erro explícito em vez de saída parcial.
