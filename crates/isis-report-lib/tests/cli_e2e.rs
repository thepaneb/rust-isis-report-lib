//! End-to-end checks that spawn the real `isis-report` binary.

#![cfg(feature = "cli")]

use std::process::Command;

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
