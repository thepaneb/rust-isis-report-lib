//! End-to-end checks that spawn the real `isis-report` binary.

#![cfg(all(feature = "cli", not(target_arch = "wasm32")))]

use std::io::Write;
use std::process::{Command, Stdio};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_isis-report")
}

fn payload_file(directory: &tempfile::TempDir) -> std::path::PathBuf {
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"CLI Report","locale":"en-US"},"data":[{"name":"A","total":10.5}]}"#,
    )
    .unwrap();
    input
}

#[cfg(feature = "pdf")]
fn pdf_with_attachment(path: &std::path::Path, name: &str, data: &[u8]) {
    use lopdf::{dictionary, Document, Object, Stream};

    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
    });
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    let stream_id = document.add_object(Stream::new(
        dictionary! {
            "Type" => "EmbeddedFile",
            "Subtype" => Object::Name(b"text/csv".to_vec()),
            "Params" => Object::Dictionary(dictionary! { "Size" => data.len() as i64 }),
        },
        data.to_vec(),
    ));
    let filespec_id = document.add_object(dictionary! {
        "Type" => "Filespec",
        "F" => Object::string_literal(name),
        "UF" => Object::string_literal(name),
        "AFRelationship" => Object::Name(b"Data".to_vec()),
        "EF" => Object::Dictionary(dictionary! { "F" => Object::Reference(stream_id) }),
    });
    document.catalog_mut().unwrap().set(
        "Names",
        Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal(name),
                    Object::Reference(filespec_id),
                ],
            }),
        }),
    );
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[cfg(feature = "pdf")]
fn encrypt_pdf_file(path: &std::path::Path, user: &str, owner: &str) {
    use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
    use lopdf::encryption::{EncryptionState, EncryptionVersion};
    use lopdf::Permissions;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    let mut document = lopdf::Document::load(path).unwrap();
    let file_key = [9u8; 32];
    let crypt_filters: BTreeMap<Vec<u8>, Arc<dyn CryptFilter>> =
        BTreeMap::from([(b"StdCF".to_vec(), Arc::new(Aes256CryptFilter) as Arc<dyn CryptFilter>)]);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters,
        file_encryption_key: &file_key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner,
        user_password: user,
        permissions: Permissions::all(),
    })
    .unwrap();
    document.encrypt(&state).unwrap();
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn binary_generates_csv_and_renders_html() {
    let directory = tempfile::tempdir().unwrap();
    let input = payload_file(&directory);

    let csv = directory.path().join("report.csv");
    let output = Command::new(binary())
        .args([
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--output",
            csv.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("report.csv"));
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.contains("CLI Report"), "{text}");
    assert!(text.contains("A,10.5"), "{text}");

    let html = directory.path().join("report.html");
    let output = Command::new(binary())
        .args([
            "render",
            input.to_str().unwrap(),
            "--format",
            "html",
            "--output",
            html.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let text = std::fs::read_to_string(&html).unwrap();
    assert!(text.contains("CLI Report"), "{text}");
    assert!(text.contains("10.5"), "{text}");
}

#[cfg(feature = "pdf")]
#[test]
fn binary_rejects_an_invalid_pdf_backend_from_the_environment() {
    let directory = tempfile::tempdir().unwrap();
    let input = payload_file(&directory);
    let output_path = directory.path().join("report.pdf");
    let output = Command::new(binary())
        .env("ISIS_REPORT_PDF_BACKEND", "pagedjs")
        .args([
            "generate",
            input.to_str().unwrap(),
            "--format",
            "pdf",
            "--output",
            output_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Invalid PDF backend"), "{stderr}");
    assert!(!output_path.exists());
}

#[cfg(feature = "pdf")]
#[test]
#[ignore = "requires a local Chromium/Chrome installation"]
fn binary_encrypts_pdf_with_env_passwords() {
    let directory = tempfile::tempdir().unwrap();
    let input = payload_file(&directory);
    let output = directory.path().join("encrypted.pdf");
    let result = Command::new(binary())
        .env("ISIS_REPORT_TEST_USER_PW", "user")
        .env("ISIS_REPORT_TEST_OWNER_PW", "owner")
        .args([
            "generate",
            input.to_str().unwrap(),
            "--format",
            "pdf",
            "--user-password-env",
            "ISIS_REPORT_TEST_USER_PW",
            "--owner-password-env",
            "ISIS_REPORT_TEST_OWNER_PW",
            "--permissions",
            "print,copy",
            "--output",
            output.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(result.status.success(), "stderr: {}", String::from_utf8_lossy(&result.stderr));
    let bytes = std::fs::read(&output).unwrap();
    let document = lopdf::Document::load_mem(&bytes).unwrap();
    assert!(document.is_encrypted());
    for password in ["user", "owner"] {
        let decrypted = lopdf::Document::load_mem_with_options(&bytes, lopdf::LoadOptions::with_password(password)).unwrap();
        assert!(decrypted.catalog().is_ok());
        assert!(!decrypted.get_pages().is_empty());
    }
    assert!(lopdf::Document::load_mem_with_options(&bytes, lopdf::LoadOptions::with_password("wrong")).is_err());
}

#[cfg(feature = "pdf")]
#[test]
fn binary_lists_and_extracts_attachments() {
    let directory = tempfile::tempdir().unwrap();
    let pdf = directory.path().join("with-attachment.pdf");
    let data = b"a,b\n1,2\n";
    pdf_with_attachment(&pdf, "data.csv", data);

    let output = Command::new(binary())
        .args(["attachments", "list", pdf.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("data.csv"), "{text}");
    assert!(text.contains("text/csv"), "{text}");
    assert!(text.contains(&data.len().to_string()), "{text}");

    let output = Command::new(binary())
        .args(["attachments", "list", pdf.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(listed[0]["name"], "data.csv");
    assert_eq!(listed[0]["mime_type"], "text/csv");
    assert_eq!(listed[0]["size"], data.len());

    let out = directory.path().join("extracted.csv");
    let output = Command::new(binary())
        .args([
            "attachments",
            "extract",
            pdf.to_str().unwrap(),
            "--name",
            "data.csv",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(std::fs::read(&out).unwrap(), data);

    let output = Command::new(binary())
        .args(["attachments", "extract", pdf.to_str().unwrap(), "--name", "data.csv", "-o", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, data);

    let output = Command::new(binary())
        .args(["attachments", "extract", pdf.to_str().unwrap(), "--name", "missing.txt"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
}

#[cfg(feature = "pdf")]
#[test]
fn binary_inspects_and_signs_an_encrypted_pdf() {
    let directory = tempfile::tempdir().unwrap();
    let pdf = directory.path().join("encrypted.pdf");
    pdf_with_attachment(&pdf, "data.csv", b"a,b\n1,2\n");
    encrypt_pdf_file(&pdf, "user-pw", "owner-pw");

    let output = Command::new(binary()).args(["inspect", pdf.to_str().unwrap()]).output().unwrap();
    assert_eq!(output.status.code(), Some(2), "stderr: {}", String::from_utf8_lossy(&output.stderr));

    let output = Command::new(binary())
        .env("ISIS_REPORT_TEST_INSPECT_PW", "user-pw")
        .args([
            "inspect",
            pdf.to_str().unwrap(),
            "--password-env",
            "ISIS_REPORT_TEST_INSPECT_PW",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(info["encrypted"], true);
    assert_eq!(info["version"], 5);
    assert_eq!(info["revision"], 6);

    let output = Command::new(binary())
        .env("ISIS_REPORT_TEST_INSPECT_PW", "wrong")
        .args(["inspect", pdf.to_str().unwrap(), "--password-env", "ISIS_REPORT_TEST_INSPECT_PW"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));

    let text_output = Command::new(binary())
        .env("ISIS_REPORT_TEST_INSPECT_PW", "owner-pw")
        .args(["inspect", pdf.to_str().unwrap(), "--password-env", "ISIS_REPORT_TEST_INSPECT_PW"])
        .output()
        .unwrap();
    assert!(text_output.status.success());
    let text = String::from_utf8_lossy(&text_output.stdout);
    assert!(text.contains("Encrypted: yes"), "{text}");
    assert!(text.contains("Permissions:"), "{text}");

    let key = directory.path().join("key.bin");
    let output = Command::new(binary())
        .args(["keygen", "--kind", "hmac", "--output", key.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let signed = directory.path().join("signed.pdf");
    let output = Command::new(binary())
        .args([
            "sign",
            pdf.to_str().unwrap(),
            "--key-file",
            key.to_str().unwrap(),
            "-o",
            signed.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let output = Command::new(binary())
        .args(["verify", signed.to_str().unwrap(), "--key-file", key.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let verified: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(verified["valid"], true);
}

#[cfg(feature = "pdf")]
#[test]
fn binary_reads_encrypted_attachments_with_a_password() {
    let directory = tempfile::tempdir().unwrap();
    let pdf = directory.path().join("encrypted-attachment.pdf");
    let data = b"secret,value\n1,2\n";
    pdf_with_attachment(&pdf, "secret.csv", data);
    encrypt_pdf_file(&pdf, "user-pw", "owner-pw");

    let output = Command::new(binary())
        .args(["attachments", "list", pdf.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));

    let output = Command::new(binary())
        .env("ISIS_REPORT_TEST_ATTACHMENT_PW", "user-pw")
        .args([
            "attachments",
            "list",
            pdf.to_str().unwrap(),
            "--password-env",
            "ISIS_REPORT_TEST_ATTACHMENT_PW",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("secret.csv"));

    let out = directory.path().join("secret.csv");
    let output = Command::new(binary())
        .env("ISIS_REPORT_TEST_ATTACHMENT_PW", "owner-pw")
        .args([
            "attachments",
            "extract",
            pdf.to_str().unwrap(),
            "--name",
            "secret.csv",
            "--password-env",
            "ISIS_REPORT_TEST_ATTACHMENT_PW",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(std::fs::read(&out).unwrap(), data);
}

#[test]
fn binary_publishes_the_payload_schema() {
    let output = Command::new(binary()).arg("schema").output().unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let schema: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(schema["title"], "ReportPayload");
    assert!(schema["properties"].get("meta").is_some());
    assert!(schema["properties"].get("sections").is_some());
}

#[test]
fn binary_reports_invalid_input_with_exit_code_two() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("broken.json");
    std::fs::write(&input, "{ not json").unwrap();
    let output = Command::new(binary())
        .args(["generate", input.to_str().unwrap(), "--format", "csv"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("isis-report: error:"), "stderr: {stderr}");
}

#[test]
fn binary_csv_flags_bom_locale_and_max_rows() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"T","locale":"pt-BR"},"layout":{"n":{"label":"N","format_mask":"float"}},"data":[{"n":1234.5},{"n":2}]}"#,
    )
    .unwrap();

    let csv = directory.path().join("report.csv");
    let output = Command::new(binary())
        .args([
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--bom",
            "--locale",
            "en-US",
            "--output",
            csv.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let bytes = std::fs::read(&csv).unwrap();
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "{bytes:?}");
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("1,234.50"), "{text}");

    let output = Command::new(binary())
        .args([
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--max-rows",
            "1",
            "--output",
            directory.path().join("too-many.csv").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("max_rows"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn binary_renders_text_inline_css_and_custom_templates() {
    let directory = tempfile::tempdir().unwrap();
    let input = payload_file(&directory);

    let text = directory.path().join("report.txt");
    let output = Command::new(binary())
        .args([
            "render",
            input.to_str().unwrap(),
            "--format",
            "text",
            "--output",
            text.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let text = std::fs::read_to_string(&text).unwrap();
    assert!(text.contains("CLI Report"), "{text}");
    assert!(text.contains("A"), "{text}");

    let inline = directory.path().join("inline.html");
    let output = Command::new(binary())
        .args([
            "render",
            input.to_str().unwrap(),
            "--format",
            "html",
            "--inline-css",
            "--output",
            inline.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let inline = std::fs::read_to_string(&inline).unwrap();
    assert!(!inline.contains("var("), "{inline}");

    let templates = directory.path().join("templates");
    std::fs::create_dir(&templates).unwrap();
    std::fs::write(templates.join("custom.jinja"), "<html><body>CUSTOM:{{ meta.title }}</body></html>").unwrap();
    let custom = directory.path().join("custom.html");
    let output = Command::new(binary())
        .args([
            "render",
            input.to_str().unwrap(),
            "--format",
            "html",
            "--template-dir",
            templates.to_str().unwrap(),
            "--template-name",
            "custom.jinja",
            "--output",
            custom.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(std::fs::read_to_string(&custom).unwrap().contains("CUSTOM:CLI Report"));
}

#[test]
fn binary_reads_jsonl_and_writes_schema_files() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("data.jsonl");
    std::fs::write(&input, "{\"name\":\"A\",\"total\":1}\n\n{\"name\":\"B\",\"total\":2}\n").unwrap();
    let csv = directory.path().join("data.csv");
    let output = Command::new(binary())
        .args([
            "generate",
            input.to_str().unwrap(),
            "--input-format",
            "jsonl",
            "--format",
            "csv",
            "--output",
            csv.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.contains("A") && text.contains("B"), "{text}");

    let schema_path = directory.path().join("schema.json");
    let output = Command::new(binary())
        .args(["schema", "--output", schema_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let schema: serde_json::Value = serde_json::from_slice(&std::fs::read(&schema_path).unwrap()).unwrap();
    assert_eq!(schema["title"], "ReportPayload");
}

#[test]
fn binary_reports_its_version() {
    let output = Command::new(binary()).arg("--version").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("isis-report"), "{stdout}");
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")), "{stdout}");
}

#[cfg(feature = "sign")]
#[test]
fn binary_keygen_ed25519_writes_public_key() {
    let directory = tempfile::tempdir().unwrap();
    let private = directory.path().join("private.pem");
    let public = directory.path().join("public.pem");
    let output = Command::new(binary())
        .args([
            "keygen",
            "--kind",
            "ed25519",
            "--output",
            private.to_str().unwrap(),
            "--public-out",
            public.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(std::fs::read_to_string(&private).unwrap().contains("PRIVATE KEY"));
    assert!(std::fs::read_to_string(&public).unwrap().contains("PUBLIC KEY"));
}

#[cfg(feature = "pdf")]
#[test]
#[ignore = "requires a local Chromium/Chrome installation"]
fn binary_generates_pdf_with_header_footer_allowed_hosts_and_debug() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("pdf-payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"CLI Report","locale":"en-US"},"layout":{"company":{"label":"Company","format_mask":"str"},"orders":{"order":{"label":"Code","format_mask":"int"}}},"data":[{"company":"ACME","orders":[{"order":750}]}]}"#,
    )
    .unwrap();
    let header = directory.path().join("header.html");
    let footer = directory.path().join("footer.html");
    std::fs::write(&header, "<!doctype html><html><body>Header</body></html>").unwrap();
    std::fs::write(&footer, "<!doctype html><html><body>Footer</body></html>").unwrap();
    let output_pdf = directory.path().join("report.pdf");
    let debug = directory.path().join("debug");

    let output = Command::new(binary())
        .args([
            "generate",
            input.to_str().unwrap(),
            "--format",
            "pdf",
            "--output",
            output_pdf.to_str().unwrap(),
            "--page-format",
            "Letter",
            "--header-template",
            header.to_str().unwrap(),
            "--footer-template",
            footer.to_str().unwrap(),
            "--allowed-hosts",
            "example.com",
            "--debug-dir",
            debug.to_str().unwrap(),
            "--pdf-ua",
            "--pdf-a",
            "2b",
            "--author",
            "CLI Author",
            "--subject",
            "CLI Subject",
            "--keywords",
            "cli,test",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let pdf = std::fs::read(&output_pdf).unwrap();
    assert!(pdf.starts_with(b"%PDF-"), "not a PDF");
    for name in ["report.html", "report.png", "trace.json"] {
        assert!(debug.join(name).exists(), "missing debug artifact {name}");
    }

    let debug_html = std::fs::read_to_string(debug.join("report.html")).unwrap();
    assert!(debug_html.contains("<caption>CLI Report</caption>"), "{debug_html}");
    assert!(debug_html.contains("scope=\"col\""), "{debug_html}");

    let document = lopdf::Document::load_mem(&pdf).unwrap();
    let catalog = document.catalog().unwrap();
    assert!(catalog.has(b"StructTreeRoot"));
    assert!(catalog
        .get(b"MarkInfo")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Marked")
        .unwrap()
        .as_bool()
        .unwrap());
    assert!(catalog
        .get(b"ViewerPreferences")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"DisplayDocTitle")
        .unwrap()
        .as_bool()
        .unwrap());
    let metadata_reference = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
    let stream = document.get_object(metadata_reference).unwrap().as_stream().unwrap();
    let xmp = String::from_utf8(stream.content.clone()).unwrap();
    assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
    assert!(xmp.contains("<pdfaid:part>2</pdfaid:part>"));
    assert!(xmp.contains("<pdfaid:conformance>B</pdfaid:conformance>"));
    let intents = catalog.get(b"OutputIntents").unwrap().as_array().unwrap();
    assert_eq!(intents.len(), 1);
    let intent = match &intents[0] {
        lopdf::Object::Reference(id) => document.get_object(*id).unwrap().as_dict().unwrap(),
        object => object.as_dict().unwrap(),
    };
    assert_eq!(intent.get(b"S").unwrap().as_name().unwrap(), b"GTS_PDFA1");
    let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
    assert_eq!(
        String::from_utf8_lossy(info.get(b"Author").unwrap().as_str().unwrap()),
        "CLI Author"
    );
    assert_eq!(
        String::from_utf8_lossy(info.get(b"Subject").unwrap().as_str().unwrap()),
        "CLI Subject"
    );
    assert_eq!(
        String::from_utf8_lossy(info.get(b"Keywords").unwrap().as_str().unwrap()),
        "cli,test"
    );
    let audit = isis_report_lib::audit_pdf_fonts(&pdf).unwrap();
    assert!(audit.all_embedded(), "missing font files: {audit:?}");
}

#[cfg(feature = "pdf")]
#[test]
#[ignore = "requires a local Chromium/Chrome installation"]
fn binary_generates_pdfa3_with_attachment() {
    let directory = tempfile::tempdir().unwrap();
    let input = payload_file(&directory);
    let attachment = directory.path().join("data.csv");
    std::fs::write(&attachment, b"a,b\n1,2\n").unwrap();
    let output_pdf = directory.path().join("report.pdf");

    let output = Command::new(binary())
        .args([
            "generate",
            input.to_str().unwrap(),
            "--format",
            "pdf",
            "--output",
            output_pdf.to_str().unwrap(),
            "--pdf-a",
            "3b",
            "--attach",
            attachment.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let pdf = std::fs::read(&output_pdf).unwrap();
    let document = lopdf::Document::load_mem(&pdf).unwrap();
    let catalog = document.catalog().unwrap();
    let names = catalog.get(b"Names").unwrap().as_dict().unwrap();
    let embedded = names.get(b"EmbeddedFiles").unwrap().as_dict().unwrap();
    let entries = embedded.get(b"Names").unwrap().as_array().unwrap();
    assert_eq!(String::from_utf8_lossy(entries[0].as_str().unwrap()), "data.csv");
    let filespec_id = entries[1].as_reference().unwrap();
    let filespec = document.get_object(filespec_id).unwrap().as_dict().unwrap();
    assert_eq!(filespec.get(b"AFRelationship").unwrap().as_name().unwrap(), b"Unspecified");
    let ef = filespec.get(b"EF").unwrap().as_dict().unwrap();
    let stream_id = ef.get(b"F").unwrap().as_reference().unwrap();
    let stream = document.get_object(stream_id).unwrap().as_stream().unwrap();
    assert_eq!(stream.content, b"a,b\n1,2\n");
    assert_eq!(stream.dict.get(b"Subtype").unwrap().as_name().unwrap(), b"text/csv");
    assert!(catalog
        .get(b"AF")
        .unwrap()
        .as_array()
        .unwrap()
        .contains(&lopdf::Object::Reference(filespec_id)));
    let metadata_reference = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
    let metadata = document.get_object(metadata_reference).unwrap().as_stream().unwrap();
    let xmp = String::from_utf8(metadata.content.clone()).unwrap();
    assert!(xmp.contains("<pdfaid:part>3</pdfaid:part>"));
}

#[cfg(feature = "sign")]
#[test]
fn binary_warns_about_world_readable_keys_and_can_require_strict_modes() {
    let directory = tempfile::tempdir().unwrap();
    let key = directory.path().join("key.bin");
    let output = Command::new(binary())
        .args(["keygen", "--kind", "hmac", "--output", key.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));

    let pdf = directory.path().join("input.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\ntrailer\n%%EOF\n").unwrap();
    let signed = directory.path().join("signed.pdf");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();

        let output = Command::new(binary())
            .args([
                "sign",
                pdf.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap(),
                "--output",
                signed.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        assert!(String::from_utf8_lossy(&output.stderr).contains("chmod 600"));

        let output = Command::new(binary())
            .args([
                "sign",
                pdf.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap(),
                "--require-key-permissions",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("readable by group/others"));
    }

    #[cfg(not(unix))]
    {
        // Windows has no POSIX permission bits: the strict flag is accepted and
        // signing succeeds.
        let output = Command::new(binary())
            .args([
                "sign",
                pdf.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap(),
                "--output",
                signed.to_str().unwrap(),
                "--require-key-permissions",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    }
}

#[test]
fn binary_streams_stdin_to_stdout_and_rejects_binary_stdout() {
    let mut child = Command::new(binary())
        .args(["generate", "-", "--input-format", "jsonl", "--format", "csv", "--output", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"name\":\"A\",\"total\":1}\n{\"name\":\"B\",\"total\":2}\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("A,1"), "{stdout}");
    assert!(stdout.contains("B,2"), "{stdout}");

    let mut child = Command::new(binary())
        .args(["generate", "-", "--input-format", "json", "--format", "pdf", "--output", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"[]").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("requires a file path"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
