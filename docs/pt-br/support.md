# Política de suporte e releases

A versão curta está no [SUPPORT.md](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SUPPORT.md).
Esta página registra os detalhes que importam ao operar o crate em produção.

## Séries de release

O projeto segue o [Versionamento Semântico](https://semver.org/). O contrato do
`1.0.0` está em vigor: a varredura de `#[non_exhaustive]` descrita no
[guia de atualização](../upgrade-1.0.md) foi a última quebra planejada, e
releases minor somam API sem remover.

| Série | Situação | Correções |
| --- | --- | --- |
| `2.0.x` | Suportada | Bugs e segurança |
| `1.3.x` | Só correções de segurança | Correções de segurança |
| `1.2.x` e anteriores | Sem suporte | Nenhuma |

As duas últimas releases minor da série `2.x` recebem correções. Uma release
sai do suporte quando um terceiro minor é publicado; a mudança é anunciada no
changelog.

## Cadência

Releases são guiadas por tag (`vX.Y.Z`) e publicadas a partir de `main` pelo
workflow de release. Não há calendário fixo: patches saem quando a correção
está pronta, minors quando um conjunto coerente de mudanças aditivas está
pronto.

## MSRV

A MSRV é Rust **1.89** na linha `2.x`. É testada na CI a cada push e pull
request. Subi-la exige um release minor e uma entrada no changelog; releases
patch mantêm a MSRV atual.

## Features

As features do Cargo fazem parte do contrato público:

- Adicionar uma feature, ou itens atrás de uma feature existente, é aditivo.
- Remover ou renomear uma feature quebra.
- Habilitar uma feature não pode mudar silenciosamente o comportamento de outra.
- A feature `cli` habilita `pdf`, `xlsx`, `email`, `sign` e `schema`, por isso a
  CLI vem com toda a superfície de exportação.

As combinações de feature são verificadas pelo job `Feature matrix` da CI:
`--no-default-features`, cada feature isolada e `--all-features`.

## Plataformas

A biblioteca é testada em Linux, macOS e Windows. A suíte e2e de PDF roda nas
três com uma instalação real do Chromium. A CLI usa os mesmos caminhos de código
e é coberta por `tests/cli_e2e.rs`.

A feature `weasyprint-cli` é um shim best-effort em volta de um executável
`weasyprint` externo. Ela rejeita opções que não consegue honrar e não faz parte
das garantias de conformidade PDF.

## Segurança

Correções de segurança são preparadas em privado e publicadas como patch quando
possível. O advisory lista as versões afetadas e a versão corrigida. Quando a
correção exige quebra, o advisory explica o motivo e a mudança sai no próximo
minor com depreciação onde ela for possível.

## Depreciação na prática

1. O item recebe `#[deprecated(since = "x.y.z", note = "...")]`.
2. O changelog lista o item e o substituto.
3. O item continua funcionando por pelo menos um minor.
4. A remoção acontece em um release major.

## Obtendo ajuda

Use o GitHub Discussions para perguntas de uso e o GitHub Issues para bugs
reproduzíveis. Para problemas de segurança, abra um advisory privado como
descrito no
[SECURITY.md](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SECURITY.md).
