//! Built-in report themes (brand kits) for `meta.theme`.
//!
//! A theme is a small set of presentation tokens: the brand color, the
//! striped-row and header-contrast colors and the font stack.
//! `meta.accent_color` still wins over the theme's brand color, and `meta.logo`
//! stays independent (a logo is a data URI, not a token).

use indexmap::IndexMap;

use crate::error::{Error, Result};
use crate::value::Value;

/// Token keys accepted in a theme object.
pub const THEME_KEYS: [&str; 4] = ["brand_color", "strips", "header_contrast", "font"];

type Tokens = [(&'static str, &'static str); 4];

const DEFAULT: Tokens = [
    ("brand_color", "#0a2f46"),
    ("strips", "#f2f2f2"),
    ("header_contrast", "#f1f1f1"),
    ("font", "sans-serif, Arial, Helvetica"),
];
const MONO: Tokens = [
    ("brand_color", "#333333"),
    ("strips", "#f5f5f5"),
    ("header_contrast", "#eeeeee"),
    ("font", "Georgia, 'Times New Roman', serif"),
];
const FOREST: Tokens = [
    ("brand_color", "#1b7a3d"),
    ("strips", "#eef5ef"),
    ("header_contrast", "#e8f0e9"),
    ("font", "sans-serif, Arial, Helvetica"),
];
const SUNSET: Tokens = [
    ("brand_color", "#b8860b"),
    ("strips", "#fdf3e3"),
    ("header_contrast", "#f7ead2"),
    ("font", "sans-serif, Arial, Helvetica"),
];

/// Built-in report themes (`name`, token pairs) for `meta.theme`.
pub const THEMES: [(&str, [(&str, &str); 4]); 4] = [("default", DEFAULT), ("mono", MONO), ("forest", FOREST), ("sunset", SUNSET)];

fn builtin(name: &str) -> Option<&'static Tokens> {
    match name {
        "default" => Some(&DEFAULT),
        "mono" => Some(&MONO),
        "forest" => Some(&FOREST),
        "sunset" => Some(&SUNSET),
        _ => None,
    }
}

/// The built-in theme names.
pub const THEME_NAMES: [&str; 4] = ["default", "forest", "mono", "sunset"];

/// Resolve `meta.theme` (a built-in name or a token object) to tokens.
///
/// Returns `None` when the spec is absent or null.
pub fn normalize_theme(spec: Option<&Value>) -> Result<Option<Value>> {
    let Some(spec) = spec.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let mut tokens = IndexMap::new();
    match spec {
        Value::String(name) => {
            let name = name.trim().to_lowercase();
            let Some(theme) = builtin(&name) else {
                return Err(Error::option_field(
                    "meta.theme",
                    format!("Unknown theme: {spec:?} (expected one of {THEME_NAMES:?})"),
                ));
            };
            for (key, value) in theme {
                tokens.insert((*key).to_string(), Value::String((*value).to_string()));
            }
        }
        Value::Object(object) => {
            if let Some(unknown) = object.keys().find(|key| !THEME_KEYS.contains(&key.as_str())) {
                return Err(Error::option_field(
                    "meta.theme",
                    format!("Invalid theme key {unknown:?} (expected {THEME_KEYS:?})"),
                ));
            }
            for (key, value) in object {
                let Some(text) = value.as_str().map(str::trim).filter(|text| !text.is_empty()) else {
                    return Err(Error::option_field(
                        "meta.theme",
                        format!("Invalid theme {key} (must be a non-empty string)"),
                    ));
                };
                if key == "font" {
                    tokens.insert(key.clone(), Value::String(text.to_string()));
                } else {
                    let Some(color) = parse_hex_color(text) else {
                        return Err(Error::option_field(
                            "meta.theme",
                            format!("Invalid theme.{key} (expected #rrggbb): {text:?}"),
                        ));
                    };
                    tokens.insert(key.clone(), Value::String(color));
                }
            }
        }
        other => {
            return Err(Error::option_field(
                "meta.theme",
                format!("Invalid theme (must be a name or an object): {other:?}"),
            ))
        }
    }
    Ok(Some(Value::Object(tokens)))
}

fn parse_hex_color(value: &str) -> Option<String> {
    let text = value.trim().trim_start_matches('#');
    if text.len() != 6 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", text.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[test]
    fn themes_constant_matches_name_lookup() {
        assert_eq!(THEMES.len(), 4);
        for (name, tokens) in THEMES {
            let resolved = normalize_theme(Some(&Value::String(name.to_string()))).unwrap().unwrap();
            for (key, value) in tokens {
                assert_eq!(resolved.get(key).and_then(Value::as_str), Some(value), "{name}.{key}");
            }
        }
    }

    #[test]
    fn themes_resolve_names_and_token_objects() {
        let forest = normalize_theme(Some(&value(json!(" Forest ")))).unwrap().unwrap();
        assert_eq!(forest.get("brand_color").and_then(Value::as_str), Some("#1b7a3d"));

        let custom = normalize_theme(Some(&value(json!({"brand_color": "#ABC", "font": " serif "}))));
        assert!(custom.is_err(), "short hex colors are rejected");
        let custom = normalize_theme(Some(&value(json!({"brand_color": "#ABCDEF", "font": " serif "}))))
            .unwrap()
            .unwrap();
        assert_eq!(custom.get("brand_color").and_then(Value::as_str), Some("#abcdef"));
        assert_eq!(custom.get("font").and_then(Value::as_str), Some("serif"));

        assert!(normalize_theme(None).unwrap().is_none());
        assert!(normalize_theme(Some(&Value::Null)).unwrap().is_none());
        assert!(normalize_theme(Some(&value(json!("unknown")))).is_err());
        assert!(normalize_theme(Some(&value(json!({"brand_color": "red"})))).is_err());
        assert!(normalize_theme(Some(&value(json!({"size": "big"})))).is_err());
        assert!(normalize_theme(Some(&value(json!(42)))).is_err());
    }
}
