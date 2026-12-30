use super::*;
use serde_json::json;
use std::io::Cursor;

#[test]
fn csv_coerces_light_types() {
    let payload = from_csv_str("product,total,active\nPen,10.5,true\nPencil,2,\n", None, None, ',').unwrap();
    assert_eq!(
        payload.to_json(),
        json!({"data": [
            {"product": "Pen", "total": 10.5, "active": true},
            {"product": "Pencil", "total": 2, "active": ""}
        ]})
    );
}

fn from_csv_str(text: &str, meta: Option<&Value>, layout: Option<&Value>, delimiter: char) -> Result<Value> {
    from_csv_reader(std::io::Cursor::new(text.as_bytes()), meta, layout, delimiter)
}

#[test]
fn json_list_dict_and_errors() {
    assert_eq!(
        from_json_str("[{\"a\": 1}]", None, None).unwrap().to_json(),
        json!({"data": [{"a": 1}]})
    );
    assert_eq!(
        from_json_str("{\"meta\": {\"title\": \"A\"}, \"data\": []}", None, None)
            .unwrap()
            .to_json(),
        json!({"meta": {"title": "A"}, "data": []})
    );
    assert!(from_json_str("42", None, None).is_err());
}

#[test]
fn jsonl_valid_lines_and_errors() {
    assert_eq!(
        from_jsonl_str("{\"a\": 1}\n\n{\"b\": 2}\n", None, None).unwrap().to_json(),
        json!({"data": [{"a": 1}, {"b": 2}]})
    );
    let error = from_jsonl_str("{\"a\": 1}\n{invalid}\n", None, None).unwrap_err();
    assert!(error.to_string().contains("line 2"));
    let error = from_jsonl_str("[1, 2]\n", None, None).unwrap_err();
    assert!(error.to_string().contains("line 1"));
}

#[cfg(feature = "parquet")]
#[test]
fn reads_parquet_files() {
    use std::sync::Arc;

    use arrow::array::{Int64Array, StringArray};
    use arrow::datatypes::{DataType as ArrowType, Field, Schema};
    use arrow::record_batch::RecordBatch;
    use parquet::arrow::ArrowWriter;

    let schema = Arc::new(Schema::new(vec![
        Field::new("name", ArrowType::Utf8, false),
        Field::new("total", ArrowType::Int64, false),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(vec!["Pen", "Pencil"])),
            Arc::new(Int64Array::from(vec![10, 5])),
        ],
    )
    .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("data.parquet");
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = ArrowWriter::try_new(file, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();

    let payload = from_parquet(&path, None, None).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("name").and_then(Value::as_str), Some("Pen"));
    assert_eq!(rows[0].get("total").and_then(Value::as_i64), Some(10));
}

#[cfg(all(feature = "excel", feature = "xlsx"))]
#[test]
fn reads_excel_workbooks() {
    use rust_xlsxwriter::Workbook;

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.write_string(0, 0, "name").unwrap();
    sheet.write_string(0, 1, "total").unwrap();
    sheet.write_string(1, 0, "Pen").unwrap();
    sheet.write_number(1, 1, 10.5).unwrap();
    sheet.write_boolean(2, 0, true).unwrap();
    let bytes = workbook.save_to_buffer().unwrap();

    let payload = from_excel_reader(std::io::Cursor::new(bytes), None, None, None).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("name").and_then(Value::as_str), Some("Pen"));
    assert_eq!(rows[0].get("total").and_then(Value::as_f64), Some(10.5));
    assert_eq!(rows[1].get("name"), Some(&Value::Bool(true)));
}

