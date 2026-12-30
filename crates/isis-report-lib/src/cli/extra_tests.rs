use super::*;

#[test]
fn payload_helpers_cover_formats_and_errors() {
    let directory = tempfile::tempdir().unwrap();
    let json = directory.path().join("in.json");
    std::fs::write(&json, r#"[{"a": 1}]"#).unwrap();
    let payload = load_payload(&json, "json", ',').unwrap();
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
    std::fs::write(&json, r#"{"meta": {"title": "T"}, "data": []}"#).unwrap();
    assert!(load_payload(&json, "json", ',').unwrap().get("meta").is_some());
    std::fs::write(&json, "42").unwrap();
    assert!(load_payload(&json, "json", ',').is_err());
    std::fs::write(&json, "{").unwrap();
    assert!(load_payload(&json, "json", ',').is_err());
    assert!(load_payload(&directory.path().join("missing.json"), "json", ',').is_err());

    let csv = directory.path().join("in.csv");
    std::fs::write(&csv, "a,b\n1,2\n").unwrap();
    assert!(load_payload(&csv, "csv", ',').unwrap().get("data").is_some());
    let toon = directory.path().join("in.toon");
    std::fs::write(&toon, "meta:\n  title: T\ndata[1]:\n  - a: 1").unwrap();
    assert!(load_payload(&toon, "toon", ',').unwrap().get("meta").is_some());
    assert!(load_payload(&json, "unknown", ',').is_err());
}

#[test]
fn locale_limits_and_delimiters() {
    let mut payload = Value::from_json(serde_json::json!({"meta": {"title": "T"}, "data": []}));
    apply_locale(&mut payload, Some("en-US"));
    assert_eq!(
        payload.get("meta").and_then(|meta| meta.get("locale")).and_then(Value::as_str),
        Some("en-US")
    );
    apply_locale(&mut payload, None);

    assert_eq!(limits_from_args(false, None, None).unwrap(), None);
    let limits = limits_from_args(false, Some(2), Some(3)).unwrap().unwrap();
    assert_eq!(limits.max_rows, Some(2));
    assert_eq!(limits.max_bytes, Some(3));
    assert!(limits_from_args(true, Some(1), None).is_err());

    assert_eq!(first_delimiter(",").unwrap(), ',');
    assert!(first_delimiter("").is_err());
    assert!(first_delimiter(";;").is_err());
}

#[test]
fn output_format_detection_and_read_text() {
    let directory = tempfile::tempdir().unwrap();
    let text = directory.path().join("x.txt");
    std::fs::write(&text, "hello").unwrap();
    assert_eq!(read_text(&text, "File").unwrap(), "hello");
    assert!(read_text(&directory.path().join("missing"), "File").is_err());

    for (explicit, expected) in [
        (OutputFormat::Pdf, "pdf"),
        (OutputFormat::Xlsx, "xlsx"),
        (OutputFormat::Csv, "csv"),
        (OutputFormat::Html, "html"),
        (OutputFormat::Text, "text"),
        (OutputFormat::Markdown, "markdown"),
        (OutputFormat::Json, "json"),
        (OutputFormat::Jsonl, "jsonl"),
        (OutputFormat::Parquet, "parquet"),
    ] {
        assert_eq!(detect_output_format(&explicit, None, "html").unwrap(), expected);
    }
    assert_eq!(
        detect_output_format(&OutputFormat::Auto, Some(Path::new("x.htm")), "html").unwrap(),
        "html"
    );
    assert_eq!(
        detect_output_format(&OutputFormat::Auto, Some(Path::new("x.txt")), "html").unwrap(),
        "text"
    );
    assert_eq!(detect_output_format(&OutputFormat::Auto, None, "csv").unwrap(), "csv");
    assert!(detect_output_format(&OutputFormat::Auto, Some(Path::new("x.bin")), "html").is_err());
}

#[test]
fn input_format_detection_covers_extensions_and_explicit_values() {
    for (path, expected) in [
        ("x.json", "json"),
        ("x.JSON", "json"),
        ("x.jsonl", "jsonl"),
        ("x.toon", "toon"),
        ("x.csv", "csv"),
        ("x.md", "markdown"),
        ("x.markdown", "markdown"),
    ] {
        assert_eq!(detect_input_format(Path::new(path), &InputFormat::Auto).unwrap(), expected);
    }
    for (explicit, expected) in [
        (InputFormat::Json, "json"),
        (InputFormat::Jsonl, "jsonl"),
        (InputFormat::Toon, "toon"),
        (InputFormat::Csv, "csv"),
        (InputFormat::Markdown, "markdown"),
    ] {
        assert_eq!(detect_input_format(Path::new("x.unknown"), &explicit).unwrap(), expected);
    }
    assert!(detect_input_format(Path::new("x.unknown"), &InputFormat::Auto).is_err());
    assert!(detect_input_format(Path::new("x"), &InputFormat::Auto).is_err());
}

#[test]
fn output_format_detection_covers_all_extensions() {
    for (path, expected) in [
        ("x.pdf", "pdf"),
        ("x.xlsx", "xlsx"),
        ("x.csv", "csv"),
        ("x.html", "html"),
        ("x.HTM", "html"),
        ("x.txt", "text"),
        ("x.md", "markdown"),
        ("x.markdown", "markdown"),
        ("x.json", "json"),
        ("x.jsonl", "jsonl"),
        ("x.parquet", "parquet"),
    ] {
        assert_eq!(
            detect_output_format(&OutputFormat::Auto, Some(Path::new(path)), "html").unwrap(),
            expected
        );
    }
    assert_eq!(detect_output_format(&OutputFormat::Auto, None, "html").unwrap(), "html");
    assert!(detect_output_format(&OutputFormat::Auto, Some(Path::new("x")), "html").is_err());
}

#[test]
fn jsonl_payloads_and_invalid_lines() {
    let directory = tempfile::tempdir().unwrap();
    let jsonl = directory.path().join("in.jsonl");
    std::fs::write(&jsonl, "{\"a\": 1}\n\n{\"a\": 2}\n").unwrap();
    let payload = load_payload(&jsonl, "jsonl", ',').unwrap();
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(2));
    std::fs::write(&jsonl, "{\"a\": 1}\nnot-json\n").unwrap();
    assert!(load_payload(&jsonl, "jsonl", ',').is_err());
}

#[test]
fn generate_default_paths_and_export_flags() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"CLI Report"},"data":[{"name":"A","total":1234.5},{"name":"B","total":2}]}"#,
    )
    .unwrap();

    assert_eq!(
        run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "text"]),
        0
    );
    assert!(directory.path().join("payload.txt").exists());

    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "html",
            "--inline-css"
        ]),
        0
    );
    let html = std::fs::read_to_string(directory.path().join("payload.html")).unwrap();
    assert!(html.contains("CLI Report"));

    let csv = directory.path().join("report.csv");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--output",
            csv.to_str().unwrap(),
            "--bom",
            "--delimiter",
            ";",
            "--locale",
            "en-US"
        ]),
        0
    );
    let bytes = std::fs::read(&csv).unwrap();
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("A"));
    assert!(text.contains("1,234.50"));

    assert_eq!(
        run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "csv", "--unlimited"]),
        0
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--max-rows",
            "1"
        ]),
        2
    );
}

