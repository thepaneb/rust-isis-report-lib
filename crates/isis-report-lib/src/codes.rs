//! Optional QR code helpers (feature `barcode`).
//!
//! The QR matrix comes from the `qrcode` crate; the SVG is built here like the
//! charts, so every interpolated value is numeric or validated.

use qrcode::{EcLevel, QrCode};

use crate::error::{Error, Result};
use crate::pyops;
use crate::value::Value;

fn valid_color(color: &str) -> bool {
    let hex = color.strip_prefix('#');
    match hex {
        Some(hex) => (3..=8).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit()),
        None => !color.is_empty() && color.chars().all(|c| c.is_ascii_alphabetic()),
    }
}

/// Return a QR code for `value` as an inline SVG string.
///
/// `error` is the error-correction level (`l`/`m`/`q`/`h`), `scale` the pixel
/// size of each module and `border` the quiet zone in modules. Emit the result
/// unescaped in your own template or save it as an SVG file.
pub fn qr_code(value: &Value, scale: u32, border: u32, dark: &str, light: &str, error: &str) -> Result<String> {
    if scale < 1 {
        return Err(Error::option_field(
            "scale",
            format!("Invalid QR scale (must be a positive integer): {scale:?}"),
        ));
    }
    let level = match error {
        "l" => EcLevel::L,
        "m" => EcLevel::M,
        "q" => EcLevel::Q,
        "h" => EcLevel::H,
        other => {
            return Err(Error::option_field(
                "error",
                format!("Invalid QR error level (expected l|m|q|h): {other:?}"),
            ))
        }
    };
    for (label, color) in [("dark", dark), ("light", light)] {
        if !valid_color(color) {
            return Err(Error::option_field(label, format!("Invalid QR {label} color: {color:?}")));
        }
    }
    let text = pyops::py_str(value);
    let code = QrCode::with_error_correction_level(text.as_bytes(), level)
        .map_err(|error| Error::option_field("value", format!("Cannot build the QR code: {error}")))?;
    let modules = code.width() as u32;
    let total = (modules + 2 * border) * scale;
    let colors = code.to_colors();
    let dark_count = colors.iter().filter(|color| **color == qrcode::Color::Dark).count();
    let mut svg = String::with_capacity(160 + dark_count * 64);
    use std::fmt::Write as _;
    write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{total}" height="{total}" viewBox="0 0 {total} {total}" role="img" aria-label="QR code">"#
    )
    .expect("writing to String cannot fail");
    write!(svg, r#"<rect width="{total}" height="{total}" fill="{light}"/>"#).expect("writing to String cannot fail");
    for (y, row) in colors.chunks(modules as usize).enumerate() {
        for (x, color) in row.iter().enumerate() {
            if *color == qrcode::Color::Dark {
                let x = (x as u32 + border) * scale;
                let y = (y as u32 + border) * scale;
                write!(svg, r#"<rect x="{x}" y="{y}" width="{scale}" height="{scale}" fill="{dark}"/>"#)
                    .expect("writing to String cannot fail");
            }
        }
    }
    svg.push_str("</svg>");
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_codes_render_svg() {
        let svg = qr_code(&Value::String("hello".to_string()), 4, 2, "#0A2F46", "#ffffff", "m").unwrap();
        assert!(svg.starts_with("<svg"), "{svg}");
        assert!(svg.contains("aria-label=\"QR code\""), "{svg}");
        assert!(svg.contains("fill=\"#0A2F46\""), "{svg}");
        assert!(svg.contains("<rect"), "{svg}");
        // (21 modules + 2 * border 2) * scale 4 for a version-1 code.
        assert!(svg.contains("width=\"100\" height=\"100\""), "{svg}");
    }

    #[test]
    fn invalid_qr_options_fail_closed() {
        let value = Value::String("x".to_string());
        assert!(qr_code(&value, 0, 0, "#000", "#fff", "m").is_err());
        assert!(qr_code(&value, 4, 2, "#000", "#fff", "x").is_err());
        assert!(qr_code(&value, 4, 2, "not a color!", "#fff", "m").is_err());
    }
}