#[cfg(all(feature = "excel", feature = "xlsx"))]
#[test]
fn excel_options_match_python_header_row_limit_and_sheet_selection() {
    use rust_xlsxwriter::Workbook;

    let mut workbook = Workbook::new();
    let sales = workbook.add_worksheet();
    sales.set_name("Sales").unwrap();
    sales.write_string(0, 0, "Name").unwrap();
    sales.write_string(0, 1, "Qty").unwrap();
    sales.write_string(1, 0, "Pen").unwrap();
    sales.write_number(1, 1, 2.0).unwrap();
    sales.write_string(3, 0, "Book").unwrap();
    sales.write_number(3, 1, 1.0).unwrap();
    let other = workbook.add_worksheet();
    other.set_name("Other").unwrap();
    other.write_string(0, 0, "Name").unwrap();
    other.write_string(1, 0, "Only").unwrap();
    let second = workbook.add_worksheet();
    second.set_name("Second").unwrap();
    second.write_string(0, 0, "Report title").unwrap();
    second.write_string(1, 0, "Name").unwrap();
    second.write_string(1, 1, "Name").unwrap();
    second.write_string(2, 0, "a").unwrap();
    second.write_string(2, 1, "b").unwrap();
    second.write_string(2, 2, "c").unwrap();
    let bytes = workbook.save_to_buffer().unwrap();

    let default = from_excel_reader_with_options(std::io::Cursor::new(bytes.clone()), ExcelOptions::new(), None, None).unwrap();
    let rows = default.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("Name").and_then(Value::as_str), Some("Pen"));
    assert_eq!(rows[1].get("Name").and_then(Value::as_str), Some("Book"));

    let by_index = from_excel_reader_with_options(
        std::io::Cursor::new(bytes.clone()),
        ExcelOptions::new().with_sheet_index(1),
        None,
        None,
    )
    .unwrap();
    assert_eq!(by_index.to_json(), json!({"data": [{"Name": "Only"}]}));

    let by_name = from_excel_reader(std::io::Cursor::new(bytes.clone()), Some("Other"), None, None).unwrap();
    assert_eq!(by_name.to_json(), json!({"data": [{"Name": "Only"}]}));

    let limited =
        from_excel_reader_with_options(std::io::Cursor::new(bytes.clone()), ExcelOptions::new().with_limit(1), None, None).unwrap();
    assert_eq!(limited.get("data").and_then(Value::as_array).map(Vec::len), Some(1));

    let second_header = from_excel_reader_with_options(
        std::io::Cursor::new(bytes.clone()),
        ExcelOptions::new().with_sheet_name("Second").with_header_row(2),
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        second_header.to_json(),
        json!({"data": [{"Name": "a", "Name (2)": "b", "column_3": "c"}]})
    );

    let missing = from_excel_reader_with_options(
        std::io::Cursor::new(bytes.clone()),
        ExcelOptions::new().with_sheet_name("Nope"),
        None,
        None,
    )
    .unwrap_err();
    assert!(missing.to_string().contains("Sheet not found"), "{missing}");

    let out_of_range = from_excel_reader_with_options(
        std::io::Cursor::new(bytes.clone()),
        ExcelOptions::new().with_sheet_index(9),
        None,
        None,
    )
    .unwrap_err();
    assert!(out_of_range.to_string().contains("out of range"), "{out_of_range}");

    let bad_header = from_excel_reader_with_options(
        std::io::Cursor::new(bytes.clone()),
        ExcelOptions::new().with_header_row(0),
        None,
        None,
    )
    .unwrap_err();
    assert!(bad_header.to_string().contains("header_row"), "{bad_header}");

    let bad_limit =
        from_excel_reader_with_options(std::io::Cursor::new(bytes.clone()), ExcelOptions::new().with_limit(0), None, None).unwrap_err();
    assert!(bad_limit.to_string().contains("limit"), "{bad_limit}");

    let corrupt = from_excel_reader_with_options(std::io::Cursor::new(b"not a zip".to_vec()), ExcelOptions::new(), None, None).unwrap_err();
    assert!(corrupt.to_string().contains("Cannot read"), "{corrupt}");

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("data.xlsx");
    std::fs::write(&path, bytes).unwrap();
    let from_path = from_excel_with_options(&path, ExcelOptions::new().with_sheet_name("Other"), None, None).unwrap();
    assert_eq!(from_path.to_json(), json!({"data": [{"Name": "Only"}]}));
    assert_eq!(
        from_excel(&path, None, None, None)
            .unwrap()
            .get("data")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(2)
    );
}

#[test]
fn reader_adapters_match_string_versions() {
    let json = "[{\"name\": \"Pen\", \"total\": 12.5}]";
    assert_eq!(
        from_json_reader(std::io::Cursor::new(json.as_bytes()), None, None).unwrap(),
        from_json_str(json, None, None).unwrap()
    );

    let jsonl = "{\"a\": 1}\n{\"b\": 2}\n";
    assert_eq!(
        from_jsonl_reader(std::io::Cursor::new(jsonl.as_bytes()), None, None).unwrap(),
        from_jsonl_str(jsonl, None, None).unwrap()
    );

    let toon = "meta:\n  title: Reader\ndata[1]{a}:\n  1";
    let payload = from_toon_reader(std::io::Cursor::new(toon.as_bytes()), None, None).unwrap();
    assert_eq!(
        payload.get("meta").and_then(|meta| meta.get("title")).and_then(Value::as_str),
        Some("Reader")
    );

    let options = ReadOptions::new().with_delimiter(';');
    assert_eq!(options.delimiter, ';');
    assert!(options.limits.is_none());
    let payload = from_csv_reader_with_options(std::io::Cursor::new("name;total\nPen;1\nPencil;2\n"), None, None, options).unwrap();
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(2));

    let options = ReadOptions::default().with_limits(Limits::new(Some(2), None));
    assert_eq!(options.limits.and_then(|limits| limits.max_rows), Some(2));
    assert!(from_json_reader(Cursor::new([0xff]), None, None).is_err());
}

