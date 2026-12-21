//! Validation for inline report media (data-URI images and watermarks).
//!
//! Payloads are untrusted: images arrive only as `data:image/...;base64`
//! URIs. Paths and URLs are never read or fetched. SVG is rejected on purpose.

use std::sync::LazyLock;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use indexmap::IndexMap;
use regex::Regex;

use crate::error::{Error, Result};
use crate::value::Value;

/// Maximum decoded image size (2 MiB).
pub const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
/// Maximum watermark text length.
pub const MAX_WATERMARK_LENGTH: usize = 200;

static IMAGE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^data:(image/(?:png|jpeg|webp|gif));base64,([A-Za-z0-9+/]+={0,2})$").expect("valid image regex"));
static HEX_COLOR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$").expect("valid color regex"));

const WATERMARK_KEYS: [&str; 5] = ["text", "opacity", "color", "angle", "size"];

fn magic_ok(mime: &str, raw: &[u8]) -> bool {
    match mime {
        "image/png" => raw.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => raw.starts_with(b"\xff\xd8\xff"),
        "image/gif" => raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a"),
        "image/webp" => raw.len() >= 12 && raw.starts_with(b"RIFF") && &raw[8..12] == b"WEBP",
        _ => false,
    }
}

/// Validate a `data:image/...;base64` URI and return it unchanged.
pub fn normalize_image_src(value: &Value, field: &str) -> Result<String> {
    let Some(text) = value.as_str() else {
        return Err(Error::option_field(
            field,
            format!("Invalid {field} (must be a data:image/...;base64 URI)"),
        ));
    };
    if !text.starts_with("data:") {
        return Err(Error::option_field(
            field,
            format!("Invalid {field} (must be a data:image/...;base64 URI)"),
        ));
    }
    let Some(captures) = IMAGE_RE.captures(text) else {
        return Err(Error::option_field(
            field,
            format!("Invalid {field} (expected data:image/png|jpeg|webp|gif;base64,...)"),
        ));
    };
    let mime = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
    let payload = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
    let raw = STANDARD
        .decode(payload)
        .map_err(|_| Error::option_field(field, format!("Invalid {field} (base64 payload is malformed)")))?;
    if raw.len() > MAX_IMAGE_BYTES {
        return Err(Error::option_field(
            field,
            format!("Invalid {field} ({} decoded bytes; max {MAX_IMAGE_BYTES})", raw.len()),
        ));
    }
    if !magic_ok(mime, &raw) {
        return Err(Error::option_field(
            field,
            format!("Invalid {field} (decoded bytes do not match {mime})"),
        ));
    }
    Ok(text.to_string())
}

/// Normalized `meta.watermark`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Watermark {
    /// Watermark text.
    pub text: String,
    /// Opacity from 0 to 1.
    pub opacity: f64,
    /// CSS color.
    pub color: String,
    /// Rotation angle in degrees.
    pub angle: f64,
    /// Font size in pixels.
    pub size: i64,
}

impl Watermark {
    /// Encode as the payload `watermark` object.
    pub fn to_value(&self) -> Value {
        let mut object = IndexMap::new();
        object.insert("text".to_string(), Value::String(self.text.clone()));
        object.insert("opacity".to_string(), Value::Float(self.opacity));
        object.insert("color".to_string(), Value::String(self.color.clone()));
        object.insert("angle".to_string(), Value::Float(self.angle));
        object.insert("size".to_string(), Value::Int(self.size));
        Value::Object(object)
    }
}

fn number(value: &Value, field: &str, minimum: f64, maximum: f64) -> Result<f64> {
    let number = match value {
        Value::Int(value) => *value as f64,
        Value::UInt(value) => *value as f64,
        Value::Float(value) => *value,
        _ => {
            return Err(Error::option_field(
                field,
                format!("Invalid {field} (must be a number between {minimum} and {maximum})"),
            ))
        }
    };
    if !(minimum..=maximum).contains(&number) || number.is_nan() {
        return Err(Error::option_field(
            field,
            format!("Invalid {field} (must be between {minimum} and {maximum})"),
        ));
    }
    Ok(number)
}