#[test]
fn generate_markdown_and_json_exports() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"CLI Report"},"data":[{"name":"A","total":1234.5},{"name":"B","total":2}]}"#,
    )
    .unwrap();
    assert_eq!(
        run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "markdown"]),
        0
    );
    let markdown = std::fs::read_to_string(directory.path().join("payload.md")).unwrap();
    assert!(markdown.starts_with("# CLI Report\n"), "{markdown}");
    assert!(markdown.contains("| --- |"), "{markdown}");
    assert!(markdown.contains("1.234,50"), "{markdown}");

    let json_output = directory.path().join("report.json");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "json",
            "--output",
            json_output.to_str().unwrap()
        ]),
        0
    );
    let document: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json_output).unwrap()).unwrap();
    assert_eq!(document["meta"]["title"], "CLI Report");
    assert_eq!(document["tables"][0]["rows"][0]["name"], "A");

    let jsonl_output = directory.path().join("report.jsonl");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "jsonl",
            "--output",
            jsonl_output.to_str().unwrap()
        ]),
        0
    );
    let jsonl_text = std::fs::read_to_string(&jsonl_output).unwrap();
    let first: serde_json::Value = serde_json::from_str(jsonl_text.lines().next().unwrap()).unwrap();
    assert_eq!(first["meta"]["title"], "CLI Report");
}

#[test]
fn generate_reads_jsonl_toon_and_csv_inputs() {
    let directory = tempfile::tempdir().unwrap();
    let jsonl = directory.path().join("in.jsonl");
    std::fs::write(&jsonl, "{\"a\": 1}\n{\"a\": 2}\n").unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            jsonl.to_str().unwrap(),
            "--format",
            "csv",
            "--output",
            directory.path().join("jsonl.csv").to_str().unwrap()
        ]),
        0
    );

    let toon = directory.path().join("in.toon");
    std::fs::write(&toon, "meta:\n  title: T\ndata[1]:\n  - a: 1").unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            toon.to_str().unwrap(),
            "--format",
            "text",
            "--output",
            directory.path().join("toon.txt").to_str().unwrap()
        ]),
        0
    );

    let csv = directory.path().join("in.csv");
    std::fs::write(&csv, "a;b\n1;2\n").unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            csv.to_str().unwrap(),
            "--input-format",
            "csv",
            "--delimiter",
            ";",
            "--format",
            "csv",
            "--output",
            directory.path().join("csv.csv").to_str().unwrap()
        ]),
        0
    );

    let markdown = directory.path().join("in.md");
    std::fs::write(&markdown, "# T\n\n| Name | Qty |\n| --- | ---: |\n| Pen | 2 |\n").unwrap();
    let markdown_csv = directory.path().join("markdown.csv");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            markdown.to_str().unwrap(),
            "--format",
            "csv",
            "--output",
            markdown_csv.to_str().unwrap()
        ]),
        0
    );
    let text = std::fs::read_to_string(&markdown_csv).unwrap();
    assert!(text.contains("Name,Qty") && text.contains("Pen,2"), "{text}");
}

