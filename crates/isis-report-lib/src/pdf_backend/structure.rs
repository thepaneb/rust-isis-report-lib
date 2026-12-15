//! Structure-tree repairs for PDF/UA, destinations, outlines and links.

use super::*;

pub(super) fn existing_dictionary(document: &Document, catalog: &lopdf::Dictionary, key: &[u8]) -> lopdf::Dictionary {
    catalog
        .get(key)
        .ok()
        .and_then(|object| match object {
            Object::Dictionary(dictionary) => Some(dictionary.clone()),
            Object::Reference(id) => document.get_object(*id).ok().and_then(|object| object.as_dict().ok()).cloned(),
            _ => None,
        })
        .unwrap_or_default()
}

pub(super) fn wrap_untagged_operations(operations: Vec<Operation>) -> Vec<Operation> {
    fn flush(output: &mut Vec<Operation>, pending: &mut Vec<Operation>) {
        if pending.is_empty() {
            return;
        }
        output.push(Operation::new("BMC", vec![Object::Name(b"Artifact".to_vec())]));
        output.append(pending);
        output.push(Operation::new("EMC", Vec::new()));
    }

    let mut output = Vec::with_capacity(operations.len() + 8);
    let mut pending = Vec::new();
    let mut marked_depth = 0usize;
    for operation in operations {
        match operation.operator.as_str() {
            "BMC" | "BDC" => {
                flush(&mut output, &mut pending);
                output.push(operation);
                marked_depth += 1;
            }
            "EMC" => {
                if marked_depth == 0 {
                    // Chromium can emit an orphan EMC before its footer content.
                    continue;
                }
                flush(&mut output, &mut pending);
                output.push(operation);
                marked_depth -= 1;
            }
            _ if marked_depth == 0 => pending.push(operation),
            _ => {
                flush(&mut output, &mut pending);
                output.push(operation);
            }
        }
    }
    flush(&mut output, &mut pending);
    output
}

pub(super) fn mark_untagged_content_as_artifacts(document: &mut Document) -> Result<(), PdfError> {
    let pages: Vec<_> = document.get_pages().into_values().collect();
    for page_id in pages {
        let data = document.get_page_content(page_id);
        if data.is_empty() {
            continue;
        }
        let mut content =
            Content::decode(&data).map_err(|error| PdfError::Message(format!("Cannot decode the page content for PDF/UA: {error}")))?;
        content.operations = wrap_untagged_operations(std::mem::take(&mut content.operations));
        let encoded = content
            .encode()
            .map_err(|error| PdfError::Message(format!("Cannot encode the page content for PDF/UA: {error}")))?;
        let stream_id = document.add_object(Stream::new(dictionary! {}, encoded));
        let page = document
            .get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(|error| PdfError::Message(format!("Cannot update the page content for PDF/UA: {error}")))?;
        page.set("Contents", Object::Reference(stream_id));
    }
    Ok(())
}

pub(super) fn pdf_text_string(value: &str) -> Object {
    if value.is_ascii() {
        return Object::string_literal(value);
    }
    let mut bytes = vec![0xFE, 0xFF];
    for unit in value.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, lopdf::StringFormat::Literal)
}

pub(super) fn apply_link_contents(document: &mut Document, toc_titles: &BTreeMap<String, String>) {
    let pages: Vec<_> = document.get_pages().into_values().collect();
    for page_id in pages {
        let annots = document
            .get_dictionary(page_id)
            .ok()
            .and_then(|page| page.get(b"Annots").ok())
            .and_then(|object| object.as_array().ok())
            .cloned()
            .unwrap_or_default();
        for annot_ref in annots {
            let Ok(annot_id) = annot_ref.as_reference() else {
                continue;
            };
            let Ok(annot) = document.get_dictionary_mut(annot_id) else {
                continue;
            };
            if annot.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Link") {
                continue;
            }
            if annot.get(b"Contents").is_ok() {
                continue;
            }
            let destination = annot
                .get(b"Dest")
                .ok()
                .and_then(|dest| dest.as_name().ok().or_else(|| dest.as_str().ok()));
            let title = destination
                .and_then(|destination| std::str::from_utf8(destination).ok())
                .and_then(|destination| toc_titles.get(destination))
                .cloned()
                .or_else(|| {
                    annot
                        .get(b"A")
                        .ok()
                        .and_then(|action| action.as_dict().ok())
                        .and_then(|action| action.get(b"URI").ok())
                        .and_then(|uri| uri.as_str().ok())
                        .map(|uri| String::from_utf8_lossy(uri).into_owned())
                });
            if let Some(title) = title {
                annot.set("Contents", pdf_text_string(&title));
            }
        }
    }
}