#[test]
fn reader_limits_fail_fast_and_validate_payload() {
    let csv = "name,total\nPen,1\nPencil,2\n";
    let options = ReadOptions::default().with_limits(Limits::new(Some(1), None));
    let error = from_csv_reader_with_options(Cursor::new(csv.as_bytes()), None, None, options).unwrap_err();
    assert!(error.to_string().contains("max_rows"), "{error}");

    let jsonl = "{\"a\": 1}\n{\"a\": 2}\n";
    let options = ReadOptions::default().with_limits(Limits::new(Some(1), None));
    let error = from_jsonl_reader_with_options(Cursor::new(jsonl.as_bytes()), None, None, options).unwrap_err();
    assert!(error.to_string().contains("max_rows"), "{error}");

    let options = ReadOptions::default().with_limits(Limits::new(None, Some(8)));
    let json_text = "[{\"a\": 1}, {\"a\": 2}]";
    let error = from_json_reader_with_options(Cursor::new(json_text.as_bytes()), None, None, options.clone()).unwrap_err();
    assert!(error.to_string().contains("max_bytes"), "{error}");
    let error = from_toon_reader_with_options(
        Cursor::new("meta:\n  title: TOON\ndata[1]{a}:\n  1".as_bytes()),
        None,
        None,
        options.clone(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("max_bytes"), "{error}");

    let options = ReadOptions::default().with_limits(Limits::new(Some(1), None));
    let nested = "[{\"a\": {\"b\": 1}}]";
    let error = from_json_reader_with_options(Cursor::new(nested.as_bytes()), None, None, options).unwrap_err();
    assert!(error.to_string().contains("max_rows"), "{error}");
}

#[test]
fn reader_limits_stop_before_consuming_everything() {
    use std::cell::Cell;
    use std::io::{BufReader, Cursor};
    use std::rc::Rc;

    struct CountingRead<R> {
        inner: R,
        read: Rc<Cell<usize>>,
    }

    impl<R: Read> Read for CountingRead<R> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buffer)?;
            self.read.set(self.read.get() + read);
            Ok(read)
        }
    }

    let rows: String = (0..10_000).map(|index| format!("{{\"a\": {index}}}\n")).collect();
    let total = rows.len();
    let read = Rc::new(Cell::new(0));
    let reader = CountingRead {
        inner: Cursor::new(rows.as_bytes()),
        read: Rc::clone(&read),
    };
    let options = ReadOptions::default().with_limits(Limits::new(Some(1), None));
    let error = from_jsonl_reader_with_options(BufReader::new(reader), None, None, options).unwrap_err();
    assert!(error.to_string().contains("max_rows"));
    assert!(read.get() < total, "read={} total={total}", read.get());

    let csv: String = format!("a\n{}", (0..10_000).map(|index| format!("{index}\n")).collect::<String>());
    let total = csv.len();
    let read = Rc::new(Cell::new(0));
    let reader = CountingRead {
        inner: Cursor::new(csv.as_bytes()),
        read: Rc::clone(&read),
    };
    let options = ReadOptions::default().with_limits(Limits::new(Some(1), None));
    let error = from_csv_reader_with_options(reader, None, None, options).unwrap_err();
    assert!(error.to_string().contains("max_rows"));
    assert!(read.get() < total, "read={} total={total}", read.get());
}

#[test]
fn schema_shape() {
    let schema = payload_schema();
    assert_eq!(schema["title"], "ReportPayload");
    assert!(schema["$defs"].get("MetaInfo").is_some());
    assert!(schema["$defs"]["MetaInfo"]["properties"].get("author").is_some());
    assert!(schema["$defs"]["MetaInfo"]["properties"].get("subject").is_some());
    assert!(schema["$defs"]["MetaInfo"]["properties"].get("keywords").is_some());
    assert!(schema["properties"].get("meta").is_some());
    assert!(schema["properties"].get("data").is_some());
}

#[test]
fn from_rows_validates_width() {
    let rows = vec![vec![Value::Int(1), Value::Int(2)]];
    assert!(from_rows(&["a".to_string()], &rows, None, None).is_err());
}

