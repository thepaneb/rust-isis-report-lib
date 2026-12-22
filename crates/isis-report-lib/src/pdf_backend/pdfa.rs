//! PDF/A-specific validation and font CIDSet helpers.

use super::*;

/// Reject transparency and JPEG 2000 constructs that PDF/A-1 forbids.
///
/// Chromium keeps CSS opacity (for example the watermark) as an ExtGState
/// alpha, a soft mask or a transparency group, and PDF/A-1 is PDF 1.4 without
/// transparency. Failing here is better than writing a file that veraPDF will
/// reject.
pub(super) fn validate_pdf_a1_features(document: &Document) -> Result<(), PdfError> {
    fn number(dictionary: &lopdf::Dictionary, key: &[u8]) -> Option<f64> {
        match dictionary.get(key).ok()? {
            Object::Integer(value) => Some(*value as f64),
            Object::Real(value) => Some(f64::from(*value)),
            _ => None,
        }
    }

    fn check_dictionary(dictionary: &lopdf::Dictionary) -> Result<(), PdfError> {
        for key in [b"CA".as_slice(), b"ca"] {
            if number(dictionary, key).is_some_and(|value| value < 1.0) {
                return Err(PdfError::Message(
                    "PDF/A-1 does not allow transparency (alpha < 1); disable the watermark or CSS opacity, or use PDF/A-2 or later"
                        .to_string(),
                ));
            }
        }
        if let Ok(blend) = dictionary.get(b"BM") {
            let unsupported = match blend {
                Object::Name(name) => !matches!(name.as_slice(), b"Normal" | b"Compatible"),
                Object::Array(names) => names
                    .iter()
                    .any(|name| !matches!(name.as_name().unwrap_or_default(), b"Normal" | b"Compatible")),
                _ => false,
            };
            if unsupported {
                return Err(PdfError::Message(
                    "PDF/A-1 does not allow transparency blend modes; use PDF/A-2 or later".to_string(),
                ));
            }
        }
        if dictionary.get(b"SMask").is_ok_and(|mask| mask.as_name().ok() != Some(b"None")) {
            return Err(PdfError::Message(
                "PDF/A-1 does not allow soft masks; use PDF/A-2 or later".to_string(),
            ));
        }
        if let Ok(group) = dictionary.get(b"Group").and_then(Object::as_dict) {
            if group.get(b"S").and_then(Object::as_name).ok() == Some(b"Transparency") {
                return Err(PdfError::Message(
                    "PDF/A-1 does not allow transparency groups; use PDF/A-2 or later".to_string(),
                ));
            }
        }
        Ok(())
    }

    fn has_jpx(object: &Object) -> bool {
        match object {
            Object::Name(name) => name == b"JPXDecode",
            Object::Array(items) => items.iter().any(has_jpx),
            _ => false,
        }
    }

    fn check_object(object: &Object, depth: usize) -> Result<(), PdfError> {
        if depth > 64 {
            return Ok(());
        }
        match object {
            Object::Dictionary(dictionary) => {
                check_dictionary(dictionary)?;
                for (_, value) in dictionary.iter() {
                    check_object(value, depth + 1)?;
                }
            }
            Object::Stream(stream) => {
                check_dictionary(&stream.dict)?;
                if stream.dict.get(b"Filter").is_ok_and(has_jpx) {
                    return Err(PdfError::Message(
                        "PDF/A-1 does not allow JPEG 2000 images (JPXDecode); use PNG or JPEG, or PDF/A-2 or later".to_string(),
                    ));
                }
                for (_, value) in stream.dict.iter() {
                    check_object(value, depth + 1)?;
                }
            }
            Object::Array(items) => {
                for item in items {
                    check_object(item, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    for object in document.objects.values() {
        check_object(object, 0)?;
    }
    Ok(())
}

pub(super) fn add_cid_sets(document: &mut Document) -> Result<(), PdfError> {
    let mut used: HashMap<ObjectId, HashSet<u16>> = HashMap::new();
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for page in pages {
        let fonts: HashMap<Vec<u8>, ObjectId> = document
            .get_dictionary(page)
            .ok()
            .and_then(|page| page.get(b"Resources").ok())
            .and_then(|resources| document.dereference(resources).ok())
            .and_then(|(_, resources)| resources.as_dict().ok())
            .and_then(|resources| resources.get(b"Font").ok())
            .and_then(|fonts| document.dereference(fonts).ok())
            .and_then(|(_, fonts)| fonts.as_dict().ok())
            .map(|fonts| {
                fonts
                    .iter()
                    .filter_map(|(name, font)| Some((name.clone(), font.as_reference().ok()?)))
                    .collect()
            })
            .unwrap_or_default();
        if fonts.is_empty() {
            continue;
        }
        let data = document.get_page_content(page);
        if data.is_empty() {
            continue;
        }
        let Ok(content) = Content::decode(&data) else {
            continue;
        };
        let mut current: Option<ObjectId> = None;
        for operation in content.operations {
            match operation.operator.as_str() {
                "Tf" => {
                    current = operation
                        .operands
                        .first()
                        .and_then(|object| object.as_name().ok())
                        .and_then(|name| fonts.get(name).copied());
                }
                "Tj" | "TJ" => {
                    let Some(font) = current else {
                        continue;
                    };
                    let bucket = used.entry(font).or_default();
                    let mut collect = |object: &Object| {
                        if let Object::String(bytes, _) = object {
                            for pair in bytes.chunks(2) {
                                if pair.len() == 2 {
                                    bucket.insert(u16::from_be_bytes([pair[0], pair[1]]));
                                }
                            }
                        }
                    };
                    match operation.operands.first() {
                        Some(Object::Array(items)) => items.iter().for_each(&mut collect),
                        Some(object) => collect(object),
                        None => {}
                    }
                }
                _ => {}
            }
        }
    }

    let font_ids: Vec<ObjectId> = document
        .objects
        .iter()
        .filter(|(_, object)| {
            object.as_dict().is_ok_and(|dictionary| {
                dictionary.get(b"Type").and_then(Object::as_name).ok() == Some(b"Font")
                    && dictionary.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Type0")
            })
        })
        .map(|(id, _)| *id)
        .collect();

    let mut pending: Vec<(ObjectId, HashSet<u16>)> = Vec::new();
    for font_id in font_ids {
        let Ok(font) = document.get_dictionary(font_id) else {
            continue;
        };
        let Some(descendant) = font
            .get(b"DescendantFonts")
            .ok()
            .and_then(|object| object.as_array().ok())
            .and_then(|fonts| fonts.first())
            .and_then(|font| document.dereference(font).ok())
            .and_then(|(_, font)| font.as_dict().ok())
        else {
            continue;
        };
        let Some(descriptor) = descendant.get(b"FontDescriptor").ok().and_then(|object| object.as_reference().ok()) else {
            continue;
        };
        let mut cids = used.get(&font_id).cloned().unwrap_or_default();
        if let Ok(widths) = descendant.get(b"W") {
            cids.extend(width_cids(widths));
        }
        pending.push((descriptor, cids));
    }

    for (descriptor, cids) in pending {
        let bits = cid_set_bytes(&cids);
        let stream = document.add_object(Stream::new(dictionary! {}, bits));
        if let Ok(dictionary) = document.get_dictionary_mut(descriptor) {
            dictionary.set("CIDSet", Object::Reference(stream));
        }
    }
    Ok(())
}

pub(super) fn width_cids(widths: &Object) -> HashSet<u16> {
    let mut cids = HashSet::new();
    let Ok(items) = widths.as_array() else {
        return cids;
    };
    let mut index = 0;
    while index < items.len() {
        let Ok(first) = items[index].as_i64() else {
            break;
        };
        index += 1;
        let Some(next) = items.get(index) else {
            break;
        };
        match next {
            Object::Array(entries) => {
                for offset in 0..entries.len() {
                    if let Ok(cid) = u16::try_from(first + offset as i64) {
                        cids.insert(cid);
                    }
                }
                index += 1;
            }
            other => {
                let Ok(last) = other.as_i64() else {
                    break;
                };
                for cid in first.max(0)..=last.min(i64::from(u16::MAX)) {
                    cids.insert(cid as u16);
                }
                index += 2;
            }
        }
    }
    cids
}

pub(super) fn cid_set_bytes(cids: &HashSet<u16>) -> Vec<u8> {
    let Some(maximum) = cids.iter().max() else {
        return vec![0];
    };
    let mut bytes = vec![0u8; usize::from(*maximum) / 8 + 1];
    for cid in cids {
        let cid = usize::from(*cid);
        bytes[cid / 8] |= 1 << (7 - cid % 8);
    }
    bytes
}

/// Map table row-group types not present in PDF 1.4 to a standard type for PDF/A-1.
pub(super) fn add_table_role_map(document: &mut Document) -> Result<(), PdfError> {
    let struct_root_id = document
        .catalog()
        .map_err(|error| PdfError::Message(format!("Cannot read the generated PDF catalog: {error}")))?
        .get(b"StructTreeRoot")
        .ok()
        .and_then(|object| object.as_reference().ok());
    let Some(struct_root_id) = struct_root_id else {
        return Ok(());
    };
    let mut role_map = document
        .get_dictionary(struct_root_id)
        .ok()
        .and_then(|dictionary| dictionary.get(b"RoleMap").ok())
        .and_then(|object| match object {
            Object::Dictionary(dictionary) => Some(dictionary.clone()),
            Object::Reference(id) => document.get_object(*id).ok().and_then(|object| object.as_dict().ok()).cloned(),
            _ => None,
        })
        .unwrap_or_default();
    for name in [b"THead".as_slice(), b"TBody".as_slice(), b"TFoot".as_slice()] {
        role_map.set(name.to_vec(), Object::Name(b"Table".to_vec()));
    }
    document
        .get_dictionary_mut(struct_root_id)
        .map_err(|error| PdfError::Message(format!("Cannot edit the structure tree root: {error}")))?
        .set("RoleMap", Object::Dictionary(role_map));
    Ok(())
}