pub(super) const MAX_STRUCTURE_DEPTH: usize = 256;

pub(super) fn object_number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(value) => Some(*value as f64),
        Object::Real(value) => Some(f64::from(*value)),
        _ => None,
    }
}

pub(super) fn structure_k(document: &Document, id: ObjectId) -> Vec<Object> {
    match document.get_dictionary(id).ok().and_then(|dictionary| dictionary.get(b"K").ok()) {
        Some(Object::Array(items)) => items.clone(),
        Some(item) => vec![item.clone()],
        None => Vec::new(),
    }
}

pub(super) fn set_structure_k(document: &mut Document, id: ObjectId, items: Vec<Object>) -> Result<(), PdfError> {
    let dictionary = document
        .get_dictionary_mut(id)
        .map_err(|error| PdfError::Message(format!("Cannot edit a structure element: {error}")))?;
    match items.len() {
        1 => dictionary.set("K", items.into_iter().next().unwrap()),
        _ => dictionary.set("K", Object::Array(items)),
    }
    Ok(())
}

pub(super) fn structure_kind(document: &Document, id: ObjectId) -> Option<Vec<u8>> {
    document
        .get_dictionary(id)
        .ok()
        .and_then(|dictionary| dictionary.get(b"S").ok())
        .and_then(|object| object.as_name().ok())
        .map(<[u8]>::to_vec)
}

pub(super) fn is_content_item(object: &Object) -> bool {
    match object {
        Object::Integer(_) => true,
        Object::Dictionary(dictionary) => {
            dictionary.get(b"MCID").is_ok() || dictionary.get(b"Type").and_then(Object::as_name).ok() == Some(b"MCR")
        }
        _ => false,
    }
}

pub(super) fn new_structure_element(document: &mut Document, kind: &[u8], parent: ObjectId, kid: Object) -> ObjectId {
    document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => Object::Name(kind.to_vec()),
        "P" => Object::Reference(parent),
        "K" => kid,
    })
}

pub(super) fn first_structure_child(document: &Document, id: ObjectId) -> Option<ObjectId> {
    structure_k(document, id).iter().find_map(|item| item.as_reference().ok())
}

pub(super) fn flatten_non_struct(
    document: &mut Document,
    id: ObjectId,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) -> Result<(), PdfError> {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return Ok(());
    }
    let items = structure_k(document, id);
    let mut flattened = Vec::with_capacity(items.len());
    for item in items {
        let Some(child_id) = item.as_reference().ok() else {
            flattened.push(item);
            continue;
        };
        if structure_kind(document, child_id).as_deref() == Some(b"NonStruct") {
            flatten_non_struct(document, child_id, visited, depth + 1)?;
            flattened.extend(structure_k(document, child_id));
        } else {
            flatten_non_struct(document, child_id, visited, depth + 1)?;
            flattened.push(item);
        }
    }
    set_structure_k(document, id, flattened)
}

pub(super) fn repair_content_items(
    document: &mut Document,
    id: ObjectId,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) -> Result<(), PdfError> {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return Ok(());
    }
    let kind = structure_kind(document, id);
    let items = structure_k(document, id);
    let mut repaired = Vec::with_capacity(items.len());
    for item in items {
        if is_content_item(&item) {
            let wrapper = match kind.as_deref() {
                Some(b"Document") => new_structure_element(document, b"P", id, item),
                Some(b"Table") => {
                    let cell = new_structure_element(document, b"TD", id, item);
                    let row = new_structure_element(document, b"TR", id, Object::Reference(cell));
                    if let Ok(cell) = document.get_dictionary_mut(cell) {
                        cell.set("P", Object::Reference(row));
                    }
                    row
                }
                Some(b"TR") => new_structure_element(document, b"TD", id, item),
                Some(b"LI") => new_structure_element(document, b"LBody", id, item),
                _ => new_structure_element(document, b"Span", id, item),
            };
            repaired.push(Object::Reference(wrapper));
        } else {
            if let Ok(child_id) = item.as_reference() {
                repair_content_items(document, child_id, visited, depth + 1)?;
            }
            repaired.push(item);
        }
    }
    set_structure_k(document, id, repaired)
}

