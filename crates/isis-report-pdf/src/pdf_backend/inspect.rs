//! PDF inspection: security metadata and embedded-font audits.

use super::*;
use crate::value::Value;
use indexmap::IndexMap;

pub(super) fn permissions_from_lopdf(bits: LopdfPermissions) -> PdfPermissions {
    PdfPermissions {
        print: bits.contains(LopdfPermissions::PRINTABLE),
        print_high_quality: bits.contains(LopdfPermissions::PRINTABLE_IN_HIGH_QUALITY),
        modify: bits.contains(LopdfPermissions::MODIFIABLE),
        copy: bits.contains(LopdfPermissions::COPYABLE),
        annotate: bits.contains(LopdfPermissions::ANNOTABLE),
        fill_forms: bits.contains(LopdfPermissions::FILLABLE),
        assemble: bits.contains(LopdfPermissions::ASSEMBLABLE),
    }
}

/// Inspect the security metadata of a PDF.
///
/// Encrypted PDFs require the user or owner password; unencrypted PDFs ignore
/// it. A wrong or missing password fails closed.
pub fn inspect_pdf_security(pdf: &[u8], password: Option<&str>) -> Result<PdfSecurityInfo, PdfError> {
    let document = match password {
        Some(password) => Document::load_mem_with_options(pdf, lopdf::LoadOptions::with_password(password)),
        None => Document::load_mem(pdf),
    }
    .map_err(|error| match error {
        lopdf::Error::InvalidPassword => PdfError::Message("invalid PDF password".to_string()),
        other => PdfError::Message(format!("cannot parse the PDF: {other}")),
    })?;
    if document.is_encrypted() {
        return Err(PdfError::Message(
            "encrypted PDFs require a password; pass one to inspect them".to_string(),
        ));
    }
    Ok(match document.encryption_state.as_ref() {
        Some(state) => PdfSecurityInfo {
            encrypted: true,
            version: state.version(),
            revision: state.revision(),
            key_length: state.key_length(),
            encrypt_metadata: state.encrypt_metadata(),
            permissions: permissions_from_lopdf(state.permissions()),
        },
        None => PdfSecurityInfo {
            encrypted: false,
            version: 0,
            revision: 0,
            key_length: None,
            encrypt_metadata: false,
            permissions: PdfPermissions::all(),
        },
    })
}

/// Inspect the fonts in a PDF and report which ones embed their font files.
pub fn audit_pdf_fonts(pdf: &[u8]) -> Result<PdfFontAudit, PdfError> {
    audit_pdf_fonts_with_password(pdf, None)
}

/// Audit font embedding in a PDF that may be encrypted.
///
/// Pass the user or owner password for encrypted input; `None` behaves like
/// [`audit_pdf_fonts`] and fails closed on encrypted PDFs.
pub fn audit_pdf_fonts_with_password(pdf: &[u8], password: Option<&str>) -> Result<PdfFontAudit, PdfError> {
    let document = load_pdf_with_password(pdf, password)
        .map_err(|error| PdfError::Message(format!("Cannot parse the PDF for the font audit: {error}")))?;
    let mut descendant_ids = std::collections::HashSet::new();
    for object in document.objects.values() {
        let Object::Dictionary(font) = object else {
            continue;
        };
        if !is_font_dictionary(font) || font_subtype(font).as_deref() != Some("Type0") {
            continue;
        }
        if let Ok(descendants) = font.get(b"DescendantFonts").and_then(Object::as_array) {
            for descendant in descendants {
                if let Ok(id) = descendant.as_reference() {
                    descendant_ids.insert(id);
                }
            }
        }
    }

    let mut fonts = Vec::new();
    for (id, object) in &document.objects {
        if descendant_ids.contains(id) {
            continue;
        }
        let Object::Dictionary(font) = object else {
            continue;
        };
        if !is_font_dictionary(font) {
            continue;
        }
        let subtype = font_subtype(font);
        let (name, font_file) = if subtype.as_deref() == Some("Type0") {
            audit_type0_font(&document, font)
        } else if subtype.as_deref() == Some("Type3") {
            (font_name(font).unwrap_or_else(|| "Type3".to_string()), None)
        } else {
            let descriptor = font
                .get(b"FontDescriptor")
                .ok()
                .and_then(|object| resolve_dictionary(&document, object));
            (
                font_name(font).unwrap_or_else(|| "Unnamed".to_string()),
                descriptor.and_then(|descriptor| font_file_key(&document, descriptor)),
            )
        };
        let embedded = subtype.as_deref() == Some("Type3") || font_file.is_some();
        fonts.push(PdfFontInfo {
            name,
            subtype,
            embedded,
            font_file,
        });
    }
    fonts.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.subtype.cmp(&right.subtype))
            .then_with(|| left.font_file.cmp(&right.font_file))
    });
    fonts.dedup();
    Ok(PdfFontAudit { fonts })
}

