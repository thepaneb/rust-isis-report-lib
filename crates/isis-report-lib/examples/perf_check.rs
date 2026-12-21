//! Performance smoke gate for the fixed Python-compatible workload.
//!
//! ```console
//! cargo run --release -p isis-report-lib --features cli --example perf_check
//! cargo run --release -p isis-report-lib --features xlsx --example perf_check -- --no-pdf
//! ```
//!
//! Budgets live in `benches/budgets.json`. This is a deliberately generous
//! regression gate, not a micro-benchmark; use `cargo bench` for measurements.

use std::hint::black_box;
use std::time::Instant;

#[cfg(feature = "pdf")]
use isis_report_lib::generate_pdf;
#[cfg(feature = "barcode")]
use isis_report_lib::qr_code;
use isis_report_lib::{
    generate_csv, generate_json, generate_jsonl, generate_markdown, generate_xlsx, prepare_report, render_html, render_text,
    validate_payload_shape, Value,
};
use serde_json::json;

fn make_payload(orders: usize, items_per_order: usize) -> Value {
    let orders: Vec<serde_json::Value> = (0..orders)
        .map(|order| {
            let items: Vec<serde_json::Value> = (0..items_per_order)
                .map(|item| {
                    json!({
                        "qty": item,
                        "unit_price": 10.0 * item as f64,
                        "line_total": 10.0 * item as f64
                    })
                })
                .collect();
            json!({"order": order, "total": order as f64 * 100.0, "items": items})
        })
        .collect();
    Value::from_json(json!({
        "meta": {"title": "Bench", "mode": "exact"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"},
                "items": {
                    "qty": {"label": "Qty", "format_mask": "int", "alignment": "right", "aggregate": "sum"},
                    "unit_price": {"label": "Unit", "format_mask": "float", "alignment": "right"},
                    "line_total": {"label": "Line", "format_mask": "float", "alignment": "right"}
                }
            }
        },
        "data": [{"company": "ACME", "orders": orders}]
    }))
}

fn make_large_payload(rows: usize) -> Value {
    let data: Vec<serde_json::Value> = (0..rows)
        .map(|index| {
            json!({
                "id": index,
                "name": format!("item-{index}"),
                "total": index as f64 * 0.5
            })
        })
        .collect();
    Value::from_json(json!({
        "meta": {"title": "Large"},
        "layout": {
            "id": {"label": "ID", "format_mask": "int", "alignment": "right"},
            "name": {"label": "Name", "format_mask": "str"},
            "total": {"label": "Total", "format_mask": "float", "alignment": "right"}
        },
        "data": data
    }))
}