pub(super) fn collect_table_rows(document: &Document, id: ObjectId, rows: &mut Vec<ObjectId>, depth: usize) {
    if depth > 4 {
        return;
    }
    for item in structure_k(document, id) {
        let Some(child_id) = item.as_reference().ok() else {
            continue;
        };
        match structure_kind(document, child_id).as_deref() {
            Some(b"TR") => rows.push(child_id),
            Some(b"THead" | b"TBody" | b"TFoot") => collect_table_rows(document, child_id, rows, depth + 1),
            _ => {}
        }
    }
}

pub(super) fn table_cells(document: &Document, row: ObjectId) -> Vec<ObjectId> {
    structure_k(document, row)
        .into_iter()
        .filter_map(|item| item.as_reference().ok())
        .filter(|id| matches!(structure_kind(document, *id).as_deref(), Some(b"TD" | b"TH")))
        .collect()
}

pub(super) fn pad_table_rows(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) -> Result<(), PdfError> {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return Ok(());
    }
    if structure_kind(document, id).as_deref() == Some(b"Table") {
        let mut rows = Vec::new();
        collect_table_rows(document, id, &mut rows, 0);
        let widest = rows.iter().map(|row| table_cells(document, *row).len()).max().unwrap_or(0);
        for row in rows {
            let cells = table_cells(document, row).len();
            if cells >= widest {
                continue;
            }
            let mut items = structure_k(document, row);
            for _ in cells..widest {
                let cell = new_structure_element(document, b"TD", row, Object::Array(Vec::new()));
                items.push(Object::Reference(cell));
            }
            set_structure_k(document, row, items)?;
        }
    }
    let children: Vec<ObjectId> = structure_k(document, id)
        .iter()
        .filter_map(|item| item.as_reference().ok())
        .collect();
    for child in children {
        pad_table_rows(document, child, visited, depth + 1)?;
    }
    Ok(())
}

pub(super) fn fix_parent_entries(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return;
    }
    let children: Vec<ObjectId> = structure_k(document, id)
        .iter()
        .filter_map(|item| item.as_reference().ok())
        .collect();
    for child in children {
        if let Ok(dictionary) = document.get_dictionary_mut(child) {
            dictionary.set("P", Object::Reference(id));
        }
        fix_parent_entries(document, child, visited, depth + 1);
    }
}

/// Structure element references and text positions for destination rewriting.
pub(super) struct DestinationMap {
    pub(super) page_first: HashMap<ObjectId, ObjectId>,
    pub(super) mcid_elements: HashMap<(ObjectId, i64), ObjectId>,
    pub(super) mcid_positions: HashMap<(ObjectId, i64), f64>,
    pub(super) fallback: ObjectId,
}

pub(super) fn collect_destination_map(
    document: &Document,
    id: ObjectId,
    map: &mut DestinationMap,
    page: Option<ObjectId>,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return;
    }
    let page = document
        .get_dictionary(id)
        .ok()
        .and_then(|dictionary| dictionary.get(b"Pg").ok())
        .and_then(|object| object.as_reference().ok())
        .or(page);
    if let Some(page) = page {
        map.page_first.entry(page).or_insert(id);
    }
    for item in structure_k(document, id) {
        match item {
            Object::Integer(mcid) => {
                if let Some(page) = page {
                    map.mcid_elements.insert((page, mcid), id);
                }
            }
            Object::Dictionary(dictionary) => {
                if let Some(mcid) = dictionary.get(b"MCID").ok().and_then(|object| object.as_i64().ok()) {
                    let target_page = dictionary.get(b"Pg").ok().and_then(|object| object.as_reference().ok()).or(page);
                    if let Some(page) = target_page {
                        map.mcid_elements.insert((page, mcid), id);
                    }
                }
            }
            Object::Reference(child) => collect_destination_map(document, child, map, page, visited, depth + 1),
            _ => {}
        }
    }
}

