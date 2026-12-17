# Plano 0.6.1: correções de conformidade PDF/A + PDF/UA

## Objetivo

Corrigir os problemas de conformidade achados depois do `0.6.0` sem mudar a API
pública: a saída combinada PDF/A + PDF/UA precisa passar no veraPDF, e a saída
PDF/UA não pode conter conteúdo de página sem tag.

## Status

- [x] M1 Schema de extensão XMP para PDF/A + PDF/UA.
- [x] M2 Supressão de header/footer e envelope de artefatos no PDF/UA.
- [x] M3 Logo acessível, títulos de gráficos e sumário só em texto.
- [x] M4 Testes de regressão e docs.
- [x] M5 Release `0.6.1` via Trusted Publishing com o SBOM.

## Problemas encontrados no `0.6.0`

- A validação PDF/A rejeitou `pdfuaid:part` porque o pacote XMP não declarava
  um schema de extensão PDF/A para o namespace `pdfuaid`.
- A validação PDF/UA reportou
  `Content is neither marked as Artifact nor tagged as real content` porque o
  header/footer gerado pelo Chromium fica fora da estrutura marcada.
- O logo SVG de fallback e os SVGs de gráfico não tinham nome acessível, e o
  sumário usava anotações de link sem `/Contents`.

## Decisões

- `0.6.1` é uma release patch. A tag publicada `v0.6.0` não é movida.
- PDF/A + PDF/UA escreve uma entrada `pdfaExtension:schemas` para `pdfuaid:part`.
- PDF/UA força `display_header_footer = false` nas opções efetivas de render;
  perfis sem PDF/UA mantêm a escolha do chamador.
- Operações de página ainda sem tag são envolvidas em `/Artifact BMC` ...
  `EMC` durante o pós-processamento PDF/UA.
- O logo de fallback recebe `role="img"` e `aria-label`; SVGs de gráfico ganham
  um `<title>` quando a seção tem título.
- O sumário PDF/UA renderiza como texto em vez de links. O outline do PDF
  continua oferecendo a navegação.
- O veraPDF continua uma etapa local e ignorada, não um gate obrigatório da CI.

## No escopo

- Schema XMP `pdfaExtension` para `pdfuaid`.
- Opções efetivas de render PDF/UA e envelope de artefatos.
- Marcação acessível nos templates para logo, gráficos e sumário.
- Testes unitários e de integração para o schema XMP, as opções e os SVGs
  acessíveis.
- Teste local com veraPDF cobrindo PDF/A-3b + PDF/UA com anexo.
- Atualizações de README, guia de migração, roadmap e changelog.

## Fora do escopo

- PDF/A-1b, PDF/A-4, PDF/X e pós-processamento com Ghostscript.
- Criptografia, OCR e extração de anexos.
- Mudar a marcação HTML padrão compatível com o Python.
- Reescrever ou mover a tag `v0.6.0`.

## Critérios de aceite

- [x] PDF/A-3b + PDF/UA com anexo passa nos veraPDF `3b` e `ua1`.
- [x] PDF/A-2b + PDF/UA passa nos veraPDF `2b` e `ua1`.
- [x] PDF/UA passa no veraPDF `ua1` para os fixtures golden.
- [x] O XMP contém o schema de extensão `pdfuaid` só quando os dois perfis estão
      habilitados.
- [x] PDF/UA força saída marcada e desabilita o header/footer do Chromium.
- [x] Os SVGs de gráfico expõem um `<title>` e o logo tem nome acessível.
- [x] Testes, clippy, docs, semver, cobertura e checagens de pacote passam
      (92,25% de cobertura de linhas).
- [x] `0.6.1` publicada via Trusted Publishing com o SBOM.