#[cfg(feature = "arrow")]
#[test]
fn arrow_batch_preserves_native_types() {
    use arrow::array::{Date32Array, Decimal128Array, Int64Array, StringArray, TimestampMillisecondArray};
    use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
    use std::sync::Arc;

    let schema = Arc::new(Schema::new(vec![
        Field::new("name", DataType::Utf8, false),
        Field::new("total", DataType::Int64, true),
        Field::new("amount", DataType::Decimal128(10, 2), true),
        Field::new("day", DataType::Date32, true),
        Field::new("at", DataType::Timestamp(TimeUnit::Millisecond, None), true),
    ]));
    let amount = Decimal128Array::from(vec![Some(1050i128), None])
        .with_precision_and_scale(10, 2)
        .unwrap();
    let batch = arrow::record_batch::RecordBatch::try_new(
        schema,
        vec![
            Arc::new(StringArray::from(vec!["A", "B"])),
            Arc::new(Int64Array::from(vec![Some(10), None])),
            Arc::new(amount),
            Arc::new(Date32Array::from(vec![Some(0), None])),
            Arc::new(TimestampMillisecondArray::from(vec![Some(0), None])),
        ],
    )
    .unwrap();
    let payload = from_arrow_batch(&batch, None, None).unwrap();
    assert_eq!(
        payload.to_json(),
        json!({"data": [
            {
                "name": "A",
                "total": 10,
                "amount": "10.50",
                "day": "1970-01-01",
                "at": "1970-01-01T00:00:00+00:00"
            },
            {"name": "B", "total": null, "amount": null, "day": null, "at": null}
        ]})
    );
}

#[cfg(feature = "arrow")]
#[test]
fn arrow_value_covers_wide_types() {
    use arrow::array::{
        BinaryArray, BooleanArray, Date64Array, FixedSizeListBuilder, Float32Array, Float64Array, Int16Array, Int32Array, Int32Builder,
        Int8Array, LargeBinaryArray, LargeListBuilder, LargeStringArray, ListBuilder, StringArray, StringDictionaryBuilder,
        StringViewArray, StructArray, TimestampMicrosecondArray, TimestampNanosecondArray, TimestampSecondArray, UInt16Array, UInt32Array,
        UInt64Array, UInt8Array,
    };
    use arrow::datatypes::{DataType, Field, Fields, Int32Type};
    use std::sync::Arc;

    fn check(array: &dyn arrow::array::Array, expected: Value, label: &str) {
        assert_eq!(arrow_value(array, 0), expected, "{label}");
    }

    check(&BooleanArray::from(vec![Some(true)]), Value::Bool(true), "bool");
    check(&Int8Array::from(vec![Some(-1)]), Value::Int(-1), "int8");
    check(&Int16Array::from(vec![Some(-2)]), Value::Int(-2), "int16");
    check(&Int32Array::from(vec![Some(-3)]), Value::Int(-3), "int32");
    check(&UInt8Array::from(vec![Some(1)]), Value::UInt(1), "uint8");
    check(&UInt16Array::from(vec![Some(2)]), Value::UInt(2), "uint16");
    check(&UInt32Array::from(vec![Some(3)]), Value::UInt(3), "uint32");
    check(&UInt64Array::from(vec![Some(4)]), Value::UInt(4), "uint64");
    check(&Float32Array::from(vec![Some(1.5f32)]), Value::Float(1.5), "float32");
    check(&Float64Array::from(vec![Some(2.5f64)]), Value::Float(2.5), "float64");
    check(
        &LargeStringArray::from(vec![Some("large")]),
        Value::String("large".into()),
        "large utf8",
    );
    check(&StringArray::from(vec![Some("plain")]), Value::String("plain".into()), "utf8");
    check(
        &StringViewArray::from(vec![Some("view")]),
        Value::String("view".into()),
        "utf8 view",
    );
    check(
        &BinaryArray::from(vec![Some(b"bin".as_slice())]),
        Value::String("Ymlu".into()),
        "binary",
    );
    check(
        &LargeBinaryArray::from(vec![Some(b"large".as_slice())]),
        Value::String("bGFyZ2U=".into()),
        "large binary",
    );
    check(
        &Date64Array::from(vec![Some(86_400_000)]),
        Value::Date(chrono::NaiveDate::from_ymd_opt(1970, 1, 2).unwrap()),
        "date64",
    );
    assert!(matches!(
        arrow_value(&TimestampSecondArray::from(vec![Some(0)]), 0),
        Value::DateTime(_)
    ));
    assert!(matches!(
        arrow_value(&TimestampMicrosecondArray::from(vec![Some(0)]), 0),
        Value::DateTime(_)
    ));
    assert!(matches!(
        arrow_value(&TimestampNanosecondArray::from(vec![Some(0)]), 0),
        Value::DateTime(_)
    ));

    let mut list = ListBuilder::new(Int32Builder::new());
    list.values().append_value(1);
    list.values().append_value(2);
    list.append(true);
    check(&list.finish(), Value::Array(vec![Value::Int(1), Value::Int(2)]), "list");

    let mut large = LargeListBuilder::new(Int32Builder::new());
    large.values().append_value(3);
    large.append(true);
    check(&large.finish(), Value::Array(vec![Value::Int(3)]), "large list");

    let mut fixed = FixedSizeListBuilder::new(Int32Builder::new(), 2);
    fixed.values().append_value(4);
    fixed.values().append_value(5);
    fixed.append(true);
    check(&fixed.finish(), Value::Array(vec![Value::Int(4), Value::Int(5)]), "fixed list");

    let fields = Fields::from(vec![Field::new("a", DataType::Int32, true)]);
    let structure = StructArray::new(fields, vec![Arc::new(Int32Array::from(vec![Some(7)]))], None);
    let expected = Value::Object(IndexMap::from([("a".to_string(), Value::Int(7))]));
    check(&structure, expected, "struct");

    let mut dictionary = StringDictionaryBuilder::<Int32Type>::new();
    dictionary.append("dict").unwrap();
    check(&dictionary.finish(), Value::String("dict".into()), "dictionary");

    check(&Int32Array::from(vec![None]), Value::Null, "null");
}

