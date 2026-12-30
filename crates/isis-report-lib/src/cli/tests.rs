use super::*;

#[test]
fn schema_command_works() {
    assert_eq!(run_with_args(&["isis-report", "schema"]), 0);
}

#[cfg(feature = "pdf")]
#[test]
fn detects_attachments_invocation() {
    assert!(is_attachments_invocation(["isis-report", "attachments", "list"]));
    assert!(is_attachments_invocation(["isis-report", "attachments", "extract"]));
    assert!(!is_attachments_invocation(["isis-report", "generate", "in.json"]));
    assert!(!is_attachments_invocation(["isis-report", "--help"]));
}

#[cfg(feature = "pdf")]
#[test]
fn parses_encryption_flags_and_permissions() {
    let parsed = parse_from([
        "isis-report",
        "generate",
        "in.json",
        "--user-password-env",
        "USER_PW",
        "--owner-password-env",
        "OWNER_PW",
        "--permissions",
        "print,copy",
        "--no-encrypt-metadata",
    ])
    .unwrap();
    assert_eq!(parsed.pdf.user_password_env.as_deref(), Some("USER_PW"));
    assert_eq!(parsed.pdf.owner_password_env.as_deref(), Some("OWNER_PW"));
    assert_eq!(parsed.pdf.permissions.as_deref(), Some("print,copy"));
    assert!(parsed.pdf.no_encrypt_metadata);

    let all = parse_permissions("all").unwrap();
    assert!(all.print && all.copy && all.modify);
    let none = parse_permissions("none").unwrap();
    assert!(!none.print && !none.copy && !none.modify);
    let limited = parse_permissions("print,copy").unwrap();
    assert!(limited.print && limited.copy);
    assert!(!limited.modify && !limited.annotate);

    let aliases = parse_permissions("printable,print-high-quality,modify,annotate,fill-forms,assemble").unwrap();
    assert!(aliases.print && aliases.print_high_quality && aliases.modify);
    assert!(aliases.annotate && aliases.fill_forms && aliases.assemble);
    assert_eq!(SignatureAlg::from(AlgArg::Ed25519), SignatureAlg::Ed25519);
    assert_eq!(SignatureAlg::from(AlgArg::HmacSha256), SignatureAlg::HmacSha256);
    assert!(parse_permissions("bogus").is_err());
    assert!(parse_permissions(" ").is_err());
}

#[cfg(feature = "pdf")]
#[test]
fn reads_passwords_from_environment_only() {
    let variable = "ISIS_REPORT_TEST_USER_PASSWORD";
    std::env::set_var(variable, "user-secret");
    let options = PdfCliOptions {
        user_password_env: Some(variable.to_string()),
        ..PdfCliOptions::default()
    };
    let encryption = encryption_from_options(&options).unwrap().unwrap();
    assert_eq!(encryption.user_password, "user-secret");
    assert!(encryption.owner_password.is_empty());
    assert!(encryption.encrypt_metadata);
    std::env::remove_var(variable);

    let options = PdfCliOptions {
        user_password_env: Some("ISIS_REPORT_TEST_MISSING_PASSWORD".to_string()),
        ..PdfCliOptions::default()
    };
    assert!(encryption_from_options(&options).is_err());
    std::env::set_var("ISIS_REPORT_TEST_EMPTY_PASSWORD", "");
    let options = PdfCliOptions {
        user_password_env: Some("ISIS_REPORT_TEST_EMPTY_PASSWORD".to_string()),
        ..PdfCliOptions::default()
    };
    let error = encryption_from_options(&options).unwrap_err();
    assert!(error.to_string().contains("empty"), "{error}");
    std::env::remove_var("ISIS_REPORT_TEST_EMPTY_PASSWORD");
    let options = PdfCliOptions {
        permissions: Some("copy".to_string()),
        ..PdfCliOptions::default()
    };
    assert!(encryption_from_options(&options).is_err());
}

#[test]
fn detects_formats() {
    assert_eq!(detect_input_format(Path::new("x.toon"), &InputFormat::Auto).unwrap(), "toon");
    assert!(detect_input_format(Path::new("x.unknown"), &InputFormat::Auto).is_err());
    assert_eq!(
        detect_output_format(&OutputFormat::Auto, Some(Path::new("x.txt")), "html").unwrap(),
        "text"
    );
}

#[test]
fn unlimited_conflicts_with_caps() {
    assert!(limits_from_args(true, Some(1), None).is_err());
    assert!(limits_from_args(true, None, None).unwrap().unwrap().is_empty());
}