pub(super) fn is_font_dictionary(dictionary: &lopdf::Dictionary) -> bool {
    dictionary
        .get(b"Type")
        .ok()
        .and_then(|object| object.as_name().ok())
        .is_some_and(|name| name == b"Font")
        || dictionary.has(b"BaseFont")
}

pub(super) fn font_subtype(dictionary: &lopdf::Dictionary) -> Option<String> {
    dictionary
        .get(b"Subtype")
        .ok()
        .and_then(|object| object.as_name().ok())
        .map(|name| String::from_utf8_lossy(name).into_owned())
}

pub(super) fn font_name(dictionary: &lopdf::Dictionary) -> Option<String> {
    match dictionary.get(b"BaseFont").ok()? {
        Object::Name(name) => Some(String::from_utf8_lossy(name).into_owned()),
        Object::String(text, _) => Some(String::from_utf8_lossy(text).into_owned()),
        _ => None,
    }
}

pub(super) fn resolve_dictionary<'a>(document: &'a Document, object: &'a Object) -> Option<&'a lopdf::Dictionary> {
    match object {
        Object::Dictionary(dictionary) => Some(dictionary),
        Object::Reference(id) => document.get_object(*id).ok().and_then(|object| object.as_dict().ok()),
        _ => None,
    }
}

pub(super) fn resolves_to_stream(document: &Document, object: &Object) -> bool {
    match object {
        Object::Stream(_) => true,
        Object::Reference(id) => document.get_object(*id).is_ok_and(|object| matches!(object, Object::Stream(_))),
        _ => false,
    }
}

pub(super) fn font_file_key(document: &Document, descriptor: &lopdf::Dictionary) -> Option<String> {
    for key in [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"] {
        if descriptor.get(key).is_ok_and(|object| resolves_to_stream(document, object)) {
            return Some(String::from_utf8_lossy(key).into_owned());
        }
    }
    None
}

pub(super) fn audit_type0_font(document: &Document, font: &lopdf::Dictionary) -> (String, Option<String>) {
    let mut name = font_name(font);
    let mut font_file = None;
    if let Ok(descendants) = font.get(b"DescendantFonts").and_then(Object::as_array) {
        for descendant in descendants {
            let Some(descendant) = resolve_dictionary(document, descendant) else {
                continue;
            };
            if name.is_none() {
                name = font_name(descendant);
            }
            let descriptor = descendant
                .get(b"FontDescriptor")
                .ok()
                .and_then(|object| resolve_dictionary(document, object));
            if let Some(key) = descriptor.and_then(|descriptor| font_file_key(document, descriptor)) {
                font_file = Some(key);
                break;
            }
        }
    }
    if font_file.is_none() {
        let descriptor = font
            .get(b"FontDescriptor")
            .ok()
            .and_then(|object| resolve_dictionary(document, object));
        font_file = descriptor.and_then(|descriptor| font_file_key(document, descriptor));
    }
    (name.unwrap_or_else(|| "Type0".to_string()), font_file)
}

/// Load a PDF, optionally decrypting it with a user or owner password.
///
/// Without a password, encrypted input is left encrypted and rejected by the
/// callers that need decrypted objects.
pub(crate) fn load_pdf_with_password(pdf: &[u8], password: Option<&str>) -> Result<Document, PdfError> {
    let document = match password {
        Some(password) => Document::load_mem_with_options(pdf, lopdf::LoadOptions::with_password(password)),
        None => Document::load_mem(pdf),
    };
    let document = document.map_err(|error| match error {
        lopdf::Error::InvalidPassword => PdfError::Message("invalid PDF password".to_string()),
        other => PdfError::Message(format!("cannot parse the PDF: {other}")),
    })?;
    if document.is_encrypted() {
        return Err(PdfError::Message(
            "encrypted PDFs require a password; use the *_with_password functions or decrypt the file first".to_string(),
        ));
    }
    Ok(document)
}

/// Maximum structure-tree depth before giving up.
const MAX_INSPECT_DEPTH: usize = 256;