#[test]
fn validation_edges_and_multiple_arrow_batches() {
    assert!(from_csv_reader(std::io::Cursor::new(b"a,b\n1,2\n"), None, None, 'é').is_err());
    assert!(from_json_value(Value::from_json(json!({})), Some(&Value::from_json(json!(1))), None).is_err());

    #[cfg(feature = "arrow")]
    {
        use arrow::array::Int32Array;
        use arrow::datatypes::{DataType, Field, Schema};
        use std::sync::Arc;

        let schema = Arc::new(Schema::new(vec![Field::new("a", DataType::Int32, true)]));
        let first =
            arrow::record_batch::RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(Int32Array::from(vec![Some(1)]))]).unwrap();
        let second = arrow::record_batch::RecordBatch::try_new(schema, vec![Arc::new(Int32Array::from(vec![Some(2)]))]).unwrap();
        let payload = from_arrow(&[first, second], None, None).unwrap();
        assert_eq!(payload.to_json(), json!({"data": [{"a": 1}, {"a": 2}]}));
    }
}

#[cfg(feature = "sqlite")]
#[test]
fn sqlite_path_adapter_opens_files() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sales.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE sales (name TEXT); INSERT INTO sales VALUES ('A');")
        .unwrap();
    drop(connection);
    let payload = from_sqlite(&path, "SELECT name FROM sales", None, None).unwrap();
    assert_eq!(payload.to_json(), json!({"data": [{"name": "A"}]}));
    assert!(from_sqlite(&path, "SELECT * FROM missing", None, None).is_err());
}

#[cfg(feature = "duckdb")]
#[test]
fn duckdb_path_adapter_and_wide_types() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sales.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE wide (
                tiny TINYINT, small SMALLINT, normal INTEGER, huge HUGEINT,
                utiny UTINYINT, usmall USMALLINT, unormal UINTEGER, ubig UBIGINT,
                real32 FLOAT, blob BLOB, sec TIMESTAMP_S, ms TIMESTAMP_MS, ns TIMESTAMP_NS
            );
            INSERT INTO wide VALUES (
                1, 2, 3, 4, 5, 6, 7, 8, 1.5, 'bin',
                TIMESTAMP '2024-01-02 03:04:05', TIMESTAMP '2024-01-02 03:04:05',
                TIMESTAMP '2024-01-02 03:04:05'
            );",
        )
        .unwrap();
    drop(connection);
    let payload = from_duckdb(&path, Some("SELECT * FROM wide"), None, None).unwrap();
    let row = &payload.get("data").and_then(Value::as_array).unwrap()[0];
    assert_eq!(row.get("tiny"), Some(&Value::Int(1)));
    assert_eq!(row.get("small"), Some(&Value::Int(2)));
    assert_eq!(row.get("huge"), Some(&Value::Int(4)));
    assert_eq!(row.get("utiny"), Some(&Value::UInt(5)));
    assert_eq!(row.get("usmall"), Some(&Value::UInt(6)));
    assert_eq!(row.get("unormal"), Some(&Value::UInt(7)));
    assert_eq!(row.get("ubig"), Some(&Value::UInt(8)));
    assert_eq!(row.get("real32"), Some(&Value::Float(1.5)));
    assert_eq!(row.get("blob").and_then(Value::as_str), Some("Ymlu"));
    assert!(matches!(row.get("sec"), Some(Value::DateTime(_))));
    assert!(from_duckdb(&path, Some("SELECT * FROM missing"), None, None).is_err());
}