pub(super) fn page_text_positions(document: &Document, page: ObjectId) -> Vec<(i64, f64)> {
    let data = document.get_page_content(page);
    if data.is_empty() {
        return Vec::new();
    }
    let Ok(content) = Content::decode(&data) else {
        return Vec::new();
    };
    let mut positions: Vec<(i64, f64)> = Vec::new();
    let mut stack: Vec<Option<i64>> = Vec::new();
    let mut text_y = 0.0f64;
    for operation in content.operations {
        match operation.operator.as_str() {
            "BDC" => {
                let mcid = operation
                    .operands
                    .last()
                    .and_then(|object| object.as_dict().ok())
                    .and_then(|dictionary| dictionary.get(b"MCID").ok())
                    .and_then(|object| object.as_i64().ok());
                stack.push(mcid);
            }
            "BMC" => stack.push(None),
            "EMC" => {
                stack.pop();
            }
            "Tm" => {
                if let Some(y) = operation.operands.get(5).and_then(object_number) {
                    text_y = y;
                }
            }
            "Td" | "TD" => {
                if let Some(y) = operation.operands.get(1).and_then(object_number) {
                    text_y += y;
                }
            }
            "Tj" | "TJ" | "'" | "\"" => {
                if let Some(Some(mcid)) = stack.last() {
                    match positions.iter_mut().find(|(existing, _)| existing == mcid) {
                        Some((_, position)) => *position = position.min(text_y),
                        None => positions.push((*mcid, text_y)),
                    }
                }
            }
            _ => {}
        }
    }
    positions
}

pub(super) fn lookup_name_tree(document: &Document, node: &lopdf::Dictionary, name: &[u8], depth: usize) -> Option<Object> {
    if depth > MAX_STRUCTURE_DEPTH {
        return None;
    }
    if let Ok(names) = node.get(b"Names").and_then(Object::as_array) {
        for pair in names.chunks(2) {
            if pair.len() != 2 {
                continue;
            }
            if pair[0].as_str().ok() == Some(name) {
                return Some(pair[1].clone());
            }
        }
    }
    if let Ok(kids) = node.get(b"Kids").and_then(Object::as_array) {
        for kid in kids {
            if let Ok((_, kid)) = document.dereference(kid) {
                if let Ok(kid) = kid.as_dict() {
                    if let Some(found) = lookup_name_tree(document, kid, name, depth + 1) {
                        return Some(found);
                    }
                }
            }
        }
    }
    None
}

pub(super) fn named_destination(document: &Document, name: &[u8]) -> Option<Object> {
    let catalog = document.catalog().ok()?;
    if let Ok(dests) = catalog.get(b"Dests") {
        if let Ok((_, dests)) = document.dereference(dests) {
            if let Ok(dests) = dests.as_dict() {
                if let Ok(value) = dests.get(name) {
                    return Some(value.clone());
                }
            }
        }
    }
    let names = catalog
        .get(b"Names")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, object)| object.as_dict().ok())?;
    let tree = names
        .get(b"Dests")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, object)| object.as_dict().ok())?;
    lookup_name_tree(document, tree, name, 0)
}

pub(super) fn destination_array(document: &Document, destination: &Object) -> Option<Vec<Object>> {
    let mut destination = destination.clone();
    if let Object::Name(name) | Object::String(name, _) = &destination {
        destination = named_destination(document, name)?;
    }
    let destination = match destination {
        Object::Array(array) => array,
        Object::Dictionary(dictionary) => dictionary.get(b"D").ok()?.as_array().ok()?.clone(),
        Object::Reference(id) => match document.get_object(id).ok()? {
            Object::Array(array) => array.clone(),
            Object::Dictionary(dictionary) => dictionary.get(b"D").ok()?.as_array().ok()?.clone(),
            _ => return None,
        },
        _ => return None,
    };
    Some(destination)
}

pub(super) fn destination_y(array: &[Object]) -> Option<f64> {
    let kind = array.get(1)?.as_name().ok()?;
    match kind {
        b"XYZ" => array.get(3).and_then(object_number),
        b"FitH" | b"FitBH" => array.get(2).and_then(object_number),
        _ => None,
    }
}

