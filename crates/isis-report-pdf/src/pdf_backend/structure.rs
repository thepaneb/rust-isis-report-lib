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
    if kind.as_deref() == Some(b"LI") {
        let mut body_items = Vec::new();
        let mut body_index = None;
        for item in items {
            if let Ok(child_id) = item.as_reference() {
                repair_content_items(document, child_id, visited, depth + 1)?;
            }
            let is_label = item
                .as_reference()
                .ok()
                .is_some_and(|child| matches!(structure_kind(document, child).as_deref(), Some(b"Lbl" | b"LBody")));
            if is_label {
                repaired.push(item);
            } else {
                if body_index.is_none() {
                    body_index = Some(repaired.len());
                    repaired.push(Object::Null);
                }
                body_items.push(item);
            }
        }
        if let Some(index) = body_index {
            let kid = if body_items.len() == 1 {
                body_items.into_iter().next().unwrap()
            } else {
                Object::Array(body_items)
            };
            let body = new_structure_element(document, b"LBody", id, kid);
            repaired[index] = Object::Reference(body);
        }
        return set_structure_k(document, id, repaired);
    }
    for item in items {
        if is_content_item(&item) {
            let wrapper = match kind.as_deref() {
                Some(b"Document") => new_structure_element(document, b"P", id, item),
                Some(b"Table" | b"THead" | b"TBody" | b"TFoot") => {
                    let cell = new_structure_element(document, b"TD", id, item);
                    let row = new_structure_element(document, b"TR", id, Object::Reference(cell));
                    if let Ok(cell) = document.get_dictionary_mut(cell) {
                        cell.set("P", Object::Reference(row));
                    }
                    row
                }
                Some(b"TR") => new_structure_element(document, b"TD", id, item),
                Some(b"L") => {
                    let body = new_structure_element(document, b"LBody", id, item);
                    let list_item = new_structure_element(document, b"LI", id, Object::Reference(body));
                    if let Ok(body) = document.get_dictionary_mut(body) {
                        body.set("P", Object::Reference(list_item));
                    }
                    list_item
                }
                Some(b"LI") => new_structure_element(document, b"LBody", id, item),
                _ => new_structure_element(document, b"Span", id, item),
            };
            repaired.push(Object::Reference(wrapper));
        } else {
            if let Ok(child_id) = item.as_reference() {
                repair_content_items(document, child_id, visited, depth + 1)?;
                if matches!(kind.as_deref(), Some(b"Document" | b"Div"))
                    && matches!(structure_kind(document, child_id).as_deref(), Some(b"Span"))
                {
                    let wrapper = new_structure_element(document, b"P", id, Object::Reference(child_id));
                    if let Ok(child) = document.get_dictionary_mut(child_id) {
                        child.set("P", Object::Reference(wrapper));
                    }
                    repaired.push(Object::Reference(wrapper));
                    continue;
                }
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

fn table_attribute_value(document: &Document, object: &Object, key: &[u8], depth: usize) -> Option<i64> {
    if depth > 8 {
        return None;
    }
    match object {
        Object::Reference(_) => {
            let (_, resolved) = document.dereference(object).ok()?;
            table_attribute_value(document, resolved, key, depth + 1)
        }
        Object::Array(items) => items.iter().find_map(|item| table_attribute_value(document, item, key, depth + 1)),
        Object::Dictionary(dictionary) => {
            let owner = dictionary.get(b"O").ok().and_then(|object| object.as_name().ok());
            if matches!(owner, None | Some(b"Table")) {
                dictionary
                    .get(key)
                    .ok()
                    .and_then(|object| object.as_i64().ok())
                    .filter(|value| *value > 0)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn table_cell_span(document: &Document, cell: ObjectId, key: &[u8]) -> usize {
    document
        .get_dictionary(cell)
        .ok()
        .and_then(|dictionary| dictionary.get(b"A").ok())
        .and_then(|attributes| table_attribute_value(document, attributes, key, 0))
        .map(|value| (value as usize).min(1024))
        .unwrap_or(1)
}

pub(super) fn table_cell_colspan(document: &Document, cell: ObjectId) -> usize {
    table_cell_span(document, cell, b"ColSpan")
}

pub(super) fn table_cell_rowspan(document: &Document, cell: ObjectId) -> usize {
    table_cell_span(document, cell, b"RowSpan")
}

pub(super) fn table_grid_widths(document: &Document, rows: &[ObjectId]) -> (Vec<usize>, usize) {
    let row_limit = rows.len().max(1);
    let mut remaining: Vec<usize> = Vec::new();
    let mut widths = Vec::with_capacity(rows.len());
    let mut widest = 0usize;
    for row in rows {
        let occupied_from_above: Vec<bool> = remaining.iter().map(|value| *value > 0).collect();
        let mut occupied = occupied_from_above.clone();
        let mut next_remaining: Vec<usize> = remaining.iter().map(|value| value.saturating_sub(1)).collect();
        let mut columns = occupied_from_above
            .iter()
            .rposition(|value| *value)
            .map(|index| index + 1)
            .unwrap_or(0);
        let mut column = 0usize;
        for cell in table_cells(document, *row) {
            while column < occupied.len() && occupied[column] {
                column += 1;
            }
            let colspan = table_cell_colspan(document, cell);
            let rowspan = table_cell_rowspan(document, cell).min(row_limit);
            let end = column + colspan;
            if occupied.len() < end {
                occupied.resize(end, false);
                next_remaining.resize(end, 0);
            }
            for slot in column..end {
                occupied[slot] = true;
                if rowspan > 1 {
                    next_remaining[slot] = next_remaining[slot].max(rowspan - 1);
                }
            }
            columns = columns.max(end);
            column = end;
        }
        widths.push(columns);
        widest = widest.max(columns);
        remaining = next_remaining;
    }
    (widths, widest)
}

pub(super) fn pad_table_rows(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) -> Result<(), PdfError> {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return Ok(());
    }
    if structure_kind(document, id).as_deref() == Some(b"Table") {
        let mut rows = Vec::new();
        collect_table_rows(document, id, &mut rows, 0);
        let (widths, widest) = table_grid_widths(document, &rows);
        for (row, width) in rows.into_iter().zip(widths) {
            if width >= widest {
                continue;
            }
            let mut items = structure_k(document, row);
            for _ in width..widest {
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

type Matrix = [f64; 6];

fn matrix_mul(left: Matrix, right: Matrix) -> Matrix {
    let [a1, b1, c1, d1, e1, f1] = left;
    let [a2, b2, c2, d2, e2, f2] = right;
    [
        a1 * a2 + b1 * c2,
        a1 * b2 + b1 * d2,
        c1 * a2 + d1 * c2,
        c1 * b2 + d1 * d2,
        e1 * a2 + f1 * c2 + e2,
        e1 * b2 + f1 * d2 + f2,
    ]
}

fn matrix_translation(x: f64, y: f64) -> Matrix {
    [1.0, 0.0, 0.0, 1.0, x, y]
}

fn matrix_operands(operation: &Operation) -> Option<Matrix> {
    if operation.operands.len() < 6 {
        return None;
    }
    Some([
        object_number(&operation.operands[0])?,
        object_number(&operation.operands[1])?,
        object_number(&operation.operands[2])?,
        object_number(&operation.operands[3])?,
        object_number(&operation.operands[4])?,
        object_number(&operation.operands[5])?,
    ])
}

pub(super) fn page_text_positions(document: &Document, page: ObjectId) -> Vec<(i64, f64)> {
    let data = document.get_page_content(page);
    if data.is_empty() {
        return Vec::new();
    }
    let Ok(content) = Content::decode(&data) else {
        return Vec::new();
    };
    let identity: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut positions: Vec<(i64, f64)> = Vec::new();
    let mut stack: Vec<Option<i64>> = Vec::new();
    let mut ctm = identity;
    let mut ctm_stack: Vec<Matrix> = Vec::new();
    let mut text_line = identity;
    let mut leading = 0.0f64;
    for operation in content.operations {
        match operation.operator.as_str() {
            "q" => ctm_stack.push(ctm),
            "Q" => {
                if let Some(restored) = ctm_stack.pop() {
                    ctm = restored;
                }
            }
            "cm" => {
                if let Some(matrix) = matrix_operands(&operation) {
                    ctm = matrix_mul(matrix, ctm);
                }
            }
            "BT" => text_line = identity,
            "Tm" => {
                if let Some(matrix) = matrix_operands(&operation) {
                    text_line = matrix;
                }
            }
            "Td" | "TD" => {
                let tx = operation.operands.first().and_then(object_number);
                let ty = operation.operands.get(1).and_then(object_number);
                if let (Some(tx), Some(ty)) = (tx, ty) {
                    if operation.operator == "TD" {
                        leading = -ty;
                    }
                    text_line = matrix_mul(matrix_translation(tx, ty), text_line);
                }
            }
            "TL" => {
                if let Some(value) = operation.operands.first().and_then(object_number) {
                    leading = value;
                }
            }
            "T*" => text_line = matrix_mul(matrix_translation(0.0, -leading), text_line),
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
            "'" | "\"" => {
                text_line = matrix_mul(matrix_translation(0.0, -leading), text_line);
                record_text_position(&stack, &text_line, &ctm, &mut positions);
            }
            "Tj" | "TJ" => record_text_position(&stack, &text_line, &ctm, &mut positions),
            _ => {}
        }
    }
    positions
}

fn record_text_position(stack: &[Option<i64>], text_line: &Matrix, ctm: &Matrix, positions: &mut Vec<(i64, f64)>) {
    let Some(Some(mcid)) = stack.last() else {
        return;
    };
    let y = matrix_mul(*text_line, *ctm)[5];
    match positions.iter_mut().find(|(existing, _)| existing == mcid) {
        Some((_, position)) => *position = position.min(y),
        None => positions.push((*mcid, y)),
    }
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
    structure_destination_with_preferred(document, destination, map, None)
}

pub(super) fn structure_destination_with_preferred(
    document: &Document,
    destination: &Object,
    map: &DestinationMap,
    preferred: Option<ObjectId>,
) -> Option<Object> {
    let array = destination_array(document, destination)?;
    let page = array.first()?.as_reference().ok()?;
    let element = preferred
        .filter(|id| document.get_dictionary(*id).is_ok())
        .or_else(|| {
            destination_y(&array).and_then(|y| {
                let candidates: Vec<(i64, f64)> = map
                    .mcid_positions
                    .iter()
                    .filter(|((candidate_page, _), _)| *candidate_page == page)
                    .map(|((_, mcid), position)| (*mcid, *position))
                    .collect();
                let chosen = candidates
                    .iter()
                    .filter(|(_, position)| *position <= y + 0.5)
                    .max_by(|(_, left), (_, right)| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal))
                    .or_else(|| {
                        candidates.iter().min_by(|(_, left), (_, right)| {
                            (left - y)
                                .abs()
                                .partial_cmp(&(right - y).abs())
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                    });
                chosen.and_then(|(mcid, _)| map.mcid_elements.get(&(page, *mcid)).copied())
            })
        })
        .or_else(|| map.page_first.get(&page).copied())
        .unwrap_or(map.fallback);
    let mut converted = Vec::with_capacity(array.len());
    converted.push(Object::Reference(element));
    converted.extend(array.into_iter().skip(1));
    Some(Object::Array(converted))
}

fn collect_structure_ids(document: &Document, id: ObjectId, ids: &mut HashSet<ObjectId>, visited: &mut HashSet<ObjectId>, depth: usize) {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return;
    }
    ids.insert(id);
    for item in structure_k(document, id) {
        if let Ok(child) = item.as_reference() {
            collect_structure_ids(document, child, ids, visited, depth + 1);
        }
    }
}

fn lookup_number_tree(document: &Document, node: &lopdf::Dictionary, key: i64, depth: usize) -> Option<Vec<Object>> {
    if depth > MAX_STRUCTURE_DEPTH {
        return None;
    }
    if let Ok(numbers) = node.get(b"Nums").and_then(Object::as_array) {
        for pair in numbers.chunks(2) {
            if pair.len() != 2 {
                continue;
            }
            if pair[0].as_i64().ok() == Some(key) {
                let (_, value) = document.dereference(&pair[1]).ok()?;
                return value.as_array().ok().cloned();
            }
        }
    }
    if let Ok(kids) = node.get(b"Kids").and_then(Object::as_array) {
        for kid in kids {
            if let Ok((_, kid)) = document.dereference(kid) {
                if let Ok(kid) = kid.as_dict() {
                    if let Some(found) = lookup_number_tree(document, kid, key, depth + 1) {
                        return Some(found);
                    }
                }
            }
        }
    }
    None
}

fn populate_parent_tree_destinations(document: &Document, document_element: ObjectId, map: &mut DestinationMap) {
    let Some(struct_root_id) = document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"StructTreeRoot").ok())
        .and_then(|object| object.as_reference().ok())
    else {
        return;
    };
    let Ok(struct_root) = document.get_dictionary(struct_root_id) else {
        return;
    };
    let Ok(parent_tree_object) = struct_root.get(b"ParentTree") else {
        return;
    };
    let Some(parent_tree) = document
        .dereference(parent_tree_object)
        .ok()
        .and_then(|(_, object)| object.as_dict().ok())
    else {
        return;
    };
    let mut tree_ids = HashSet::new();
    collect_structure_ids(document, document_element, &mut tree_ids, &mut HashSet::new(), 0);
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for page in pages {
        let Some(key) = document
            .get_dictionary(page)
            .ok()
            .and_then(|page| page.get(b"StructParents").ok())
            .and_then(|object| object.as_i64().ok())
        else {
            continue;
        };
        let Some(entries) = lookup_number_tree(document, parent_tree, key, 0) else {
            continue;
        };
        let mut first = None;
        for (index, entry) in entries.iter().enumerate() {
            let Some(mut current) = entry.as_reference().ok() else {
                continue;
            };
            let mut target = None;
            for _ in 0..=MAX_STRUCTURE_DEPTH {
                if tree_ids.contains(&current) {
                    target = Some(current);
                    break;
                }
                let Some(parent) = document
                    .get_dictionary(current)
                    .ok()
                    .and_then(|dictionary| dictionary.get(b"P").ok())
                    .and_then(|object| object.as_reference().ok())
                else {
                    break;
                };
                current = parent;
            }
            if let Some(target) = target {
                map.mcid_elements.insert((page, index as i64), target);
                if first.is_none() && structure_kind(document, target).as_deref() != Some(b"Document") {
                    first = Some(target);
                }
            }
        }
        if let Some(first) = first {
            map.page_first.insert(page, first);
        }
    }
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
    populate_parent_tree_destinations(document, document_element, &mut map);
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
        let dictionary = document.get_dictionary(item).ok();
        let preferred = dictionary
            .and_then(|dictionary| dictionary.get(b"SE").ok())
            .and_then(|object| object.as_reference().ok());
        let destination = dictionary.and_then(|dictionary| dictionary.get(b"Dest").ok()).cloned();
        let converted = destination
            .as_ref()
            .and_then(|destination| structure_destination_with_preferred(document, destination, &map, preferred));
        let action_converted = dictionary
            .and_then(|dictionary| dictionary.get(b"A").ok())
            .and_then(|action| action.as_dict().ok())
            .and_then(|action| {
                if action.get(b"S").and_then(Object::as_name).ok() != Some(b"GoTo") {
                    return None;
                }
                let destination = action.get(b"D").ok()?;
                structure_destination_with_preferred(document, destination, &map, preferred)
            });
        if let Ok(dictionary) = document.get_dictionary_mut(item) {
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

fn is_caption(document: &Document, item: &Object) -> bool {
    item.as_reference()
        .ok()
        .is_some_and(|child| structure_kind(document, child).as_deref() == Some(b"Caption"))
}

pub(super) fn fix_caption_positions(
    document: &mut Document,
    id: ObjectId,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) -> Result<(), PdfError> {
    if depth > MAX_STRUCTURE_DEPTH || !visited.insert(id) {
        return Ok(());
    }
    let items = structure_k(document, id);
    if items.len() > 2 && !is_caption(document, &items[0]) && !is_caption(document, items.last().unwrap()) {
        let mut captions = Vec::new();
        let mut rest = Vec::new();
        for item in items {
            if is_caption(document, &item) {
                captions.push(item);
            } else {
                rest.push(item);
            }
        }
        if !captions.is_empty() {
            captions.append(&mut rest);
            set_structure_k(document, id, captions)?;
        }
    }
    let children: Vec<ObjectId> = structure_k(document, id)
        .iter()
        .filter_map(|item| item.as_reference().ok())
        .collect();
    for child in children {
        fix_caption_positions(document, child, visited, depth + 1)?;
    }
    Ok(())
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
    fix_caption_positions(document, document_element, &mut HashSet::new(), 0)?;
    ensure_figure_alt(document, document_element, &mut HashSet::new(), 0);
    apply_structure_destinations(document)?;
    Ok(())
}