#[cfg(feature = "polars")]
#[test]
fn polars_dataframe_builds_payload() {
    use polars::prelude::*;
    let dataframe = df!(
        "name" => &["A", "B"],
        "total" => &[Some(10i64), None],
        "ratio" => &[Some(1.5f64), None]
    )
    .unwrap();
    let payload = from_polars(&dataframe, None, None).unwrap();
    assert_eq!(
        payload.to_json(),
        json!({"data": [
            {"name": "A", "total": 10, "ratio": 1.5},
            {"name": "B", "total": null, "ratio": null}
        ]})
    );
}

#[cfg(feature = "polars")]
#[test]
fn polars_any_value_conversion_covers_scalar_types() {
    use polars::prelude::{AnyValue, TimeUnit};
    assert_eq!(any_value_to_value(AnyValue::Null), Value::Null);
    assert_eq!(any_value_to_value(AnyValue::Boolean(true)), Value::Bool(true));
    assert_eq!(any_value_to_value(AnyValue::Int8(1)), Value::Int(1));
    assert_eq!(any_value_to_value(AnyValue::Int16(2)), Value::Int(2));
    assert_eq!(any_value_to_value(AnyValue::Int32(3)), Value::Int(3));
    assert_eq!(any_value_to_value(AnyValue::Int64(4)), Value::Int(4));
    assert_eq!(any_value_to_value(AnyValue::UInt8(5)), Value::UInt(5));
    assert_eq!(any_value_to_value(AnyValue::UInt16(6)), Value::UInt(6));
    assert_eq!(any_value_to_value(AnyValue::UInt32(7)), Value::UInt(7));
    assert_eq!(any_value_to_value(AnyValue::UInt64(8)), Value::UInt(8));
    assert_eq!(any_value_to_value(AnyValue::Float32(1.5)), Value::Float(1.5));
    assert_eq!(any_value_to_value(AnyValue::Float64(2.5)), Value::Float(2.5));
    assert_eq!(any_value_to_value(AnyValue::String("x")), Value::String("x".into()));
    assert_eq!(any_value_to_value(AnyValue::Binary(&[1, 2])), Value::String("AQI=".into()));
    assert!(matches!(any_value_to_value(AnyValue::Date(19724)), Value::Date(_)));
    assert!(matches!(
        any_value_to_value(AnyValue::Datetime(0, TimeUnit::Milliseconds, None)),
        Value::DateTime(_)
    ));
    assert_eq!(
        any_value_to_value(AnyValue::Duration(1500, TimeUnit::Milliseconds)),
        Value::Int(1500)
    );
    assert_eq!(
        any_value_to_value(AnyValue::Time(3_723_000_000_000)),
        Value::String("01:02:03.000000000".into())
    );
    assert!(matches!(any_value_to_value(AnyValue::Decimal(12345, 10, 2)), Value::Decimal(_)));
    assert!(matches!(
        any_value_to_value(AnyValue::Int128(i128::from(i64::MAX) + 1)),
        Value::String(_)
    ));
    assert!(matches!(
        any_value_to_value(AnyValue::UInt128(u128::from(u64::MAX) + 1)),
        Value::String(_)
    ));
}

#[cfg(feature = "polars")]
#[test]
fn polars_any_value_conversion_covers_remaining_variants() {
    use polars::prelude::{AnyValue, NamedFrom, Series, TimeUnit};
    assert_eq!(
        any_value_to_value(AnyValue::StringOwned("owned".into())),
        Value::String("owned".into())
    );
    let series = Series::new("list".into(), &[1i32, 2]);
    assert_eq!(
        any_value_to_value(AnyValue::List(series)),
        Value::Array(vec![Value::Int(1), Value::Int(2)])
    );
    assert!(matches!(
        any_value_to_value(AnyValue::Datetime(0, TimeUnit::Nanoseconds, None)),
        Value::DateTime(_)
    ));
    assert!(matches!(
        any_value_to_value(AnyValue::Datetime(0, TimeUnit::Microseconds, None)),
        Value::DateTime(_)
    ));
    assert_eq!(
        any_value_to_value(AnyValue::Duration(1_500_000, TimeUnit::Microseconds)),
        Value::Int(1_500)
    );
    assert_eq!(
        any_value_to_value(AnyValue::Duration(1_500_000_000, TimeUnit::Nanoseconds)),
        Value::Int(1_500)
    );
}

