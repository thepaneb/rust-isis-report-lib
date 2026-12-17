# Plano 0.2.2: corrigir o docs.rs e documentar entradas por feature

## Objetivo

Restaurar um build verde no docs.rs e tornar os adaptadores de entrada
Polars/DuckDB descobríveis sem habilitar features que o docs.rs não consegue
compilar.

## Causa raiz

`0.2.1` habilitou `polars` e `duckdb` em `[package.metadata.docs.rs]`. O build do
docs.rs falhou no `libduckdb-sys`:

```
Failed to set up libduckdb: io: failed to lookup address information:
Temporary failure in name resolution
```

O crate baixa uma biblioteca DuckDB pré-compilada durante o build script, mas o
sandbox do docs.rs não tem rede. Um build local offline só com `polars`
funcionou (8m14s), mas o DuckDB não compila ali sem `bundled` (pesado demais) ou
uma biblioteca de sistema (inexistente).

## Decisão

- Manter o docs.rs no conjunto de features sabidamente bom:
  `["cli", "arrow", "sqlite", "weasyprint-cli"]`.
- Documentar `from_polars`, `from_duckdb` e `from_duckdb_connection` manualmente
  em [`feature-gated-inputs.md`](feature-gated-inputs.md).
- Linkar o guia manual a partir dos docs do crate, README e guia de migração.
- Publicar a correção como `0.2.2` (patch; sem mudança de API).

## Itens de trabalho

- [x] Restaurar os metadados do docs.rs ao conjunto de features sabidamente bom.
- [x] Apontar o passo de docs da CI para o mesmo conjunto.
- [x] Adicionar `docs/feature-gated-inputs.md` com assinaturas e exemplos.
- [x] Linkar o guia em `lib.rs`, README e guia de migração.
- [x] Subir para `0.2.2`, atualizar o CHANGELOG e publicar via OIDC.
- [x] Verificar o build e os links do `0.2.2` no docs.rs.

## Critérios de aceite

- [x] O docs.rs `0.2.2` compila com o conjunto de features sabidamente bom.
- [x] Os docs do crate linkam o guia manual de entradas por feature.
- [x] `from_polars` e `from_duckdb*` têm assinaturas/exemplos documentados.
- [x] Sem mudança de API pública; checks de semver passam contra `0.2.1`.
- [x] CI verde e `0.2.2` publicada com o SBOM.

## Riscos

- **Drift de documentação:** assinaturas manuais podem divergir do código. Manter
  o guia curto e atualizá-lo junto com os adaptadores de entrada.
- **Descoberta:** quem procura DuckDB no docs.rs vê uma explicação no nível do
  crate e um link direto, em vez de uma página de função gerada.
- **Regressão:** os metadados do docs.rs precisam ficar no conjunto sabidamente
  bom; a CI agora verifica o mesmo conjunto.