#[test]
fn generate_rejects_bad_inputs_and_delimiters() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"data":[]}"#).unwrap();

    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            directory.path().join("x.unknown").to_str().unwrap(),
            "--format",
            "csv"
        ]),
        2
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--delimiter",
            "",
            "--format",
            "csv"
        ]),
        2
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--output",
            directory.path().join("x.bin").to_str().unwrap()
        ]),
        2
    );
    assert_eq!(
        run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--max-rows", "1", "--unlimited"]),
        2
    );

    let invalid = directory.path().join("invalid.json");
    std::fs::write(&invalid, "{").unwrap();
    assert_eq!(
        run_with_args(&["isis-report", "generate", invalid.to_str().unwrap(), "--format", "csv"]),
        2
    );
}

#[test]
fn render_text_and_invalid_formats() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1}]}"#).unwrap();

    assert_eq!(
        run_with_args(&["isis-report", "render", input.to_str().unwrap(), "--format", "text"]),
        0
    );
    let text = directory.path().join("rendered.txt");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "render",
            input.to_str().unwrap(),
            "--format",
            "text",
            "--output",
            text.to_str().unwrap()
        ]),
        0
    );
    assert!(std::fs::read_to_string(&text).unwrap().contains("T"));
    assert_eq!(
        run_with_args(&["isis-report", "render", input.to_str().unwrap(), "--format", "csv"]),
        2
    );
    assert_eq!(
        run_with_args(&["isis-report", "render", directory.path().join("x.unknown").to_str().unwrap()]),
        2
    );
}

#[test]
fn schema_and_keygen_paths() {
    let directory = tempfile::tempdir().unwrap();
    let schema = directory.path().join("schema.json");
    assert_eq!(run_with_args(&["isis-report", "schema", "--output", schema.to_str().unwrap()]), 0);
    assert!(std::fs::read_to_string(&schema).unwrap().contains("properties"));

    let key = directory.path().join("key.bin");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "keygen",
            "--kind",
            "hmac",
            "--output",
            key.to_str().unwrap(),
            "--public-out",
            directory.path().join("public.bin").to_str().unwrap()
        ]),
        2
    );

    assert_eq!(run_with_args(&["isis-report", "keygen", "--kind", "hmac"]), 2);
    assert_eq!(run_with_args(&["isis-report", "generate"]), 2);
    assert_eq!(run_with_args(&["isis-report", "generate", "x.json", "--format", "bogus"]), 2);
}

#[cfg(feature = "sign")]
#[test]
fn ed25519_keygen_writes_both_keys() {
    let directory = tempfile::tempdir().unwrap();
    let private = directory.path().join("private.pem");
    let public = directory.path().join("public.pem");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "keygen",
            "--kind",
            "ed25519",
            "--output",
            private.to_str().unwrap(),
            "--public-out",
            public.to_str().unwrap()
        ]),
        0
    );
    assert!(!std::fs::read(&private).unwrap().is_empty());
    assert!(!std::fs::read(&public).unwrap().is_empty());
}

#[test]
fn sign_default_output_and_verify_json_failure() {
    let directory = tempfile::tempdir().unwrap();
    let key = directory.path().join("key.bin");
    assert_eq!(
        run_with_args(&["isis-report", "keygen", "--kind", "hmac", "--output", key.to_str().unwrap()]),
        0
    );
    let pdf = directory.path().join("report.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\ntrailer\n%%EOF\n").unwrap();
    assert_eq!(
        run_with_args(&["isis-report", "sign", pdf.to_str().unwrap(), "--key-file", key.to_str().unwrap()]),
        0
    );
    let signed = directory.path().join("report.signed.pdf");
    assert!(signed.exists());
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "verify",
            signed.to_str().unwrap(),
            "--key-file",
            key.to_str().unwrap()
        ]),
        0
    );

    std::fs::write(&signed, b"not a signed pdf").unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "verify",
            signed.to_str().unwrap(),
            "--key-file",
            key.to_str().unwrap(),
            "--json"
        ]),
        1
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "verify",
            signed.to_str().unwrap(),
            "--key-file",
            key.to_str().unwrap()
        ]),
        1
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "sign",
            directory.path().join("missing.pdf").to_str().unwrap(),
            "--key-file",
            key.to_str().unwrap()
        ]),
        2
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "verify",
            signed.to_str().unwrap(),
            "--key-file",
            directory.path().join("missing-key").to_str().unwrap()
        ]),
        2
    );
}