pub(super) fn structure_destination(document: &Document, destination: &Object, map: &DestinationMap) -> Option<Object> {
    let array = destination_array(document, destination)?;
    let page = array.first()?.as_reference().ok()?;
    let element = destination_y(&array)
        .and_then(|y| {
            let candidates: Vec<(i64, f64)> = map
                .mcid_positions
                .iter()
                .filter(|((candidate_page, _), _)| *candidate_page == page)
                .map(|((_, mcid), position)| (*mcid, *position))
                .collect();
            candidates
                .into_iter()
                .min_by(|(_, left), (_, right)| {
                    (left - y)
                        .abs()
                        .partial_cmp(&(right - y).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .and_then(|(mcid, _)| map.mcid_elements.get(&(page, mcid)).copied())
        })
        .or_else(|| map.page_first.get(&page).copied())
        .unwrap_or(map.fallback);
    let mut converted = Vec::with_capacity(array.len());
    converted.push(Object::Reference(element));
    converted.extend(array.into_iter().skip(1));
    Some(Object::Array(converted))
}

pub(super) fn apply_structure_destinations(document: &mut Document) -> Result<(), PdfError> {
    let struct_root_id = document
        .catalog()
        .map_err(|error| PdfError::Message(format!("Cannot read the generated PDF catalog: {error}")))?
        .get(b"StructTreeRoot")
        .map_err(|error| PdfError::Message(format!("Cannot read the structure tree root: {error}")))?
        .as_reference()
        .map_err(|error| PdfError::Message(format!("Cannot read the structure tree root: {error}")))?;
    let document_element = first_structure_child(document, struct_root_id)
        .ok_or_else(|| PdfError::Message("The structure tree has no Document element".to_string()))?;
    let mut map = DestinationMap {
        page_first: HashMap::new(),
        mcid_elements: HashMap::new(),
        mcid_positions: HashMap::new(),
        fallback: document_element,
    };
    let mut visited = HashSet::new();
    collect_destination_map(document, document_element, &mut map, None, &mut visited, 0);
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for page in pages {
        for (mcid, position) in page_text_positions(document, page) {
            map.mcid_positions.insert((page, mcid), position);
        }
    }

    // Outline items: convert /Dest and GoTo /D arrays.
    let mut outline_items = Vec::new();
    if let Ok(outlines) = document.catalog().and_then(|catalog| catalog.get(b"Outlines")) {
        if let Ok(outlines) = outlines.as_reference() {
            collect_outline_items(document, outlines, &mut outline_items, &mut HashSet::new(), 0);
        }
    }
    for item in outline_items {
        let destination = document
            .get_dictionary(item)
            .ok()
            .and_then(|dictionary| dictionary.get(b"Dest").ok())
            .cloned();
        let converted = destination
            .as_ref()
            .and_then(|destination| structure_destination(document, destination, &map));
        if let (Some(converted), Ok(dictionary)) = (converted, document.get_dictionary_mut(item)) {
            dictionary.set("Dest", converted);
        }
    }

    // Link annotations and GoTo actions.
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for page in pages {
        let annots = document
            .get_dictionary(page)
            .ok()
            .and_then(|page| page.get(b"Annots").ok())
            .and_then(|object| object.as_array().ok())
            .cloned()
            .unwrap_or_default();
        for annot in annots {
            let Some(annot_id) = annot.as_reference().ok() else {
                continue;
            };
            let Some(subtype) = document
                .get_dictionary(annot_id)
                .ok()
                .and_then(|dictionary| dictionary.get(b"Subtype").ok())
                .and_then(|object| object.as_name().ok())
            else {
                continue;
            };
            if subtype != b"Link" {
                continue;
            }
            let destination = document
                .get_dictionary(annot_id)
                .ok()
                .and_then(|dictionary| dictionary.get(b"Dest").ok())
                .cloned();
            let converted = destination
                .as_ref()
                .and_then(|destination| structure_destination(document, destination, &map));
            let action_converted = document
                .get_dictionary(annot_id)
                .ok()
                .and_then(|dictionary| dictionary.get(b"A").ok())
                .and_then(|action| action.as_dict().ok())
                .and_then(|action| {
                    if action.get(b"S").and_then(Object::as_name).ok() != Some(b"GoTo") {
                        return None;
                    }
                    let destination = action.get(b"D").ok()?;
                    structure_destination(document, destination, &map)
                });
            if let Ok(dictionary) = document.get_dictionary_mut(annot_id) {
                if let Some(converted) = converted {
                    dictionary.set("Dest", converted);
                }
                if let Some(converted) = action_converted {
                    if let Ok(action) = dictionary.get_mut(b"A").and_then(Object::as_dict_mut) {
                        action.set("D", converted);
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn collect_outline_items(
    document: &Document,
    node: ObjectId,
    items: &mut Vec<ObjectId>,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(node) {
        return;
    }
    let first = document
        .get_dictionary(node)
        .ok()
        .and_then(|dictionary| dictionary.get(b"First").ok())
        .and_then(|object| object.as_reference().ok());
    let mut current = first;
    while let Some(id) = current {
        items.push(id);
        collect_outline_items(document, id, items, visited, depth + 1);
        current = document
            .get_dictionary(id)
            .ok()
            .and_then(|dictionary| dictionary.get(b"Next").ok())
            .and_then(|object| object.as_reference().ok());
        if current.is_some_and(|next| visited.contains(&next)) {
            break;
        }
    }
}

pub(super) fn ensure_figure_alt(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return;
    }
    let children: Vec<ObjectId> = structure_k(document, id)
        .iter()
        .filter_map(|item| item.as_reference().ok())
        .collect();
    for child in &children {
        ensure_figure_alt(document, *child, visited, depth + 1);
    }
    if structure_kind(document, id).as_deref() != Some(b"Figure") {
        return;
    }
    let has_alt = document
        .get_dictionary(id)
        .ok()
        .is_some_and(|dictionary| dictionary.get(b"Alt").is_ok() || dictionary.get(b"ActualText").is_ok());
    if has_alt {
        return;
    }
    let inherited = children.iter().find_map(|child| {
        document
            .get_dictionary(*child)
            .ok()
            .and_then(|dictionary| dictionary.get(b"Alt").ok())
            .and_then(|object| object.as_str().ok())
            .map(|text| String::from_utf8_lossy(text).into_owned())
    });
    if let Ok(dictionary) = document.get_dictionary_mut(id) {
        dictionary.set("Alt", Object::string_literal(inherited.unwrap_or_else(|| "Figure".to_string())));
    }
}

/// Structural repairs required by PDF/UA-2 on top of Chromium's tagging.
pub(super) fn prepare_pdf_ua2(document: &mut Document) -> Result<(), PdfError> {
    document.version = "2.0".to_string();
    let struct_root_id = document
        .catalog()
        .map_err(|error| PdfError::Message(format!("Cannot read the generated PDF catalog: {error}")))?
        .get(b"StructTreeRoot")
        .map_err(|error| PdfError::Message(format!("Cannot read the structure tree root: {error}")))?
        .as_reference()
        .map_err(|error| PdfError::Message(format!("Cannot read the structure tree root: {error}")))?;
    let document_element = first_structure_child(document, struct_root_id)
        .ok_or_else(|| PdfError::Message("The structure tree has no Document element".to_string()))?;

    let namespace = document.add_object(dictionary! {
        "Type" => "Namespace",
        "NS" => Object::string_literal("http://iso.org/pdf2/ssn"),
    });
    document
        .get_dictionary_mut(document_element)
        .map_err(|error| PdfError::Message(format!("Cannot edit the Document element: {error}")))?
        .set("NS", Object::Reference(namespace));
    document
        .get_dictionary_mut(struct_root_id)
        .map_err(|error| PdfError::Message(format!("Cannot edit the structure tree root: {error}")))?
        .set("Namespaces", Object::Array(vec![Object::Reference(namespace)]));

    flatten_non_struct(document, document_element, &mut HashSet::new(), 0)?;
    repair_content_items(document, document_element, &mut HashSet::new(), 0)?;
    pad_table_rows(document, document_element, &mut HashSet::new(), 0)?;
    fix_parent_entries(document, document_element, &mut HashSet::new(), 0);
    ensure_figure_alt(document, document_element, &mut HashSet::new(), 0);
    apply_structure_destinations(document)?;
    Ok(())
}
