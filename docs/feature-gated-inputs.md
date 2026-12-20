# Feature-gated input adapters

Some input adapters require optional dependencies and are documented here
instead of on docs.rs:

| Feature | Adapter | Why it is not on docs.rs |
| --- | --- | --- |
| `polars` | `from_polars` | Kept out of the docs.rs build to keep it light and fast. |
| `duckdb` | `from_duckdb`, `from_duckdb_connection` | `libduckdb-sys` downloads a prebuilt library at build time, but the docs.rs sandbox has no network. |
| `parquet` | `from_parquet` | Builds on `arrow`, which docs.rs does not build with Parquet support. |
| `excel` | `from_excel`, `from_excel_reader` | `calamine` is kept out of the docs.rs build. |
| `xml` | `from_xml`, `from_xml_str` | `roxmltree` is kept out of the docs.rs build. |

Enable the feature in `Cargo.toml`:

```toml
[dependencies]
isis-report-lib = { version = "0.2", features = ["polars"] }
# or
isis-report-lib = { version = "0.2", features = ["duckdb"] }
```

## Polars

```rust
use isis_report_lib::{from_polars, Value};
use polars::prelude::*;

fn payload(df: &DataFrame) -> isis_report_lib::Result<Value> {
    from_polars(df, None, None)
}
```

`from_polars` keeps the dataframe column order and maps the supported Polars
dtypes to [`Value`](https://docs.rs/isis-report-lib/0.2.2/isis_report_lib/value/enum.Value.html).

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

`from_duckdb` opens the database path and runs the query; pass `None` to read
the default table/query. `from_duckdb_connection` reuses an existing
`duckdb::Connection`. Both accept optional `meta` and `layout` overrides.

## Parquet

```rust
use isis_report_lib::{from_parquet, Value};

fn payload() -> isis_report_lib::Result<Value> {
    from_parquet("sales.parquet", None, None)
}
```

`from_parquet` reads every record batch through Arrow (the `parquet` feature
implies `arrow`) and keeps the column names and order. The same feature writes
one collected table back with `write_parquet(tables, table, writer)` (or the
payload-level `write_parquet(payload, table, writer, limits)` /
`generate_parquet` / CLI `--format parquet`).

## Excel

```rust
use isis_report_lib::{from_excel, from_excel_reader, Value};

fn from_file() -> isis_report_lib::Result<Value> {
    from_excel("sales.xlsx", Some("Orders"), None, None)
}

fn from_bytes(bytes: Vec<u8>) -> isis_report_lib::Result<Value> {
    from_excel_reader(std::io::Cursor::new(bytes), None, None, None)
}
```

The first row of the sheet is the header row; `None` selects the first sheet.
Integers, floats, booleans and text keep their type, Excel dates become
`Value::DateTime` and error cells become their error text.

## Related

- [Input adapters on docs.rs](https://docs.rs/isis-report-lib/0.2.2/isis_report_lib/inputs/index.html)
- [Python migration guide](migration-python.md)

## XML

```rust
use isis_report_lib::{from_xml, Value};

fn payload() -> isis_report_lib::Result<Value> {
    from_xml("sales.xml", None, None, Some("row"))
}
```

Each direct child of the root element becomes a record (or only the ones named
by `record_tag`): child elements become fields with their full text and
attributes become `@name` fields. Values are lightly coerced like the CSV
adapter. Documents with a DOCTYPE or entity declarations are rejected, and the
input is capped at the default payload size.