#[cfg(feature = "xlsx")]
#[test]
fn generate_xlsx_to_default_and_explicit_paths() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1}]}"#).unwrap();
    assert_eq!(
        run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "xlsx"]),
        0
    );
    assert!(directory.path().join("payload.xlsx").exists());

    let output = directory.path().join("explicit.xlsx");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "xlsx",
            "--output",
            output.to_str().unwrap()
        ]),
        0
    );
    assert_eq!(&std::fs::read(&output).unwrap()[..2], b"PK");

    let reproducible = directory.path().join("reproducible.xlsx");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "xlsx",
            "--reproducible",
            "--output",
            reproducible.to_str().unwrap()
        ]),
        0
    );
    assert_eq!(&std::fs::read(&reproducible).unwrap()[..2], b"PK");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--reproducible"
        ]),
        2
    );
}

#[test]
fn stdio_detection_and_payload_readers() {
    assert!(detect_input_format(Path::new("-"), &InputFormat::Auto).is_err());
    assert_eq!(detect_input_format(Path::new("-"), &InputFormat::Jsonl).unwrap(), "jsonl");
    assert_eq!(
        detect_output_format(&OutputFormat::Auto, Some(Path::new("-")), "html").unwrap(),
        "html"
    );

    let payload = load_payload_reader(std::io::Cursor::new("{\"a\":1}\n"), "jsonl", ',', None).unwrap();
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
    let payload = load_payload_reader(std::io::Cursor::new("[{\"a\":1}]"), "json", ',', None).unwrap();
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
    let payload = load_payload_reader(std::io::Cursor::new("a,b\n1,2\n"), "csv", ',', None).unwrap();
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
    let payload = load_payload_reader(std::io::Cursor::new("data[1]{a}:\n  1"), "toon", ',', None).unwrap();
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
    assert!(load_payload_reader(std::io::Cursor::new("{}"), "unknown", ',', None).is_err());

    let limits = Limits::new(Some(1), None);
    let error = load_payload_reader(std::io::Cursor::new("{\"a\":1}\n{\"a\":2}\n"), "jsonl", ',', Some(limits)).unwrap_err();
    assert!(error.to_string().contains("max_rows"), "{error}");

    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("out.txt");
    write_output(&output, b"hello", "text").unwrap();
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "hello");
    assert!(write_output(Path::new("-"), b"%PDF", "pdf").is_err());
}
#[test]
fn parses_render_interactive() {
    let parsed = parse_from(["isis-report", "render", "in.json", "--interactive"]).unwrap();
    match parsed.cli.command {
        Command::Render(args) => assert!(args.interactive),
        _ => panic!("expected the render command"),
    }
}
#[test]
fn parses_serve_flags() {
    let parsed = parse_from(["isis-report", "serve", "in.json", "--watch", "--port", "0", "--open"]).unwrap();
    match parsed.cli.command {
        Command::Serve(args) => {
            assert!(args.watch);
            assert!(args.open);
            assert_eq!(args.port, 0);
        }
        _ => panic!("expected the serve command"),
    }
}

#[test]
fn init_scaffolds_a_project() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("project");
    let path = target.to_str().unwrap();
    assert_eq!(run_with_args(&["isis-report", "init", path]), 0);
    assert!(target.join("payload.json").exists());
    assert!(target.join("templates").join("report.jinja").exists());
    assert!(target.join("README.md").exists());
    assert_eq!(run_with_args(&["isis-report", "init", path]), 2);
    assert_eq!(run_with_args(&["isis-report", "init", path, "--force"]), 0);
}

#[test]
fn init_from_csv_infers_payload_and_samples() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("sales_data.csv");
    std::fs::write(
        &source,
        "product,qty,total,active\nPen,2,12.5,true\nPencil,4,3.0,false\nNotebook,1,9.75,true\n",
    )
    .unwrap();
    let target = directory.path().join("project");
    let target_path = target.to_str().unwrap();
    let source_path = source.to_str().unwrap();
    assert_eq!(
        run_with_args(&["isis-report", "init", target_path, "--from", source_path, "--sample-rows", "2"]),
        0
    );
    let payload: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(target.join("payload.json")).unwrap()).unwrap();
    assert_eq!(payload["meta"]["title"], "Sales Data");
    assert_eq!(payload["meta"]["locale"], "pt-BR");
    assert_eq!(payload["layout"]["product"]["label"], "Product");
    assert_eq!(payload["layout"]["product"]["format_mask"], "str");
    assert_eq!(payload["layout"]["qty"]["format_mask"], "int");
    assert_eq!(payload["layout"]["qty"]["alignment"], "right");
    assert_eq!(payload["layout"]["total"]["format_mask"], "float");
    assert_eq!(payload["layout"]["active"]["format_mask"], "bool");
    assert_eq!(payload["data"].as_array().unwrap().len(), 2);
    assert_eq!(payload["data"][0]["product"], "Pen");
    let readme = std::fs::read_to_string(target.join("README.md")).unwrap();
    assert!(readme.contains("sales_data.csv"));
    assert!(readme.contains("2 of 3 rows"));
    assert!(target.join("templates").join("report.jinja").exists());

    let payload_path = target.join("payload.json");
    assert_eq!(
        run_with_args(&["isis-report", "validate", payload_path.to_str().unwrap(), "--json"]),
        0
    );
    assert_eq!(run_with_args(&["isis-report", "init", target_path, "--from", source_path]), 2);
    assert_eq!(
        run_with_args(&["isis-report", "init", target_path, "--from", source_path, "--force"]),
        0
    );

    let unsupported = directory.path().join("data.txt");
    std::fs::write(&unsupported, "a\n1\n").unwrap();
    let unsupported_target = directory.path().join("unsupported");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "init",
            unsupported_target.to_str().unwrap(),
            "--from",
            unsupported.to_str().unwrap()
        ]),
        2
    );
}

