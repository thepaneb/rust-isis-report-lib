# ADR 0002: Semântica de valor do Python e `pyops`

- Status: aceito
- Data: 2026-12-02

## Contexto

A referência em Python depende da semântica dinâmica do Python: `None` ordena por
último, `10 == 10.0`, `True == 1`, truthiness difere do Rust, e strings/datas são
renderizadas com `str()`/`repr()` no estilo Python. Os dados do relatório não são
confiáveis e a API pública não pode expor byte strings arbitrárias como números.

## Decisão

- Definir um enum `Value` próprio do crate:
  `Null`, `Bool`, `Int`, `UInt`, `Float`, `Decimal`, `String`, `Date`,
  `DateTime`, `Array`, `Object`.
- Preservar a ordem de inserção com `IndexMap` nos objetos.
- Centralizar o comportamento do Python em `pyops`: igualdade, comparação,
  truthiness, `str`/`repr`, parsing numérico, membership, chaves distintas e
  ordenação com `None` por último.
- Manter valores nativos `Date`/`DateTime`/`Decimal` vindos de Arrow, Polars,
  DuckDB e SQLite; entradas JSON/TOON mantêm datas e decimais como strings.
- Converter de/para `serde_json::Value` na fronteira com `Value::from_json` e
  `Value::to_json`.

## Consequências

- Formatação, agregação e exportação compartilham uma camada semântica em vez de
  reimplementar as regras do Python.
- Testes golden podem comparar valores, ordenação e texto com o Python.
- Adaptadores não precisam converter datas ou decimais em string cedo demais.
