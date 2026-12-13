#![no_main]

use isis_report_lib::{
    audit_pdf_fonts, audit_pdf_fonts_with_password, decrypt_pdf, extract_pdf_attachment, inspect_pdf_security,
    list_pdf_attachments,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Every reader must fail closed instead of panicking on arbitrary bytes.
    let _ = inspect_pdf_security(data, None);
    let _ = inspect_pdf_security(data, Some("fuzz"));
    let _ = decrypt_pdf(data, "fuzz");
    let _ = audit_pdf_fonts(data);
    let _ = audit_pdf_fonts_with_password(data, Some("fuzz"));
    if let Ok(attachments) = list_pdf_attachments(data) {
        for attachment in attachments.iter().take(8) {
            let _ = extract_pdf_attachment(data, &attachment.name);
        }
    }
});