#[cfg(feature = "parquet")]
#[test]
fn init_from_parquet_infers_payload() {
    use std::sync::Arc;

    use arrow::array::{BooleanArray, Int64Array, StringArray};
    use arrow::datatypes::{DataType as ArrowType, Field, Schema};
    use arrow::record_batch::RecordBatch;
    use parquet::arrow::ArrowWriter;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("orders.parquet");
    let schema = Arc::new(Schema::new(vec![
        Field::new("customer", ArrowType::Utf8, false),
        Field::new("qty", ArrowType::Int64, false),
        Field::new("active", ArrowType::Boolean, false),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(vec!["ACME", "Beta"])),
            Arc::new(Int64Array::from(vec![2, 4])),
            Arc::new(BooleanArray::from(vec![true, false])),
        ],
    )
    .unwrap();
    let file = std::fs::File::create(&source).unwrap();
    let mut writer = ArrowWriter::try_new(file, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();

    let target = directory.path().join("project");
    assert_eq!(
        run_with_args(&["isis-report", "init", target.to_str().unwrap(), "--from", source.to_str().unwrap()]),
        0
    );
    let payload: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(target.join("payload.json")).unwrap()).unwrap();
    assert_eq!(payload["meta"]["title"], "Orders");
    assert_eq!(payload["layout"]["customer"]["format_mask"], "str");
    assert_eq!(payload["layout"]["qty"]["format_mask"], "int");
    assert_eq!(payload["layout"]["active"]["format_mask"], "bool");
    assert_eq!(payload["data"].as_array().unwrap().len(), 2);
}

#[cfg(all(feature = "excel", feature = "xlsx"))]
#[test]
fn init_from_excel_infers_payload_and_sheet() {
    use rust_xlsxwriter::Workbook;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("ledger.xlsx");
    let mut workbook = Workbook::new();
    let notes = workbook.add_worksheet();
    notes.set_name("Notes").unwrap();
    notes.write_string(0, 0, "ignored").unwrap();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Orders").unwrap();
    sheet.write_string(0, 0, "product").unwrap();
    sheet.write_string(0, 1, "qty").unwrap();
    sheet.write_string(0, 2, "total").unwrap();
    sheet.write_string(1, 0, "Pen").unwrap();
    sheet.write_number(1, 1, 2.0).unwrap();
    sheet.write_number(1, 2, 12.5).unwrap();
    sheet.write_string(2, 0, "Pencil").unwrap();
    sheet.write_number(2, 1, 4.0).unwrap();
    sheet.write_number(2, 2, 3.0).unwrap();
    workbook.save(&source).unwrap();

    let target = directory.path().join("project");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "init",
            target.to_str().unwrap(),
            "--from",
            source.to_str().unwrap(),
            "--sheet",
            "Orders",
            "--sample-rows",
            "1"
        ]),
        0
    );
    let payload: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(target.join("payload.json")).unwrap()).unwrap();
    assert_eq!(payload["meta"]["title"], "Ledger");
    assert_eq!(payload["layout"]["product"]["format_mask"], "str");
    assert_eq!(payload["layout"]["qty"]["format_mask"], "float");
    assert_eq!(payload["layout"]["total"]["format_mask"], "float");
    assert_eq!(payload["data"].as_array().unwrap().len(), 1);
    assert_eq!(payload["data"][0]["product"], "Pen");
}

#[test]
fn serve_helpers_reload_and_escape() {
    let html = inject_reload("<html><body>x</body></html>");
    assert!(html.contains("<script>"), "{html}");
    assert!(html.ends_with("</body></html>"), "{html}");
    assert_eq!(escape_html("<a&\"b>"), "&lt;a&amp;&quot;b&gt;");
    let args = ServeArgs {
        input: PathBuf::from("missing.json"),
        host: "127.0.0.1".to_string(),
        port: 0,
        open: false,
        watch: true,
        input_format: InputFormat::Auto,
        locale: None,
        inline_css: false,
        delimiter: ",".to_string(),
        template_dir: None,
        template_name: "tabular.jinja".to_string(),
    };
    assert_eq!(watch_version(&args), 0);
}
#[test]
fn unified_diff_splits_hunks() {
    assert_eq!(unified_diff("a\nb\n", "a\nb\n", 3, "l", "r"), "");
    let left = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n";
    let right = "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nK\nl\n";
    let diff = unified_diff(left, right, 1, "l", "r");
    assert!(diff.contains("--- l"), "{diff}");
    assert_eq!(diff.matches("@@").count(), 4, "{diff}");
    assert!(diff.contains("-b") && diff.contains("+B"), "{diff}");
    assert!(diff.contains("-k") && diff.contains("+K"), "{diff}");
    assert!(!diff.contains("-c"), "{diff}");
}