#[cfg(feature = "duckdb")]
#[test]
fn duckdb_connection_builds_payload() {
    let connection = duckdb::Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE sales (name VARCHAR, total DECIMAL(10,2), sold_on DATE);\
             INSERT INTO sales VALUES ('A', 10.50, DATE '2024-01-02'), ('B', NULL, NULL);",
        )
        .unwrap();
    let payload = from_duckdb_connection(
        &connection,
        Some("SELECT name, total, sold_on FROM sales ORDER BY name"),
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        payload.to_json(),
        json!({"data": [
            {"name": "A", "total": "10.50", "sold_on": "2024-01-02"},
            {"name": "B", "total": null, "sold_on": null}
        ]})
    );
    assert!(from_duckdb_connection(&connection, None, None, None).is_err());
}

#[cfg(feature = "sqlite")]
#[test]
fn sqlite_connection_builds_payload() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE sales (name TEXT, total REAL);\
             INSERT INTO sales VALUES ('A', 10.5), ('B', NULL);",
        )
        .unwrap();
    let payload = from_sqlite_connection(&connection, "SELECT name, total FROM sales ORDER BY name", None, None).unwrap();
    assert_eq!(
        payload.to_json(),
        json!({"data": [
            {"name": "A", "total": 10.5},
            {"name": "B", "total": null}
        ]})
    );
    assert!(from_sqlite_connection(&connection, "  ", None, None).is_err());
}
#[cfg(feature = "xml")]
#[test]
fn xml_records_keep_fields_and_attributes() {
    let xml = "<rows><row id=\"1\"><name>Pen</name><total>12.5</total></row><row id=\"2\"><name>Pencil</name></row></rows>";
    let payload = from_xml_str(xml, None, None, Some("row")).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("@id"), Some(&Value::Int(1)));
    assert_eq!(rows[0].get("name").and_then(Value::as_str), Some("Pen"));
    assert_eq!(rows[0].get("total").and_then(Value::as_f64), Some(12.5));
    assert!(rows[1].get("total").is_none());
    assert!(from_xml_str("<!DOCTYPE x><x/>", None, None, None).is_err());
    assert!(from_xml_str("<x><y></x>", None, None, None).is_err());

    let plain = from_xml_str_with_options(xml, None, None, XmlOptions::new().with_coerce(false)).unwrap();
    let first = plain.get("data").and_then(Value::as_array).and_then(|rows| rows.first()).unwrap();
    assert_eq!(first.get("@id"), Some(&Value::String("1".to_string())));
    assert_eq!(first.get("total"), Some(&Value::String("12.5".to_string())));

    let reader = from_xml_reader(Cursor::new(xml.as_bytes()), None, None, Some("row")).unwrap();
    assert_eq!(reader, payload);
    let filtered = from_xml_reader_with_options(
        Cursor::new("<report><row><a>1</a></row><other><b>2</b></other></report>".as_bytes()),
        None,
        None,
        XmlOptions::new().with_record_tag("row"),
    )
    .unwrap();
    assert_eq!(filtered.to_json(), json!({"data": [{"a": 1}]}));
    let error = from_xml_reader_with_options(Cursor::new(b"<report><row>".as_slice()), None, None, XmlOptions::new()).unwrap_err();
    assert!(error.to_string().contains("Invalid XML"), "{error}");

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("data.xml");
    std::fs::write(&path, xml).unwrap();
    let from_path = from_xml_with_options(&path, None, None, XmlOptions::new().with_record_tag("row")).unwrap();
    assert_eq!(from_path, payload);
}