#[test]
fn generate_flag_conflicts_and_render_errors() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1}]}"#).unwrap();
    let input = input.to_str().unwrap();

    assert_eq!(run_with_args(&["isis-report", "generate", input, "--format", "csv", "--pdf-ua"]), 2);
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input,
            "--format",
            "csv",
            "--debug-dir",
            directory.path().to_str().unwrap(),
        ]),
        2
    );
    assert_eq!(run_with_args(&["isis-report", "render", input, "--format", "pdf"]), 2);

    std::env::set_var("ISIS_REPORT_TEST_CONFLICT_PW", "secret");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "generate",
            input,
            "--pdf-a",
            "3b",
            "--user-password-env",
            "ISIS_REPORT_TEST_CONFLICT_PW",
            "--output",
            directory.path().join("out.pdf").to_str().unwrap(),
        ]),
        2
    );
    std::env::remove_var("ISIS_REPORT_TEST_CONFLICT_PW");
}

#[test]
fn keygen_ed25519_writes_both_keys() {
    let directory = tempfile::tempdir().unwrap();
    let private = directory.path().join("private.bin");
    let public = directory.path().join("public.bin");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "keygen",
            "--kind",
            "ed25519",
            "--output",
            private.to_str().unwrap(),
            "--public-out",
            public.to_str().unwrap(),
        ]),
        0
    );
    assert!(private.metadata().unwrap().len() > 0);
    assert!(public.metadata().unwrap().len() > 0);
}

#[cfg(feature = "pdf")]
#[test]
fn attachments_errors_return_one() {
    assert_eq!(run_attachments_from(["isis-report", "attachments", "list", "missing.pdf"]), 1);
    assert_eq!(
        run_attachments_from(["isis-report", "attachments", "extract", "missing.pdf", "--name", "x"]),
        1
    );
}

#[test]
fn generate_and_render_end_to_end() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(
        &input,
        r#"{"meta":{"title":"CLI Report","locale":"en-US"},"data":[{"name":"A","total":10.5}]}"#,
    )
    .unwrap();

    let csv = directory.path().join("report.csv");
    let status = run_with_args(&[
        "isis-report",
        "generate",
        input.to_str().unwrap(),
        "--format",
        "csv",
        "--output",
        csv.to_str().unwrap(),
    ]);
    assert_eq!(status, 0);
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.contains("CLI Report"));
    assert!(text.contains("A,10.5"));

    let html = directory.path().join("report.html");
    let status = run_with_args(&[
        "isis-report",
        "render",
        input.to_str().unwrap(),
        "--format",
        "html",
        "--output",
        html.to_str().unwrap(),
    ]);
    assert_eq!(status, 0);
    let text = std::fs::read_to_string(&html).unwrap();
    assert!(text.contains("CLI Report"));
    assert!(text.contains("10.5"));
}

#[cfg(feature = "pdf")]
#[test]
fn parses_pdf_ua2_and_rejects_the_ua1_conflict() {
    let parsed = parse_from(["isis-report", "generate", "in.json", "--pdf-ua-2", "--pdf-a", "4e"]).unwrap();
    assert!(parsed.pdf.pdf_ua2);
    assert!(!parsed.pdf.pdf_ua);
    assert_eq!(parsed.pdf.pdf_a, Some(PdfAConformance::A4e));
    assert!(parse_from(["isis-report", "generate", "in.json", "--pdf-ua", "--pdf-ua-2"]).is_err());
}

#[cfg(feature = "pdf")]
#[test]
fn parses_factur_x_flags() {
    let parsed = parse_from([
        "isis-report",
        "generate",
        "in.json",
        "--factur-x",
        "invoice.xml",
        "--factur-x-level",
        "minimum",
    ])
    .unwrap();
    assert_eq!(parsed.pdf.factur_x.as_deref(), Some(std::path::Path::new("invoice.xml")));
    assert_eq!(parsed.pdf.factur_x_level.as_deref(), Some("minimum"));
    assert!(parse_from(["isis-report", "generate", "in.json", "--factur-x-level", "minimum"]).is_err());
}

#[test]
fn lint_command_accepts_the_bundled_template() {
    assert_eq!(run_with_args(&["isis-report", "lint", "tabular.jinja"]), 0);
    let directory = tempfile::tempdir().unwrap();
    let template = directory.path().join("custom.jinja");
    std::fs::write(&template, "{{ meta.title }} {{ mystery }}").unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta": {"title": "T"}, "data": []}"#).unwrap();
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "lint",
            "custom.jinja",
            "--template-dir",
            directory.path().to_str().unwrap(),
            "--input",
            input.to_str().unwrap()
        ]),
        1
    );
}

#[test]
fn completions_and_man_pages_are_generated() {
    assert_eq!(run_with_args(&["isis-report", "completions", "bash"]), 0);
    for shell in ["zsh", "fish", "power-shell", "elvish"] {
        assert_eq!(run_with_args(&["isis-report", "completions", shell]), 0, "{shell}");
    }
    let parsed = parse_from(["isis-report", "completions", "zsh"]).unwrap();
    assert!(matches!(parsed.cli.command, Command::Completions { .. }));
    let parsed = parse_from(["isis-report", "man"]).unwrap();
    assert!(matches!(parsed.cli.command, Command::Man));
}