#[test]
fn diff_command_compares_rendered_output() {
    let directory = tempfile::tempdir().unwrap();
    let left = directory.path().join("a.json");
    let right = directory.path().join("b.json");
    std::fs::write(
        &left,
        r#"{"meta": {"title": "A"}, "layout": {"x": {"label": "X"}}, "data": [{"x": 1}]}"#,
    )
    .unwrap();
    std::fs::write(
        &right,
        r#"{"meta": {"title": "B"}, "layout": {"x": {"label": "X"}}, "data": [{"x": 1}]}"#,
    )
    .unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "diff",
            left.to_str().unwrap(),
            right.to_str().unwrap(),
            "--format",
            "csv"
        ]),
        1
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "diff",
            left.to_str().unwrap(),
            left.to_str().unwrap(),
            "--format",
            "csv"
        ]),
        0
    );
    for format in ["markdown", "json", "jsonl"] {
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "diff",
                left.to_str().unwrap(),
                right.to_str().unwrap(),
                "--format",
                format
            ]),
            1,
            "{format}"
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "diff",
                left.to_str().unwrap(),
                left.to_str().unwrap(),
                "--format",
                format
            ]),
            0,
            "{format}"
        );
    }
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "diff",
            left.to_str().unwrap(),
            right.to_str().unwrap(),
            "--format",
            "xlsx"
        ]),
        2
    );
}

#[test]
fn diff_render_formats_cover_markdown_and_json() {
    let payload = Value::from_json(serde_json::json!({"meta": {"title": "A"}, "data": [{"x": 1}]}));
    let markdown = render_diff_input(&payload, "markdown", ',').unwrap();
    assert!(markdown.starts_with("# A\n"), "{markdown}");
    assert!(markdown.contains("| --- |") && markdown.contains("| 1 |"), "{markdown}");
    let json_text = render_diff_input(&payload, "json", ',').unwrap();
    let document: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!(document["meta"]["title"], "A");
    assert_eq!(document["tables"][0]["rows"][0]["x"], 1);
    let jsonl = render_diff_input(&payload, "jsonl", ',').unwrap();
    let lines: Vec<serde_json::Value> = jsonl.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(lines[0]["meta"]["title"], "A");
    assert!(lines.iter().any(|line| line.get("table").is_some()), "{jsonl}");
    assert!(render_diff_input(&payload, "nope", ',').is_err());
}
#[test]
fn structure_command_dumps_the_tree() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/assets/gallery/board_pack-ua.pdf");
    assert_eq!(run_with_args(&["isis-report", "structure", path, "--json"]), 0);
}

#[test]
fn validate_command_reports_a_summary() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"T"},"layout":{"a":{"label":"A"}},"data":[{"a":1},{"a":2}]}"#,
    )
    .unwrap();
    assert_eq!(run_with_args(&["isis-report", "validate", input.to_str().unwrap()]), 0);
    assert_eq!(run_with_args(&["isis-report", "validate", input.to_str().unwrap(), "--json"]), 0);
    let invalid = directory.path().join("invalid.json");
    std::fs::write(&invalid, r#"{"data":"nope"}"#).unwrap();
    assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap()]), 2);
    assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap(), "--json"]), 1);
    assert_eq!(
        run_with_args(&["isis-report", "validate", input.to_str().unwrap(), "--max-rows", "1"]),
        2
    );
}

#[test]
fn validate_command_checks_templates_and_json_exit_codes() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"T"},"layout":{"a":{"label":"A"}},"data":[{"a":1},{"a":2}]}"#,
    )
    .unwrap();
    let templates = directory.path().join("templates");
    std::fs::create_dir_all(&templates).unwrap();
    std::fs::write(templates.join("good.jinja"), "{{ dataset.groups | length }}").unwrap();
    std::fs::write(templates.join("bad.jinja"), "{{ mystery }}{{ dataset.groups }}").unwrap();
    std::fs::write(templates.join("broken.jinja"), "{% if %}").unwrap();
    let input_path = input.to_str().unwrap();
    let template_dir = templates.to_str().unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "validate",
            input_path,
            "--template-dir",
            template_dir,
            "--template-name",
            "good.jinja"
        ]),
        0
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "validate",
            input_path,
            "--template-dir",
            template_dir,
            "--template-name",
            "bad.jinja"
        ]),
        1
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "validate",
            input_path,
            "--template-dir",
            template_dir,
            "--template-name",
            "bad.jinja",
            "--json"
        ]),
        1
    );
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "validate",
            input_path,
            "--template-dir",
            template_dir,
            "--template-name",
            "broken.jinja",
            "--json"
        ]),
        1
    );

    let invalid = directory.path().join("invalid.json");
    std::fs::write(&invalid, r#"{"data":"nope"}"#).unwrap();
    assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap(), "--json"]), 1);
    assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap()]), 2);
}