/// Normalize `meta.watermark` (string or object) or return `None`.
pub fn normalize_watermark(value: &Value) -> Result<Option<Watermark>> {
    if value.is_null() {
        return Ok(None);
    }
    let object = match value {
        Value::String(text) => {
            let mut object = IndexMap::new();
            object.insert("text".to_string(), Value::String(text.clone()));
            object
        }
        Value::Object(object) => object.clone(),
        _ => {
            return Err(Error::option_field(
                "meta.watermark",
                "Invalid meta.watermark (must be a string or object)",
            ))
        }
    };
    let mut unknown: Vec<&String> = object.keys().filter(|key| !WATERMARK_KEYS.contains(&key.as_str())).collect();
    if !unknown.is_empty() {
        unknown.sort();
        return Err(Error::option_field(
            "meta.watermark",
            "Unknown meta.watermark key (expected text|opacity|color|angle|size)".to_string(),
        ));
    }
    let text = object
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| Error::option_field("meta.watermark.text", "Invalid meta.watermark.text (must be a non-empty string)"))?;
    if text.chars().count() > MAX_WATERMARK_LENGTH {
        return Err(Error::option_field(
            "meta.watermark.text",
            format!(
                "Invalid meta.watermark.text (max {MAX_WATERMARK_LENGTH} characters): {}",
                text.chars().count()
            ),
        ));
    }
    let color = object.get("color").and_then(Value::as_str).unwrap_or("#000000");
    if !HEX_COLOR_RE.is_match(color) {
        return Err(Error::option_field(
            "meta.watermark.color",
            "Invalid meta.watermark.color (expected #rgb or #rrggbb)",
        ));
    }
    let opacity = object
        .get("opacity")
        .map(|value| number(value, "meta.watermark.opacity", 0.0, 1.0))
        .transpose()?
        .unwrap_or(0.08);
    let angle = object
        .get("angle")
        .map(|value| number(value, "meta.watermark.angle", -90.0, 90.0))
        .transpose()?
        .unwrap_or(-30.0);
    let size = object
        .get("size")
        .map(|value| number(value, "meta.watermark.size", 12.0, 200.0))
        .transpose()?
        .unwrap_or(80.0);
    Ok(Some(Watermark {
        text: text.to_string(),
        opacity,
        color: color.to_string(),
        angle,
        size: size.trunc() as i64,
    }))
}