#[test]
fn markdown_tables_coerce_escaped_cells_and_errors() {
    let text = "# Report\n\n| Name | Qty | Note |\n| --- | ---: | :---: |\n| Pen | 2 | ok |\n| Book | 3 | a \\| b |\n\nSecond table:\n\n| Code | Value |\n| --- | --- |\n| X | 1.5 |\n";
    let payload = from_markdown_str(text, None, None, 0, true).unwrap();
    assert_eq!(
        payload.to_json(),
        json!({"data": [
            {"Name": "Pen", "Qty": 2, "Note": "ok"},
            {"Name": "Book", "Qty": 3, "Note": "a | b"}
        ]})
    );
    let second = from_markdown_str(text, None, None, 1, true).unwrap();
    assert_eq!(second.to_json(), json!({"data": [{"Code": "X", "Value": 1.5}]}));
    let plain = from_markdown_str(text, None, None, 0, false).unwrap();
    let first = plain.get("data").and_then(Value::as_array).and_then(|rows| rows.first()).unwrap();
    assert_eq!(first.get("Qty"), Some(&Value::String("2".to_string())));

    let duplicate = from_markdown_str("| A | A | |\n| --- | --- | --- |\n| 1 |\n", None, None, 0, true).unwrap();
    assert_eq!(duplicate.to_json(), json!({"data": [{"A": 1, "A (2)": null, "column_3": null}]}));

    let meta = Value::from_json(json!({"title": "T"}));
    let with_meta = from_markdown_str("| A |\n| --- |\n| x |\n", Some(&meta), None, 0, true).unwrap();
    assert_eq!(
        with_meta.get("meta").and_then(|meta| meta.get("title")).and_then(Value::as_str),
        Some("T")
    );

    assert!(from_markdown_str("no tables here\n", None, None, 0, true)
        .unwrap_err()
        .to_string()
        .contains("No Markdown table"));
    assert!(from_markdown_str("| A |\n| --- |\n| x |\n", None, None, 3, true)
        .unwrap_err()
        .to_string()
        .contains("out of range"));
    let options = ReadOptions::new().with_limits(Limits::new(Some(1), None));
    assert!(from_markdown_reader_with_options(Cursor::new(text.as_bytes()), None, None, 0, true, options).is_err());

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("table.md");
    std::fs::write(&path, text).unwrap();
    let from_file = from_markdown(&path, None, None, 0, true).unwrap();
    assert_eq!(from_file.get("data").and_then(Value::as_array).map(Vec::len), Some(2));
    assert!(from_markdown(directory.path().join("missing.md"), None, None, 0, true).is_err());
    let reader = from_markdown_reader(Cursor::new(text.as_bytes()), None, None, 0, true).unwrap();
    assert_eq!(reader, from_file);
}

#[test]
fn reader_delimiters_byte_limits_and_xml_defaults_cover_edges() {
    let directory = tempfile::tempdir().unwrap();
    let csv_path = directory.path().join("data.csv");
    std::fs::write(&csv_path, "a,b\n1,2\n").unwrap();
    let error = from_csv(&csv_path, None, None, 'é').unwrap_err();
    assert!(error.to_string().contains("delimiter"), "{error}");
    assert!(from_csv_reader(Cursor::new(b"a,b\n1,2\n"), None, None, 'é').is_err());
    let options = ReadOptions::new().with_limits(Limits::new(None, Some(4)));
    let error = from_jsonl_reader_with_options(Cursor::new(b"{\"a\": 1}\n"), None, None, options).unwrap_err();
    assert!(error.to_string().contains("max_bytes"), "{error}");
    assert!(from_json_reader_with_options(Cursor::new(b"[{\"a\": 1}]"), None, None, ReadOptions::default()).is_ok());

    #[cfg(feature = "xml")]
    {
        let xml = "<rows><row id=\"1\"><name>Pen</name></row></rows>";
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("data.xml");
        std::fs::write(&path, xml).unwrap();
        let payload = from_xml(&path, None, None, Some("row")).unwrap();
        assert_eq!(payload.to_json(), json!({"data": [{"@id": 1, "name": "Pen"}]}));
        let error = from_xml_reader_with_options(Cursor::new([0xff, 0xfe]), None, None, XmlOptions::default()).unwrap_err();
        assert!(error.to_string().contains("UTF-8"), "{error}");
        let error = from_xml_str_with_options(
            "<rows><row><a>1</a></row></rows>",
            None,
            None,
            XmlOptions::new().with_record_tag("missing"),
        )
        .unwrap();
        assert_eq!(error.to_json(), json!({"data": []}));
    }
}

#[cfg(all(feature = "excel", feature = "xlsx"))]
#[test]
fn excel_date_cells_and_short_data_rows() {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.write_string(0, 0, "name").unwrap();
    sheet.write_string(0, 1, "when").unwrap();
    sheet.write_string(1, 0, "Pen").unwrap();
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    sheet
        .write_datetime_with_format(1, 1, ExcelDateTime::from_ymd(2024, 1, 2).unwrap(), &date_format)
        .unwrap();
    sheet.write_string(2, 0, "Short").unwrap();
    let bytes = workbook.save_to_buffer().unwrap();
    let payload = from_excel_reader(Cursor::new(bytes), None, None, None).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert!(matches!(rows[0].get("when"), Some(Value::DateTime(_))));
    assert_eq!(rows[1].get("when"), Some(&Value::Null));
}