#[cfg(feature = "parquet")]
#[test]
fn generate_parquet_output() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1,"b":"x"},{"a":2,"b":null}]}"#).unwrap();
    let output = directory.path().join("report.parquet");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "parquet",
            "--output",
            output.to_str().unwrap()
        ]),
        0
    );
    let bytes = std::fs::read(&output).unwrap();
    assert!(bytes.starts_with(b"PAR1"));
    let payload = crate::inputs::from_parquet(&output, None, None).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("a"), Some(&Value::Int(1)));
    assert_eq!(rows[0].get("b").and_then(Value::as_str), Some("x"));
    assert_eq!(rows[1].get("b"), Some(&Value::Null));
}

#[cfg(feature = "xlsx")]
#[test]
fn generate_xlsx_cli_options() {
    use std::io::Read;

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"T","sub_title":"S"},"layout":{"a":{"label":"A"},"trend":{"label":"Trend","format_mask":"sparkline"},"orders":{"order":{"label":"Order","format_mask":"int"},"total":{"label":"Total","format_mask":"float","aggregate":"sum"}}},"data":[{"a":1,"trend":[1,2,3],"orders":[{"order":1,"total":10},{"order":2,"total":20}]}]}"#,
    )
    .unwrap();
    let output = directory.path().join("options.xlsx");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "xlsx",
            "--excel-table",
            "--totals-formula",
            "--merge-title",
            "--native-sparklines",
            "--output",
            output.to_str().unwrap()
        ]),
        0
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(&output).unwrap())).unwrap();
    let mut sheet = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut sheet)
        .unwrap();
    assert!(sheet.contains(r#"ref="A1:D1""#), "{sheet}");
    assert!(sheet.contains(r#"ref="A2:D2""#), "{sheet}");
    assert!(sheet.contains("SUBTOTAL(109,D4:D5)"), "{sheet}");
    assert!(sheet.contains("x14:sparklineGroups"), "{sheet}");
    assert!(sheet.contains("tableParts"), "{sheet}");
    assert!(archive.by_name("xl/tables/table1.xml").is_ok());

    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--excel-table"
        ]),
        2
    );
}

#[test]
fn skill_command_writes_the_bundled_skill() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("SKILL.md");
    assert_eq!(run_with_args(&["isis-report", "skill", "--output", output.to_str().unwrap()]), 0);
    let text = std::fs::read_to_string(&output).unwrap();
    assert_eq!(text, crate::agent_skill());
    assert!(text.starts_with("---\nname: isis-report\n"), "{text}");
    assert_eq!(run_with_args(&["isis-report", "skill"]), 0);
    assert_eq!(run_with_args(&["isis-report", "skill", "--output", "missing/dir/SKILL.md"]), 2);
}

#[cfg(feature = "barcode")]
#[test]
fn qr_command_renders_svg_and_validates_options() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("qr.svg");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "qr",
            "hello",
            "--scale",
            "2",
            "--border",
            "1",
            "--dark",
            "#123456",
            "--light",
            "#ffffff",
            "--error",
            "h",
            "--output",
            output.to_str().unwrap()
        ]),
        0
    );
    let svg = std::fs::read_to_string(&output).unwrap();
    assert!(svg.starts_with("<svg"), "{svg}");
    assert!(svg.contains("aria-label=\"QR code\""), "{svg}");
    assert!(svg.contains("fill=\"#123456\""), "{svg}");
    assert!(svg.contains("width=\"46\" height=\"46\""), "{svg}");

    let alias = directory.path().join("alias.svg");
    assert_eq!(
        run_with_args(&["isis-report", "barcode", "hello", "--output", alias.to_str().unwrap()]),
        0
    );
    assert!(std::fs::read_to_string(&alias).unwrap().starts_with("<svg"));

    assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--scale", "0"]), 2);
    assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--error", "x"]), 2);
    assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--dark", "bad color;"]), 2);
    assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--border", "-1"]), 2);
}

#[test]
fn chart_command_renders_svg() {
    let directory = tempfile::tempdir().unwrap();
    let spec = directory.path().join("spec.json");
    let output = directory.path().join("chart.svg");
    std::fs::write(
        &spec,
        r#"{"kind": "bullet", "labels": ["Revenue"], "values": [80], "targets": [100]}"#,
    )
    .unwrap();
    assert_eq!(
        run_with_args(&["isis-report", "chart", spec.to_str().unwrap(), "--output", output.to_str().unwrap()]),
        0
    );
    let svg = std::fs::read_to_string(&output).unwrap();
    assert!(
        svg.starts_with("<svg") && svg.contains("<line") && svg.contains("Bullet chart: Revenue"),
        "{svg}"
    );

    let invalid = directory.path().join("invalid.json");
    std::fs::write(&invalid, r#"[1, 2, 3]"#).unwrap();
    assert_eq!(run_with_args(&["isis-report", "chart", invalid.to_str().unwrap()]), 2);
    assert_eq!(run_with_args(&["isis-report", "chart", spec.to_str().unwrap()]), 0);
    let broken = directory.path().join("broken.json");
    std::fs::write(&broken, "{bad").unwrap();
    assert_eq!(run_with_args(&["isis-report", "chart", broken.to_str().unwrap()]), 2);
}

#[test]
fn init_error_paths_and_readme_notes() {
    let directory = tempfile::tempdir().unwrap();
    let empty = directory.path().join("empty.csv");
    std::fs::write(&empty, "name,total\n").unwrap();
    let target = directory.path().join("empty-project");
    assert_eq!(
        run_with_args(&["isis-report", "init", target.to_str().unwrap(), "--from", empty.to_str().unwrap()]),
        2
    );
    let unsupported = directory.path().join("data.txt");
    std::fs::write(&unsupported, "a\n1\n").unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "init",
            target.to_str().unwrap(),
            "--from",
            unsupported.to_str().unwrap()
        ]),
        2
    );
    let csv = directory.path().join("rows.csv");
    std::fs::write(&csv, "name,total\nA,1\n").unwrap();
    let sample_target = directory.path().join("sample-project");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "init",
            sample_target.to_str().unwrap(),
            "--from",
            csv.to_str().unwrap(),
            "--sample-rows",
            "0"
        ]),
        0
    );
    let readme = std::fs::read_to_string(sample_target.join("README.md")).unwrap();
    assert!(readme.contains("layout inferred; no sample rows included"), "{readme}");
}