/// Convenience used by the payload layer when `meta.logo` is present.
#[cfg(test)]
pub fn normalize_logo(value: &Value) -> Result<Option<String>> {
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(normalize_image_src(value, "meta.logo")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_1PX: &str =
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    #[test]
    fn accepts_supported_images() {
        assert_eq!(normalize_image_src(&Value::String(PNG_1PX.into()), "image").unwrap(), PNG_1PX);
    }

    #[test]
    fn rejects_urls_and_bad_magic() {
        assert!(normalize_image_src(&Value::String("https://example.com/x.png".into()), "image").is_err());
        let gif = "data:image/png;base64,R0lGODlhAQABAAAAACw=";
        assert!(normalize_image_src(&Value::String(gif.into()), "image").is_err());
    }

    #[test]
    fn watermark_defaults_and_overrides() {
        let watermark = normalize_watermark(&Value::String("DRAFT".into())).unwrap().unwrap();
        assert_eq!(watermark.text, "DRAFT");
        assert_eq!(watermark.opacity, 0.08);
        assert_eq!(watermark.color, "#000000");
        assert_eq!(watermark.angle, -30.0);
        assert_eq!(watermark.size, 80);

        let value = serde_json::json!({"text": "X", "opacity": 0.1, "color": "#f00", "angle": -45, "size": 120});
        let watermark = normalize_watermark(&Value::from_json(value)).unwrap().unwrap();
        assert_eq!(watermark.angle, -45.0);
        assert_eq!(watermark.size, 120);

        let value = serde_json::json!({"text": "X", "opacity": 1u64});
        let watermark = normalize_watermark(&Value::from_json(value)).unwrap().unwrap();
        assert_eq!(watermark.opacity, 1.0);
    }

    #[test]
    fn watermark_rejects_bad_values() {
        for value in [
            serde_json::json!({"opacity": 0.1}),
            serde_json::json!({"text": ""}),
            serde_json::json!({"text": "x", "opacity": 2}),
            serde_json::json!({"text": "x", "color": "red"}),
            serde_json::json!({"text": "x", "extra": 1}),
            serde_json::json!(123),
        ] {
            assert!(normalize_watermark(&Value::from_json(value)).is_err());
        }
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use serde_json::json;

    fn uri(mime: &str, raw: &[u8]) -> String {
        format!("data:{mime};base64,{}", STANDARD.encode(raw))
    }

    #[test]
    fn image_magic_and_base64_edges() {
        assert!(!magic_ok("image/bmp", b"x"));
        assert!(normalize_image_src(&Value::String(uri("image/jpeg", b"\xff\xd8\xff\xe0rest")), "image").is_ok());
        assert!(normalize_image_src(&Value::String(uri("image/gif", b"GIF89a...")), "image").is_ok());
        assert!(normalize_image_src(&Value::String(uri("image/webp", b"RIFF\x00\x00\x00\x00WEBP...")), "image").is_ok());
        assert!(normalize_image_src(&Value::String("data:image/png;base64,AAAAA".into()), "image").is_err());
        assert!(normalize_image_src(&Value::String("data:image/svg+xml;base64,PHN2Zz4=".into()), "image").is_err());
        assert!(normalize_image_src(&Value::String("data:image/png;base64,".into()), "image").is_err());
        assert!(normalize_image_src(&Value::Int(1), "image").is_err());
        assert!(normalize_image_src(&Value::String("file:///x.png".into()), "image").is_err());

        let raw = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(normalize_image_src(&Value::String(uri("image/png", &raw)), "image").is_err());
    }

    #[test]
    fn logos_and_watermarks_roundtrip() {
        assert_eq!(normalize_logo(&Value::Null).unwrap(), None);
        let png = uri("image/png", b"\x89PNG\r\n\x1a\n...");
        assert_eq!(normalize_logo(&Value::String(png.clone())).unwrap(), Some(png));

        let watermark = normalize_watermark(&Value::from_json(json!({"text": " X ", "opacity": 0, "angle": 90, "size": 200})))
            .unwrap()
            .unwrap();
        assert_eq!(watermark.text, " X ");
        assert_eq!(watermark.opacity, 0.0);
        assert_eq!(watermark.angle, 90.0);
        assert_eq!(watermark.size, 200);
        let roundtrip = normalize_watermark(&watermark.to_value()).unwrap().unwrap();
        assert_eq!(roundtrip, watermark);
        let watermark = normalize_watermark(&Value::from_json(json!({"text": "X", "opacity": 1})))
            .unwrap()
            .unwrap();
        assert_eq!(watermark.opacity, 1.0);
        let mut object = IndexMap::new();
        object.insert("text".to_string(), Value::String("X".to_string()));
        object.insert("opacity".to_string(), Value::UInt(1));
        let watermark = normalize_watermark(&Value::Object(object)).unwrap().unwrap();
        assert_eq!(watermark.opacity, 1.0);

        assert!(normalize_watermark(&Value::from_json(json!({"text": "x".repeat(MAX_WATERMARK_LENGTH + 1)}))).is_err());
        assert!(normalize_watermark(&Value::from_json(json!({"text": "x", "angle": 100}))).is_err());
        assert!(normalize_watermark(&Value::from_json(json!({"text": "x", "size": true}))).is_err());
        assert!(normalize_watermark(&Value::from_json(json!({"text": "x", "size": 4}))).is_err());
        assert_eq!(normalize_watermark(&Value::Null).unwrap(), None);
    }
}
