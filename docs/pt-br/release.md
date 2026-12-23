# Checklist de release

## Pré-condições

- [ ] A árvore de trabalho está limpa e o `main` está atualizado com o `origin`.
- [ ] A CI está verde em todos os jobs: fmt, clippy, checks de semver,
      compilação dos alvos de fuzz, testes em Linux/Windows/macOS (com e2e
      completo de PDF no Chrome nas três), MSRV, cargo-deny, budgets de
      performance, matriz de features e o gate de 90% de cobertura.
- [ ] `cargo test --workspace --all-features` passa localmente.
- [ ] `cargo clippy --workspace --all-features --all-targets -- -D warnings`
      passa.
- [ ] `cargo fmt --all -- --check` passa.
- [ ] `cargo deny check` passa.
- [ ] `cargo +1.89 check -p isis-report-lib --features cli` passa.
- [ ] `cargo check --manifest-path fuzz/Cargo.toml --all-targets` passa.
- [ ] A matriz de features passa:
      `cargo check -p isis-report-lib --no-default-features` mais cada feature
      isolada.
- [ ] A [política de suporte](../support.md), o [stability.md](../stability.md) e o
      [guia de upgrade](../upgrade-1.0.md) estão atuais.
- [ ] `cargo run --release -p isis-report-lib --features cli --example perf_check`
      passa.
- [ ] O e2e de PDF passa localmente (ou na CI):
      `cargo test -p isis-report-lib --features pdf pdf_backend::tests:: -- --ignored --test-threads=1`.
- [ ] Nenhum diretório de perfil `isis-report-chromium-*` sobrando.
- [ ] O GitHub Pages está configurado com **GitHub Actions** como fonte
      (necessário só uma vez; o workflow `Docs` publica o `mdbook build`).
- [ ] A conta do crates.io tem e-mail verificado
      (<https://crates.io/settings/profile>).
- [ ] O secret de repositório `CARGO_REGISTRY_TOKEN` está configurado, ou o
      Trusted Publishing do crates.io está habilitado para o workflow `Release`.

## Versão e changelog

1. Suba `workspace.package.version` no `Cargo.toml`.
2. Rode `cargo check --workspace` para o `Cargo.lock` pegar a versão nova.
3. Mova a seção `Unreleased` do `CHANGELOG.md` para a versão da release e
   adicione a data.
4. Atualize qualquer versão citada no `README.md`/exemplos, se houver.

## Nome da release

O título da release do GitHub é exatamente a tag: `vX.Y.Z`. Não prefixe com o
nome do crate; a tag já identifica pacote e versão. O workflow `Release` passa a
tag checada como `--title`, e a tag continua acoplada à versão do crate
(`vX.Y.Z` para a versão `X.Y.Z`).

## Cobertura

```console
cargo llvm-cov --workspace --all-features --summary-only
cargo llvm-cov --workspace --all-features --fail-under-lines 90 -- --include-ignored --test-threads=1
```

O limite é um gate de release; se uma feature nova baixar a cobertura, adicione
um teste de regressão em vez de baixar o gate. A CI roda o mesmo comando com
`--include-ignored --test-threads=1` e uma instalação do Chrome, então a
cobertura do e2e de PDF conta para o gate de 90%. A meta atual é 95% total; o
gate é deliberadamente mais baixo para que um único caminho de erro sem teste
não bloqueie uma release.

## SBOM

O workflow `Release` gera um SBOM CycloneDX JSON do crate público e o anexa
automaticamente à release do GitHub. O artefato se chama
`isis-report-lib-X.Y.Z.sbom.cdx.json`.

Para reproduzir localmente:

```console
cargo install cargo-cyclonedx --locked
cd crates/isis-report-lib
cargo cyclonedx --format json --override-filename sbom
mv sbom.json sbom.cdx.json
```

Não commite o SBOM gerado; é um artefato de release.

## Revisão do pacote

```console
cargo package -p isis-report-core --list
cargo package -p isis-report-pdf --list
cargo package -p isis-report-lib --list
for crate in isis-report-core isis-report-pdf isis-report-lib; do
  cargo publish -p "$crate" --dry-run
done
```

Confirme que cada pacote contém README, LICENSE, templates, exemplos e fontes,
e que não contém `target/`, perfis locais ou segredos.

Três crates são publicados: `isis-report-core` (modelo de valor, pyops,
logging, metadata e limites), `isis-report-pdf` (backends de PDF e
pós-processamento) e `isis-report-lib` (pipeline de relatório, CLI, MCP, WASM e
bindings Python). As dependências precisam ser publicadas nessa ordem; o
workflow `Release` faz isso.

## Trusted publishing (opcional, recomendado)

O crate já existe no crates.io, então o token de longa duração pode ser
substituído por Trusted Publishing via OIDC:

1. Abra as configurações do crate no crates.io e adicione um Trusted Publisher
   para o repositório `thepaneb/rust-isis-report-lib`, workflow `release.yml`.
2. No GitHub, crie a variável de repositório
   `CRATES_IO_TRUSTED_PUBLISHING=true` em
   **Settings > Secrets and variables > Actions > Variables**.
3. O workflow então troca um token OIDC de curta duração com
   `rust-lang/crates-io-auth-action`; `CARGO_REGISTRY_TOKEN` continua como
   fallback quando a variável não existe.

## Publicação

O workflow `Release` (`.github/workflows/release.yml`) publica a partir de uma
tag `v*`. Ele confere se a tag bate com a versão do crate, roda
`cargo publish --dry-run --locked`, publica com a credencial configurada, gera o
SBOM, cria a release do GitHub a partir da entrada do changelog e envia o SBOM.

1. Confirme que a CI está verde no commit a ser lançado.
2. Crie e envie a tag:
   ```console
   git tag vX.Y.Z
   git push origin main --tags
   ```
3. Acompanhe o workflow `Release` no GitHub Actions.

Para publicar sem enviar tag, rode o workflow manualmente com `dry_run`
habilitado primeiro. Rode de novo com `dry_run` desabilitado só depois que o dry
run passar. Se o crates.io tiver dado certo mas a release do GitHub falhado,
rode de novo com `skip_publish=true` para refazer só os passos de release/SBOM.

Não rode `cargo publish` localmente depois que o workflow publicou a mesma
versão; o crates.io rejeita versões duplicadas.

## Pós-release

- [ ] `cargo install isis-report-lib --version X.Y.Z --features cli` funciona.
- [ ] Um projeto novo consegue renderizar HTML/CSV/XLSX e gerar um PDF.
- [ ] Os docs do crate publicado compilam sem avisos.
- [ ] A release do GitHub contém o asset `isis-report-lib-X.Y.Z.sbom.cdx.json`.
- [ ] A release do GitHub contém os binários da CLI (`isis-report-X.Y.Z-<target>.tar.gz|zip`).
- [ ] O workflow `Docker` publicou `ghcr.io/thepaneb/rust-isis-report-lib:X.Y.Z`
      e `docker run --rm ghcr.io/thepaneb/rust-isis-report-lib:X.Y.Z --version`
      imprime a versão.
- [ ] A versão padrão em `action/` aponta para a release nova.
- [ ] Abra uma issue de acompanhamento para qualquer trabalho de paridade adiado.