#[cfg(feature = "pdf")]
#[test]
fn cli_covers_dispatch_and_pdf_option_errors() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"T","locale":"en-US"},"layout":{"a":{"label":"A","format_mask":"int"}},"data":[{"a":1}]}"#,
    )
    .unwrap();
    let input_path = input.to_str().unwrap();
    let output = directory.path().join("report.pdf");
    let output_path = output.to_str().unwrap();

    assert_eq!(run_attachments_from(["isis-report", "attachments", "--help"]), 0);
    assert_eq!(run_attachments_from(["isis-report", "attachments", "bogus"]), 2);
    assert_eq!(
        run_attachments_from(["isis-report", "attachments", "extract", "missing.pdf", "--name", "x"]),
        1
    );

    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input_path,
            "--format",
            "pdf",
            "--factur-x-level",
            "basic",
            "-o",
            output_path
        ]),
        2
    );
    let invoice = directory.path().join("invoice.xml");
    std::fs::write(&invoice, "<rsm:CrossIndustryInvoice/>").unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input_path,
            "--format",
            "pdf",
            "--pdf-a",
            "2b",
            "--factur-x",
            invoice.to_str().unwrap(),
            "-o",
            output_path
        ]),
        2
    );
    let password_var = "ISIS_REPORT_CLI_EDGE_ENCRYPT_PASSWORD";
    std::env::set_var(password_var, "secret");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input_path,
            "--format",
            "pdf",
            "--pdf-a",
            "2b",
            "--user-password-env",
            password_var,
            "-o",
            output_path
        ]),
        2
    );
    std::env::remove_var(password_var);

    let pdf = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/assets/gallery/board_pack-ua.pdf");
    let pdf_password = "ISIS_REPORT_CLI_EDGE_PDF_PASSWORD";
    std::env::set_var(pdf_password, "secret");
    assert_eq!(run_with_args(&["isis-report", "structure", pdf]), 0);
    assert_eq!(
        run_with_args(&["isis-report", "structure", pdf, "--json", "--password-env", pdf_password]),
        0
    );
    assert_eq!(run_with_args(&["isis-report", "inspect", pdf]), 0);
    assert_eq!(
        run_with_args(&["isis-report", "inspect", pdf, "--json", "--password-env", pdf_password]),
        0
    );
    std::env::remove_var(pdf_password);

    assert_eq!(
        run_with_args(&["isis-report", "serve", input_path, "--host", "256.256.256.256", "--port", "0"]),
        2
    );
    assert_eq!(run_with_args(&["isis-report", "man"]), 0);
    assert_eq!(run_attachments_from(["isis-report", "attachments"]), 2);
}

#[cfg(feature = "pdf")]
#[test]
fn read_env_password_rejects_non_unicode() {
    use std::ffi::OsString;

    let variable = "ISIS_REPORT_CLI_EDGE_NON_UNICODE_PASSWORD";
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::env::set_var(variable, OsString::from_vec(vec![0xff]));
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        std::env::set_var(variable, OsString::from_wide(&[0xD800]));
    }
    #[cfg(any(unix, windows))]
    {
        let error = read_env_password(variable, "PDF").unwrap_err();
        assert!(error.to_string().contains("not valid Unicode"), "{error}");
        std::env::remove_var(variable);
    }
}

#[test]
fn init_helpers_cover_empty_layouts_and_dates() {
    assert_eq!(infer_init_layout(&[]).as_object().unwrap().len(), 0);
    let rows = vec![Value::Object(IndexMap::from([(
        "when".to_string(),
        Value::Date(chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap()),
    )]))];
    let layout = infer_init_layout(&rows);
    assert_eq!(
        layout
            .get("when")
            .and_then(|field| field.get("format_mask"))
            .and_then(Value::as_str),
        Some("date")
    );
    assert_eq!(init_title(Path::new("---.csv")), "Report");
}