/// Decode a PDF text string (UTF-16BE with BOM, else UTF-8).
fn text_string(object: &Object) -> Option<String> {
    let Object::String(bytes, _) = object else {
        return None;
    };
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .map(|pair| u16::from_be_bytes([pair[0], *pair.get(1).unwrap_or(&0)]))
            .collect();
        Some(String::from_utf16_lossy(&units))
    } else {
        Some(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// Dump the structure tree of a PDF as JSON (role, alt text, MCIDs, children).
///
/// Encrypted PDFs require the user or owner password; a wrong or missing
/// password fails closed.
pub fn inspect_pdf_structure(pdf: &[u8], password: Option<&str>) -> Result<Value, PdfError> {
    let document = match password {
        Some(password) => Document::load_mem_with_options(pdf, lopdf::LoadOptions::with_password(password)),
        None => Document::load_mem(pdf),
    }
    .map_err(|error| match error {
        lopdf::Error::InvalidPassword => PdfError::Message("invalid PDF password".to_string()),
        other => PdfError::Message(format!("cannot parse the PDF: {other}")),
    })?;
    let catalog = document
        .catalog()
        .map_err(|error| PdfError::Message(format!("cannot read the PDF catalog: {error}")))?;
    let Some(root) = catalog.get(b"StructTreeRoot").ok() else {
        return Ok(Value::Array(Vec::new()));
    };
    let root = resolve_dictionary(&document, root).ok_or_else(|| PdfError::Message("invalid StructTreeRoot".to_string()))?;
    let mut visited = HashSet::new();
    let children = structure_children(&document, root, &mut visited, 0)?;
    Ok(Value::Array(children))
}

fn structure_children(
    document: &Document,
    dictionary: &lopdf::Dictionary,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) -> Result<Vec<Value>, PdfError> {
    if depth > MAX_INSPECT_DEPTH {
        return Err(PdfError::Message("structure tree is nested too deeply".to_string()));
    }
    let kids: Vec<Object> = match dictionary.get(b"K") {
        Ok(Object::Array(items)) => items.clone(),
        Ok(other) => vec![other.clone()],
        Err(_) => Vec::new(),
    };
    let mut out = Vec::new();
    for kid in kids {
        match &kid {
            Object::Reference(id) => {
                if !visited.insert(*id) {
                    continue;
                }
                let Ok(object) = document.get_object(*id) else {
                    continue;
                };
                match object {
                    Object::Dictionary(child) => out.push(structure_node(document, child, *id, visited, depth + 1)?),
                    Object::Integer(mcid) => out.push(mcid_node(*mcid)),
                    _ => {}
                }
            }
            Object::Dictionary(child) => out.push(structure_node(document, child, (0, 0), visited, depth + 1)?),
            Object::Integer(mcid) => out.push(mcid_node(*mcid)),
            _ => {}
        }
    }
    Ok(out)
}

fn mcid_node(mcid: i64) -> Value {
    Value::Object(IndexMap::from([("mcid".to_string(), Value::Int(mcid))]))
}

fn structure_node(
    document: &Document,
    dictionary: &lopdf::Dictionary,
    id: ObjectId,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) -> Result<Value, PdfError> {
    let mut node = IndexMap::new();
    node.insert("object".to_string(), Value::String(format!("{} {}", id.0, id.1)));
    let role = dictionary
        .get(b"S")
        .ok()
        .and_then(|object| object.as_name().ok())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .unwrap_or_else(|| "Unknown".to_string());
    node.insert("role".to_string(), Value::String(role));
    if let Some(title) = dictionary.get(b"T").ok().and_then(text_string) {
        node.insert("title".to_string(), Value::String(title));
    }
    if let Some(alt) = dictionary.get(b"Alt").ok().and_then(text_string) {
        node.insert("alt".to_string(), Value::String(alt));
    }
    if let Some(actual) = dictionary.get(b"ActualText").ok().and_then(text_string) {
        node.insert("actual_text".to_string(), Value::String(actual));
    }
    let children = structure_children(document, dictionary, visited, depth)?;
    if !children.is_empty() {
        node.insert("children".to_string(), Value::Array(children));
    }
    Ok(Value::Object(node))
}

/// Indented text rendering of an [`inspect_pdf_structure`] result.
pub fn structure_text(structure: &Value) -> String {
    let mut out = String::new();
    render_structure_text(structure, 0, &mut out);
    out
}

fn render_structure_text(value: &Value, depth: usize, out: &mut String) {
    if let Some(items) = value.as_array() {
        for item in items {
            render_structure_text(item, depth, out);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    let indent = "  ".repeat(depth);
    if let Some(mcid) = object.get("mcid").and_then(Value::as_i64) {
        out.push_str(&format!("{indent}MCID {mcid}\n"));
        return;
    }
    let role = object.get("role").and_then(Value::as_str).unwrap_or("Unknown");
    out.push_str(&format!("{indent}{role}"));
    if let Some(title) = object.get("title").and_then(Value::as_str) {
        out.push_str(&format!(" {title:?}"));
    }
    if let Some(alt) = object.get("alt").and_then(Value::as_str) {
        out.push_str(&format!(" alt={alt:?}"));
    }
    out.push('\n');
    if let Some(children) = object.get("children").and_then(Value::as_array) {
        for child in children {
            render_structure_text(child, depth + 1, out);
        }
    }
}
