# Plano 0.10.0: release candidate do 1.0

`0.10.0` é o release candidate do `1.0.0`. O objetivo é congelar o contrato público sem mudar comportamento, fechar o gap de cobertura contra a referência Python e tornar o processo de release entediante.

## Status

- [x] Congelamento do contrato público com `#[non_exhaustive]` e builders.
- [x] Documentação de suporte, estabilidade e upgrade.
- [x] 95,10% de cobertura de linhas no total e gate de 90% na CI.
- [x] Job de matriz de features na CI.
- [x] `0.10.0` publicada via Trusted Publishing com o SBOM; a release do GitHub
      se chama `v0.10.0` e o docs.rs compila o crate.
- [ ] `1.0.0` depois da janela de feedback.

## Escopo

1. **Contrato de API**
   - Aplicar `#[non_exhaustive]` a structs e enums públicos de opção.
   - Adicionar builders onde o atributo remove literais de struct.
   - Documentar a API pública em [stability.md](stability.md).
   - Adicionar [SUPPORT.md](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SUPPORT.md), [support.md](../support.md) e
     [upgrade-1.0.md](../upgrade-1.0.md).
2. **Qualidade**
   - Elevar a cobertura total de linhas a pelo menos 95% e o gate da CI a 90%.
   - Adicionar testes de casos extremos para anexos, seções, erros de CLI,
     formatação, validação de payload e assinatura.
   - Adicionar job de matriz de features (`--no-default-features`, cada feature
     isolada, `--all-features`).
3. **Documentação e processo**
   - Seção de estabilidade/suporte no README.
   - Atualizar o checklist de release para o gate de 90%.
   - Atualizar a matriz de paridade e as contagens de teste.
4. **Release**
   - Publicar `0.10.0` com o fluxo usual de Trusted Publishing + SBOM.
   - Depois de uma janela curta de feedback, publicar `1.0.0` como bump de
     versão sem mudanças de código.

## Não-objetivos

- Variantes novas de PDF (PDF/A-4 base/4e, PDF/UA-2) ou leitura de PDFs
  criptografados.
- Paridade de logger/pandas/DB-API do Python.
- Documentação PT-BR, galeria, demo, Docker ou GitHub Action.
- Trabalho de performance além de manter os budgets verdes.

Esses continuam candidatos para o `1.1` ou depois.

## Critérios de aceite

- [x] `cargo test --workspace --all-features` passa.
- [x] `cargo clippy --workspace --all-features --all-targets -- -D warnings`
      passa.
- [x] `cargo fmt --all -- --check` passa.
- [x] `cargo semver-checks check-release -p isis-report-lib` passa contra a
      linha de base publicada (o minor `0.x` reporta a quebra intencional do
      `#[non_exhaustive]`; ela está registrada nas notas da release).
- [x] `cargo doc -p isis-report-lib --no-deps --features "cli,arrow,sqlite,weasyprint-cli"`
      passa com `RUSTDOCFLAGS=-D warnings`.
- [x] Cobertura total de linhas de 95,10%; o gate da CI é 90%.
- [x] O veraPDF ainda aceita `2b`, `3b`, `4f` e `ua1` nas checagens locais.
- [x] O workflow de release publicou `0.10.0`, a release do GitHub se chama
      `v0.10.0` e o asset do SBOM está anexado.
- [x] `cargo install isis-report-lib --version 0.10.0 --features cli` funciona
      em um diretório limpo e gera um arquivo PDF/UA.

## Sequência de release

1. Commitar o trabalho de estabilização.
2. Subir `workspace.package.version` para `0.10.0`, atualizar o `CHANGELOG.md`,
   criar a tag `v0.10.0`.
3. Acompanhar a CI e o workflow de release; smoke test do crate instalado.
4. Depois da janela de feedback, subir para `1.0.0`, adicionar as notas e criar a
   tag `v1.0.0`.

A release `0.10.0` é a última que pode quebrar o contrato `0.x`; a `1.0.0` é um
congelamento, não um redesenho.