#[test]
fn parses_pdf_metadata_flags() {
    let parsed = parse_from([
        "isis-report",
        "generate",
        "in.json",
        "--pdf-ua",
        "--pdf-a",
        "3b",
        "--author",
        "Author",
        "--subject",
        "Subject",
        "--keywords",
        "one,two",
        "--attach",
        "a.csv",
        "--attach",
        "b.pdf",
    ])
    .unwrap();
    assert!(matches!(parsed.cli.command, Command::Generate(_)));
    assert!(parsed.pdf.pdf_ua);
    assert_eq!(parsed.pdf.pdf_a, Some(PdfAConformance::A3b));
    assert_eq!(parsed.pdf.author.as_deref(), Some("Author"));
    assert_eq!(parsed.pdf.subject.as_deref(), Some("Subject"));
    assert_eq!(parsed.pdf.keywords.as_deref(), Some("one,two"));
    assert_eq!(parsed.pdf.attachments, vec![PathBuf::from("a.csv"), PathBuf::from("b.pdf")]);
}

#[cfg(feature = "pdf")]
#[test]
fn reads_attachments_and_infers_mime() {
    let directory = tempfile::tempdir().unwrap();
    let csv = directory.path().join("data.csv");
    std::fs::write(&csv, b"a,b\n1,2\n").unwrap();
    let attachment = read_attachment(&csv).unwrap();
    assert_eq!(attachment.name, "data.csv");
    assert_eq!(attachment.mime_type, "text/csv");
    assert_eq!(attachment.data, b"a,b\n1,2\n");
    assert_eq!(mime_type_for_path(Path::new("unknown.bin")), "application/octet-stream");
    assert_eq!(mime_type_for_path(Path::new("report.PDF")), "application/pdf");
}

#[cfg(feature = "pdf")]
#[test]
fn parses_pdfa4f() {
    let parsed = parse_from(["isis-report", "generate", "in.json", "--pdf-a", "4f"]).unwrap();
    assert_eq!(parsed.pdf.pdf_a, Some(PdfAConformance::A4f));
}

#[test]
fn pdfa4f_requires_an_attachment() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
    let output = directory.path().join("report.pdf");
    let status = run_with_args(&[
        "isis-report",
        "generate",
        input.to_str().unwrap(),
        "--format",
        "pdf",
        "--pdf-a",
        "4f",
        "--output",
        output.to_str().unwrap(),
    ]);
    assert_eq!(status, 2);
    assert!(!output.exists());
}

#[test]
fn attachments_require_a3b_or_plain_pdf() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
    let attachment = directory.path().join("a.txt");
    std::fs::write(&attachment, b"x").unwrap();
    let output = directory.path().join("report.pdf");
    let status = run_with_args(&[
        "isis-report",
        "generate",
        input.to_str().unwrap(),
        "--format",
        "pdf",
        "--output",
        output.to_str().unwrap(),
        "--pdf-a",
        "2b",
        "--attach",
        attachment.to_str().unwrap(),
    ]);
    assert_eq!(status, 2);
    assert!(!output.exists());
}

#[cfg(feature = "pdf")]
#[test]
fn pdf_metadata_flags_require_pdf_output() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
    for (flag, value) in [
        ("--pdf-ua", None),
        ("--pdf-a", Some("2b")),
        ("--author", Some("value")),
        ("--subject", Some("value")),
        ("--keywords", Some("value")),
        ("--attach", Some("value")),
    ] {
        let mut args = vec!["isis-report", "generate", input.to_str().unwrap(), "--format", "csv", flag];
        if let Some(value) = value {
            args.push(value);
        }
        assert_eq!(run_with_args(&args), 2, "{flag} was accepted for CSV output");
    }
}

#[test]
fn debug_dir_requires_pdf_output() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("payload.json");
    std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
    let status = run_with_args(&[
        "isis-report",
        "generate",
        input.to_str().unwrap(),
        "--format",
        "csv",
        "--debug-dir",
        directory.path().join("debug").to_str().unwrap(),
    ]);
    assert_eq!(status, 2);
}

#[cfg(feature = "sign")]
#[test]
fn keygen_sign_and_verify_roundtrip() {
    let directory = tempfile::tempdir().unwrap();
    let key = directory.path().join("key.bin");
    assert_eq!(
        run_with_args(&["isis-report", "keygen", "--kind", "hmac", "--output", key.to_str().unwrap()]),
        0
    );
    let pdf = directory.path().join("input.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\ntrailer\n%%EOF\n").unwrap();
    let signed = directory.path().join("signed.pdf");
    assert_eq!(
        run_with_args(&[
            "isis-report",
            "sign",
            pdf.to_str().unwrap(),
            "--key-file",
            key.to_str().unwrap(),
            "--output",
            signed.to_str().unwrap()
        ]),
        0
    );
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
}