fn measure(name: &str, budget: f64, repeats: usize, mut run: impl FnMut()) -> bool {
    run();
    let mut samples = Vec::with_capacity(repeats);
    for _ in 0..repeats {
        let start = Instant::now();
        run();
        samples.push(start.elapsed().as_secs_f64());
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let status = if median <= budget { "OK" } else { "OVER" };
    println!("{name:<22} {median:8.4}s / budget {budget:6.2}s  [{status}]");
    median <= budget
}

fn main() {
    let config: serde_json::Value = serde_json::from_str(include_str!("../benches/budgets.json")).expect("budget config");
    let rows = config["args"]["rows"].as_u64().unwrap_or(300) as usize;
    let orders = config["args"]["orders"].as_u64().unwrap_or(5) as usize;
    let repeats = config["args"]["repeats"].as_u64().unwrap_or(3) as usize;
    let items_per_order = rows / orders.max(1);
    let payload = make_payload(orders, items_per_order);
    let no_pdf = std::env::args().any(|argument| argument == "--no-pdf");

    let mut ok = true;
    ok &= measure(
        "render_html",
        config["budgets"]["render_html"].as_f64().unwrap_or(0.5),
        repeats,
        || {
            black_box(render_html(&payload, None, "tabular.jinja", false, None).expect("render_html"));
        },
    );
    ok &= measure(
        "generate_csv",
        config["budgets"]["generate_csv"].as_f64().unwrap_or(0.5),
        repeats,
        || {
            black_box(generate_csv(&payload, ',', false, None).expect("generate_csv"));
        },
    );
    ok &= measure(
        "generate_markdown",
        config["budgets"]["generate_markdown"].as_f64().unwrap_or(0.5),
        repeats,
        || {
            black_box(generate_markdown(&payload, None).expect("generate_markdown"));
        },
    );
    ok &= measure(
        "generate_json",
        config["budgets"]["generate_json"].as_f64().unwrap_or(0.5),
        repeats,
        || {
            black_box(generate_json(&payload, None).expect("generate_json"));
        },
    );
    ok &= measure(
        "generate_jsonl",
        config["budgets"]["generate_jsonl"].as_f64().unwrap_or(0.5),
        repeats,
        || {
            black_box(generate_jsonl(&payload, None).expect("generate_jsonl"));
        },
    );
    ok &= measure(
        "generate_xlsx",
        config["budgets"]["generate_xlsx"].as_f64().unwrap_or(0.75),
        repeats,
        || {
            black_box(generate_xlsx(&payload, None).expect("generate_xlsx"));
        },
    );
    ok &= measure(
        "validate_payload",
        config["budgets"]["validate_payload"].as_f64().unwrap_or(0.5),
        repeats,
        || {
            assert!(black_box(validate_payload_shape(&payload).is_ok()), "validate_payload");
            black_box(prepare_report(&payload, None).expect("prepare_report"));
        },
    );
    #[cfg(feature = "barcode")]
    {
        let qr_value = Value::String("https://example.com/order/42?token=isis-report".to_string());
        ok &= measure("qr_code", config["budgets"]["qr_code"].as_f64().unwrap_or(0.25), repeats, || {
            black_box(qr_code(&qr_value, 4, 2, "#0A2F46", "#ffffff", "m").expect("qr_code"));
        });
    }
    #[cfg(not(feature = "barcode"))]
    println!("qr_code                skipped (feature `barcode` disabled)");

    let large_rows = config["args"]["large_rows"].as_u64().unwrap_or(100_000) as usize;
    let large_repeats = config["args"]["large_repeats"].as_u64().unwrap_or(1) as usize;
    if large_rows > 0 {
        let large = make_large_payload(large_rows);
        ok &= measure(
            "large_csv",
            config["budgets"]["large_generate_csv"].as_f64().unwrap_or(10.0),
            large_repeats,
            || {
                black_box(generate_csv(&large, ',', false, None).expect("large_generate_csv"));
            },
        );
        ok &= measure(
            "large_markdown",
            config["budgets"]["large_generate_markdown"].as_f64().unwrap_or(10.0),
            large_repeats,
            || {
                black_box(generate_markdown(&large, None).expect("large_generate_markdown"));
            },
        );
        ok &= measure(
            "large_json",
            config["budgets"]["large_generate_json"].as_f64().unwrap_or(10.0),
            large_repeats,
            || {
                black_box(generate_json(&large, None).expect("large_generate_json"));
            },
        );
        ok &= measure(
            "large_jsonl",
            config["budgets"]["large_generate_jsonl"].as_f64().unwrap_or(10.0),
            large_repeats,
            || {
                black_box(generate_jsonl(&large, None).expect("large_generate_jsonl"));
            },
        );
        ok &= measure(
            "large_html",
            config["budgets"]["large_html"].as_f64().unwrap_or(10.0),
            large_repeats,
            || {
                black_box(render_html(&large, None, "tabular.jinja", false, None).expect("large_html"));
            },
        );
        ok &= measure(
            "large_text",
            config["budgets"]["large_text"].as_f64().unwrap_or(5.0),
            large_repeats,
            || {
                black_box(render_text(&large, true, None).expect("large_text"));
            },
        );
        ok &= measure(
            "large_xlsx",
            config["budgets"]["large_generate_xlsx"].as_f64().unwrap_or(30.0),
            large_repeats,
            || {
                black_box(generate_xlsx(&large, None).expect("large_generate_xlsx"));
            },
        );
    }

    #[cfg(feature = "pdf")]
    if no_pdf {
        println!("generate_pdf     skipped (--no-pdf)");
    } else {
        ok &= measure(
            "generate_pdf",
            config["budgets"]["generate_pdf"].as_f64().unwrap_or(12.0),
            repeats,
            || {
                black_box(generate_pdf(&payload, None).expect("generate_pdf"));
            },
        );
        let report = isis_report_lib::Report::from_value(payload.clone()).expect("report");
        let profile = isis_report_lib::PdfProfile::new().with_attachment(isis_report_lib::PdfAttachment::new(
            "data.bin",
            "application/octet-stream",
            vec![0x5a; 512 * 1024],
        ));
        let attached = report
            .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
            .expect("pdf with attachment");
        ok &= measure(
            "attach_list",
            config["budgets"]["attach_list"].as_f64().unwrap_or(0.5),
            repeats,
            || {
                black_box(isis_report_lib::list_pdf_attachments(&attached).expect("list"));
            },
        );
        ok &= measure(
            "attach_extract",
            config["budgets"]["attach_extract"].as_f64().unwrap_or(0.5),
            repeats,
            || {
                black_box(isis_report_lib::extract_pdf_attachment(&attached, "data.bin").expect("extract"));
            },
        );
        let ua2 = isis_report_lib::PdfProfile::new().with_pdf_ua2(true);
        let batch = vec![payload.clone(); 4];
        ok &= measure(
            "generate_many_4",
            config["budgets"]["generate_many_4"].as_f64().unwrap_or(20.0),
            1,
            || {
                black_box(isis_report_lib::generate_many(&batch, 2, None).expect("generate_many"));
            },
        );
        for (name, level) in [
            ("generate_pdf_1a", isis_report_lib::PdfAConformance::A1a),
            ("generate_pdf_2a", isis_report_lib::PdfAConformance::A2a),
            ("generate_pdf_2u", isis_report_lib::PdfAConformance::A2u),
        ] {
            let profile = isis_report_lib::PdfProfile::new().with_pdf_a(level);
            ok &= measure(name, config["budgets"][name].as_f64().unwrap_or(12.0), repeats, || {
                black_box(
                    report
                        .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
                        .expect(name),
                );
            });
        }
        ok &= measure(
            "generate_pdf_ua2",
            config["budgets"]["generate_pdf_ua2"].as_f64().unwrap_or(12.0),
            repeats,
            || {
                black_box(
                    report
                        .export_pdf_with_profile(&Default::default(), &Default::default(), &ua2)
                        .expect("generate_pdf_ua2"),
                );
            },
        );
        let pdf_a1b = isis_report_lib::PdfProfile::new().with_pdf_a(isis_report_lib::PdfAConformance::A1b);
        ok &= measure(
            "generate_pdf_a1b",
            config["budgets"]["generate_pdf_a1b"].as_f64().unwrap_or(12.0),
            repeats,
            || {
                black_box(
                    report
                        .export_pdf_with_profile(&Default::default(), &Default::default(), &pdf_a1b)
                        .expect("generate_pdf_a1b"),
                );
            },
        );
    }
    #[cfg(not(feature = "pdf"))]
    {
        let _ = no_pdf;
        println!("generate_pdf     skipped (feature `pdf` disabled)");
    }
    #[cfg(feature = "pdf")]
    isis_report_lib::shutdown_pdf_pool();

    if !ok {
        eprintln!("performance budget exceeded");
        std::process::exit(1);
    }
    println!("all performance budgets met");
}
