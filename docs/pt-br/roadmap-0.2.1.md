# Plano 0.2.1: cobertura completa das entradas no docs.rs

## Objetivo

Publicar um patch só de documentação (`0.2.1`) cujo build no docs.rs renderiza os
adaptadores de entrada Polars e DuckDB, para que toda função pública de entrada
condicionada por feature apareça nos docs gerados.

## Contexto

O `docs.rs` compila o `isis-report-lib` com:

```toml
[package.metadata.docs.rs]
features = ["cli", "arrow", "sqlite", "weasyprint-cli"]
```

`cli` puxa PDF, XLSX, e-mail e assinatura, mas **não** `polars` nem `duckdb`. Como
resultado, `from_polars`, `from_duckdb` e `from_duckdb_connection` faltam nos docs
gerados, mesmo sendo públicas.

O build do docs.rs na `0.2.0` levou **47s** e **3,35 GB** do limite de 6,4 GB do
sandbox, então há espaço, mas Polars e DuckDB são as duas dependências opcionais
mais pesadas e precisam ser medidas antes de habilitá-las.

## Medição (2026-12-04)

Um build limpo de docs local com o conjunto proposto:

```console
CARGO_TARGET_DIR=<descartável> cargo doc -p isis-report-lib --no-deps \
  --features "cli,arrow,sqlite,weasyprint-cli,polars,duckdb"
```

- **Tempo:** 5m20s-5m29s (duas execuções limpas, Windows, stable 1.99.1).
- **Memória de pico amostrada:** cerca de **2,5 GB** entre processos
  `rustc`/`cargo`.
- **Resultado:** exit 0, `RUSTDOCFLAGS="-D warnings"`, docs gerados.
- **Limites do docs.rs:** 15 minutos / 6,4 GB, então habilitar os dois é viável.
  O próprio docs.rs continua sendo o gate final (nightly/Linux).

## Status

- [x] Build limpo medido e dentro dos limites do docs.rs.
- [x] Metadados do docs.rs agora incluem `polars` e `duckdb`.
- [x] A CI roda `cargo doc` com o conjunto de features do docs.rs e
  `-D warnings`.
- [x] `0.2.1` foi publicada; seu build no docs.rs falhou e foi corrigido no
  `0.2.2`.

## Desfecho (2026-12-04)

`0.2.1` foi publicada, mas o build no docs.rs **falhou**: o `libduckdb-sys`
baixa uma biblioteca DuckDB pré-compilada no build e o sandbox do docs.rs não tem
rede. O conjunto de features do docs.rs foi revertido no `0.2.2`, e os
adaptadores Polars/DuckDB ganharam um guia manual. A `0.2.1` foi yanked em
2026-12-04; veja o [plano de correção 0.2.2](roadmap-0.2.2.md).

## Abordagem

Habilitar as duas features nos metadados do docs.rs **depois** de provar que um
build limpo local cabe nos limites. Cair para uma página manual de API por
feature se o build for pesado demais.

## Itens de trabalho

1. **Medir um build limpo**
   - Usar um diretório de target descartável para evitar efeito de cache:
     ```console
     CARGO_TARGET_DIR=target-docsrs cargo doc -p isis-report-lib --no-deps \
       --features "cli,arrow,sqlite,weasyprint-cli,polars,duckdb"
     ```
   - Registrar tempo de parede e memória de pico no Linux (mais próximo do
     docs.rs):
     ```console
     /usr/bin/time -v cargo doc ...
     ```
   - Meta: confortavelmente abaixo do limite de 15 minutos do rustdoc e dos
     6,4 GB de RAM.
2. **Atualizar os metadados do docs.rs**
   ```toml
   features = ["cli", "arrow", "sqlite", "weasyprint-cli", "polars", "duckdb"]
   ```
3. **Adicionar uma checagem de regressão de docs**
   - Adicionar um passo na CI (ou estender um job existente) que rode
     `cargo doc` com o conjunto do docs.rs e `RUSTDOCFLAGS="-D warnings"`.
   - Isso pega avisos de combinação de features antes de uma release.
4. **Limpeza opcional (decisão separada)**
   - `env_logger` é dependência opcional sem uso no crate; remover ou
     documentar por que fica. Hoje ele aparece como flag de feature pública.
5. **Lançar `0.2.1`**
   - Subir as versões do workspace e do `isis-report-pdf`.
   - Adicionar entrada `0.2.1` no CHANGELOG (só documentação).
   - Atualizar `docs/migration-python.md` e o roadmap.
   - Rodar `cargo semver-checks` contra `0.2.0`.
   - Tag `v0.2.1`; o Trusted Publishing publica e anexa o SBOM.
6. **Verificar o docs.rs**
   - O build da `0.2.1` deve listar `from_polars`, `from_duckdb` e
     `from_duckdb_connection`.
   - Confirmar que o build continua dentro dos limites do sandbox.

## Critérios de aceite

- [x] Build limpo de docs com `polars` + `duckdb` medido e documentado.
- [x] Metadados do `docs.rs` incluem as duas features.
- [ ] `from_polars` e `from_duckdb*` aparecem na API do docs.rs.
- [x] `cargo doc` com o conjunto do docs.rs sem avisos.
- [ ] `cargo semver-checks` sem quebra contra `0.2.0`.
- [ ] CI verde e `0.2.1` publicada via Trusted Publishing com SBOM.

## Plano B

Se o build combinado passar de ~10 minutos ou se aproximar de 6,4 GB:

1. Habilitar só a feature mais barata e manter a outra em página manual.
2. Ou adicionar uma seção `Feature-gated inputs` aos docs do crate e ao
   `docs/migration-python.md` com assinaturas e exemplos, sem mudar os
   metadados do docs.rs.
3. Não remover as APIs condicionadas por feature do crate; o plano B só muda
   como elas são documentadas.

## Fora do escopo

- Backends de entrada novos ou mudanças de API.
- Mudar o conjunto padrão de features.
- Mexer nos metadados do docs.rs de crates não relacionados.

## Riscos

- **Limites de build:** Polars/DuckDB podem ser lentos e famintos por memória no
  docs.rs.
- **Drift de nightly:** o docs.rs usa nightly; medições locais em stable são um
  proxy forte, mas não exato.
- **Patch só de docs:** mudanças de metadados exigem versão nova; a `0.2.1`
  mantém a API intacta e é o veículo de menor risco.
