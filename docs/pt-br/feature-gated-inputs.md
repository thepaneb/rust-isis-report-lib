# Adaptadores de entrada por feature

Alguns adaptadores de entrada exigem dependências opcionais e são documentados
aqui em vez de no docs.rs:

| Feature | Adaptador | Por que não está no docs.rs |
| --- | --- | --- |
| `polars` | `from_polars` | Mantido fora do build do docs.rs para deixá-lo leve e rápido. |
| `duckdb` | `from_duckdb`, `from_duckdb_connection` | O `libduckdb-sys` baixa uma biblioteca pré-compilada no build, mas o sandbox do docs.rs não tem rede. |
| `parquet` | `from_parquet` | Depende de `arrow`, que o docs.rs não compila com suporte a Parquet. |
| `excel` | `from_excel`, `from_excel_reader`, `from_excel_with_options`, `from_excel_reader_with_options` | O `calamine` é mantido fora do build do docs.rs. |
| `xml` | `from_xml`, `from_xml_str`, `from_xml_reader`, `from_xml_with_options`, `from_xml_str_with_options`, `from_xml_reader_with_options` | O `roxmltree` é mantido fora do build do docs.rs. |

Habilite a feature no `Cargo.toml`:

```toml
[dependencies]
isis-report-lib = { version = "2", features = ["polars"] }
# ou
isis-report-lib = { version = "2", features = ["duckdb"] }
```

## Polars

```rust
use isis_report_lib::{from_polars, Value};
use polars::prelude::*;

fn payload(df: &DataFrame) -> isis_report_lib::Result<Value> {
    from_polars(df, None, None)
}
```

`from_polars` mantém a ordem das colunas do dataframe e mapeia os dtypes Polars
suportados para [`Value`](https://docs.rs/isis-report-lib/latest/isis_report_lib/enum.Value.html).

## DuckDB

```rust
use isis_report_lib::{from_duckdb, from_duckdb_connection, Value};

fn from_file() -> isis_report_lib::Result<Value> {
    from_duckdb(
        "analytics.duckdb",
        Some("SELECT product, total FROM orders"),
        None,
        None,
    )
}

fn from_connection(connection: &duckdb::Connection) -> isis_report_lib::Result<Value> {
    from_duckdb_connection(
        connection,
        Some("SELECT product, total FROM orders"),
        None,
        None,
    )
}
```

`from_duckdb` abre o caminho do banco e roda a consulta; passe `None` para ler a
tabela/consulta padrão. `from_duckdb_connection` reusa uma
`duckdb::Connection` existente. Ambos aceitam `meta` e `layout` opcionais.

## Parquet

```rust
use isis_report_lib::{from_parquet, Value};

fn payload() -> isis_report_lib::Result<Value> {
    from_parquet("sales.parquet", None, None)
}
```

`from_parquet` lê cada record batch via Arrow (a feature `parquet` implica
`arrow`) e mantém nomes e ordem das colunas. A mesma feature grava uma tabela
coletada de volta com `write_parquet(tables, table, writer)` (ou
`write_parquet(payload, table, writer, limits)` / `generate_parquet` /
CLI `--format parquet`).

## Excel

```rust
use isis_report_lib::{from_excel, from_excel_reader, from_excel_reader_with_options, ExcelOptions, Value};

fn from_file() -> isis_report_lib::Result<Value> {
    from_excel("sales.xlsx", Some("Orders"), None, None)
}

fn selected_sheet(bytes: Vec<u8>) -> isis_report_lib::Result<Value> {
    let options = ExcelOptions::new()
        .with_sheet_index(1)
        .with_header_row(2)
        .with_limit(100);
    from_excel_reader_with_options(std::io::Cursor::new(bytes), options, None, None)
}
```

`ExcelOptions` seleciona a aba por nome ou índice base zero (`None` usa a
primeira), define `header_row` (base 1, padrão 1) e limita as linhas de dados
com `limit`. Linhas vazias são ignoradas, cabeçalhos duplicados recebem sufixo
(`Name (2)`) e cabeçalhos vazios viram `column_N`. Inteiros, floats, booleanos
e texto mantêm o tipo, datas do Excel viram `Value::DateTime` e células de erro
viram o texto do erro. `from_excel` e `from_excel_reader` continuam o atalho
para a primeira aba e a linha 1 de cabeçalho.

## XML

```rust
use isis_report_lib::{from_xml, from_xml_reader_with_options, XmlOptions, Value};

fn payload() -> isis_report_lib::Result<Value> {
    from_xml("sales.xml", None, None, Some("row"))
}

fn plain(bytes: Vec<u8>) -> isis_report_lib::Result<Value> {
    let options = XmlOptions::new().with_record_tag("row").with_coerce(false);
    from_xml_reader_with_options(std::io::Cursor::new(bytes), None, None, options)
}
```

Cada filho direto do elemento raiz vira um registro (ou apenas os nomeados por
`record_tag`): elementos filhos viram campos com o texto completo e atributos
viram campos `@nome`. Os valores têm coerção leve como no adaptador CSV por
padrão (`XmlOptions::with_coerce(false)` preserva strings), e o reader aceita
qualquer fonte `Read`. Documentos com DOCTYPE ou declarações de entidade são
rejeitados, e a entrada é limitada ao tamanho padrão de payload.

## Relacionados

- [Adaptadores de entrada no docs.rs](https://docs.rs/isis-report-lib/latest/isis_report_lib/inputs/index.html)
- [Guia de migração do Python](migration-python.md)
