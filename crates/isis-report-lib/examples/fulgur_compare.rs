//! Compare the Chromium and fulgur renderers on the demo board pack.
//!
//! ```console
//! cargo run --example fulgur_compare --features fulgur
//! ```
//!
//! Writes both PDFs to `target/fulgur-compare/` and prints page counts, sizes
//! and the text overlap between them.

use std::collections::HashSet;
use std::path::Path;

use isis_report_lib::{from_json_str, FulgurRenderer, PdfProfile, ReportService};

fn page_count(pdf: &[u8]) -> usize {
    lopdf::Document::load_mem(pdf)
        .map(|document| document.get_pages().len())
        .unwrap_or(0)
}

fn words(pdf: &[u8]) -> HashSet<String> {
    let Ok(document) = lopdf::Document::load_mem(pdf) else {
        return HashSet::new();
    };
    let Ok(text) = document.extract_text(&[1]) else {
        return HashSet::new();
    };
    text.split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let payload = from_json_str(&std::fs::read_to_string("demo/board_pack.json")?, None, None)?;
    let service = ReportService::default().with_pdf_options(isis_report_lib::PdfOptions::default().with_display_header_footer(false));

    let prepared = service.prepare(&payload)?;
    let options = service.resolve_pdf_options(&prepared.meta)?;

    let chromium = service.generate_pdf_prepared(&prepared, &options)?;
    let fulgur = service.render_pdf_prepared_with_profile(&prepared, &options, &PdfProfile::default(), &FulgurRenderer)?;
    let ua1 = PdfProfile::new().with_pdf_ua(true);
    let chromium_ua1 = service.generate_pdf_prepared_with_profile(&prepared, &options, &ua1)?;
    let fulgur_ua1 = service.render_pdf_prepared_with_profile(&prepared, &options, &ua1, &FulgurRenderer)?;

    let directory = Path::new("target/fulgur-compare");
    std::fs::create_dir_all(directory)?;
    std::fs::write(directory.join("chromium.pdf"), &chromium)?;
    std::fs::write(directory.join("fulgur.pdf"), &fulgur)?;
    std::fs::write(directory.join("chromium-ua1.pdf"), &chromium_ua1)?;
    std::fs::write(directory.join("fulgur-ua1.pdf"), &fulgur_ua1)?;

    let (chromium_words, fulgur_words) = (words(&chromium), words(&fulgur));
    let shared = chromium_words.intersection(&fulgur_words).count();
    let union = chromium_words.union(&fulgur_words).count().max(1);

    println!(
        "chromium: {} pages, {} bytes, {} words",
        page_count(&chromium),
        chromium.len(),
        chromium_words.len()
    );
    println!(
        "fulgur:   {} pages, {} bytes, {} words",
        page_count(&fulgur),
        fulgur.len(),
        fulgur_words.len()
    );
    println!("text overlap (Jaccard): {:.2}", shared as f64 / union as f64);
    isis_report_lib::shutdown_pdf_pool();
    Ok(())
}
