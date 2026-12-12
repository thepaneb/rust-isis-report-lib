//! Read embedded files from existing PDFs.
//!
//! The functions accept PDFs produced by this crate and by other tools. They
//! fail closed on encrypted, malformed or oversized input.

use lopdf::{Document, Object, Stream};

use crate::pdf_backend::{PdfAttachmentRelationship, PdfError};

/// Maximum number of attachments inspected in one PDF.
pub const PDF_ATTACHMENT_MAX_COUNT: usize = 1024;
/// Maximum decompressed size of one extracted attachment (64 MiB).
pub const PDF_ATTACHMENT_MAX_BYTES: usize = 64 * 1024 * 1024;

const MAX_NAME_TREE_DEPTH: usize = 32;

/// Metadata for one embedded file, without its bytes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct PdfAttachmentInfo {
    /// File name shown in PDF readers.
    pub name: String,
    /// Optional description from the file specification.
    pub description: Option<String>,
    /// MIME type from the embedded stream subtype.
    pub mime_type: String,
    /// Declared or decompressed size in bytes.
    pub size: usize,
    /// Relationship to the document.
    pub relationship: PdfAttachmentRelationship,
}

struct FileEntry {
    key: String,
    object: Object,
}

/// List embedded files without extracting their bytes.
pub fn list_pdf_attachments(pdf: &[u8]) -> Result<Vec<PdfAttachmentInfo>, PdfError> {
    list_pdf_attachments_with_password(pdf, None)
}

/// List embedded files from a PDF that may be encrypted.
///
/// Pass the user or owner password for encrypted input; `None` behaves like
/// [`list_pdf_attachments`] and fails closed on encrypted PDFs.
pub fn list_pdf_attachments_with_password(pdf: &[u8], password: Option<&str>) -> Result<Vec<PdfAttachmentInfo>, PdfError> {
    let document = load_pdf(pdf, password)?;
    let entries = collect_entries(&document)?;
    let mut attachments = Vec::with_capacity(entries.len());
    for entry in entries {
        let filespec = filespec_dictionary(&document, &entry.object)?;
        let stream = embedded_stream(&document, filespec)?;
        let name = display_name(&entry.key, filespec);
        let mime_type = stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|object| object.as_name().ok())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let size = declared_size(&document, filespec).or_else(|| stream_size(stream)).unwrap_or(0);
        attachments.push(PdfAttachmentInfo {
            name,
            description: filespec
                .get(b"Desc")
                .ok()
                .and_then(|object| object.as_str().ok())
                .map(decode_pdf_text)
                .filter(|description| !description.is_empty()),
            mime_type,
            size,
            relationship: relationship(filespec),
        });
    }
    Ok(attachments)
}

/// Extract one embedded file by name.
///
/// Matching is case-sensitive and checks the name-tree key, `/UF` and `/F`.
pub fn extract_pdf_attachment(pdf: &[u8], name: &str) -> Result<Vec<u8>, PdfError> {
    extract_pdf_attachment_with_password(pdf, name, None)
}

/// Extract one embedded file from a PDF that may be encrypted.
///
/// Pass the user or owner password for encrypted input; `None` behaves like
/// [`extract_pdf_attachment`] and fails closed on encrypted PDFs.
pub fn extract_pdf_attachment_with_password(pdf: &[u8], name: &str, password: Option<&str>) -> Result<Vec<u8>, PdfError> {
    let document = load_pdf(pdf, password)?;
    let entries = collect_entries(&document)?;
    let mut matched = None;
    for entry in entries {
        let filespec = filespec_dictionary(&document, &entry.object)?;
        if entry.key == name
            || filespec_string(filespec, b"UF").as_deref() == Some(name)
            || filespec_string(filespec, b"F").as_deref() == Some(name)
        {
            if matched.is_some() {
                return Err(PdfError::Message(format!("attachment name is ambiguous: {name:?}")));
            }
            matched = Some(entry.object);
        }
    }
    let filespec_object = matched.ok_or_else(|| PdfError::Message(format!("attachment not found: {name:?}")))?;
    let filespec = filespec_dictionary(&document, &filespec_object)?;
    if declared_size(&document, filespec).is_some_and(|size| size > PDF_ATTACHMENT_MAX_BYTES) {
        return Err(PdfError::Message(format!(
            "attachment {name:?} exceeds the {} byte extraction limit",
            PDF_ATTACHMENT_MAX_BYTES
        )));
    }
    let stream = embedded_stream(&document, filespec)?;
    stream
        .decompressed_content_with_limit(PDF_ATTACHMENT_MAX_BYTES)
        .map_err(|error| PdfError::Message(format!("cannot decode attachment {name:?}: {error}")))
}

/// Decrypt a PDF with the user or owner password and return plain PDF bytes.
///
/// The returned document keeps the original page content and objects but no
/// `/Encrypt` dictionary, so it can be fed to any reader, including
/// [`list_pdf_attachments`] and [`extract_pdf_attachment`].
pub fn decrypt_pdf(pdf: &[u8], password: &str) -> Result<Vec<u8>, PdfError> {
    let mut document = load_pdf(pdf, Some(password))?;
    if !document.was_encrypted() {
        return Ok(pdf.to_vec());
    }
    let mut output = Vec::new();
    document
        .save_to(&mut output)
        .map_err(|error| PdfError::Message(format!("cannot write the decrypted PDF: {error}")))?;
    Ok(output)
}

fn load_pdf(pdf: &[u8], password: Option<&str>) -> Result<Document, PdfError> {
    crate::pdf_backend::load_pdf_with_password(pdf, password)
}

fn collect_entries(document: &Document) -> Result<Vec<FileEntry>, PdfError> {
    let catalog = document
        .catalog()
        .map_err(|error| PdfError::Message(format!("cannot read the PDF catalog: {error}")))?;
    let embedded = catalog
        .get(b"Names")
        .ok()
        .and_then(|names| document.dereference(names).ok())
        .and_then(|(_, names)| names.as_dict().ok())
        .and_then(|names| names.get(b"EmbeddedFiles").ok())
        .and_then(|files| document.dereference(files).ok())
        .and_then(|(_, files)| files.as_dict().ok());
    let mut entries = Vec::new();
    if let Some(embedded) = embedded {
        collect_name_tree(document, embedded, 0, &mut entries)?;
    }
    if entries.is_empty() {
        if let Ok(associated) = catalog.get(b"AF").and_then(Object::as_array) {
            if associated.len() > PDF_ATTACHMENT_MAX_COUNT {
                return Err(PdfError::Message(format!(
                    "PDF has more than {PDF_ATTACHMENT_MAX_COUNT} attachments"
                )));
            }
            for object in associated {
                entries.push(FileEntry {
                    key: String::new(),
                    object: object.clone(),
                });
            }
        }
    }
    Ok(entries)
}

fn collect_name_tree(document: &Document, node: &lopdf::Dictionary, depth: usize, entries: &mut Vec<FileEntry>) -> Result<(), PdfError> {
    if depth > MAX_NAME_TREE_DEPTH {
        return Err(PdfError::Message("embedded-file name tree is too deep".to_string()));
    }
    if entries.len() > PDF_ATTACHMENT_MAX_COUNT {
        return Err(PdfError::Message(format!(
            "PDF has more than {PDF_ATTACHMENT_MAX_COUNT} attachments"
        )));
    }
    if let Ok(names) = node.get(b"Names").and_then(Object::as_array) {
        if names.len() % 2 != 0 {
            return Err(PdfError::Message(
                "embedded-file name tree has an odd number of entries".to_string(),
            ));
        }
        for pair in names.chunks(2) {
            if entries.len() >= PDF_ATTACHMENT_MAX_COUNT {
                return Err(PdfError::Message(format!(
                    "PDF has more than {PDF_ATTACHMENT_MAX_COUNT} attachments"
                )));
            }
            let key = pair[0]
                .as_str()
                .map_err(|_| PdfError::Message("embedded-file name is not a string".to_string()))?;
            entries.push(FileEntry {
                key: decode_pdf_text(key),
                object: pair[1].clone(),
            });
        }
    }
    if let Ok(kids) = node.get(b"Kids").and_then(Object::as_array) {
        for kid in kids {
            let (_, kid) = document
                .dereference(kid)
                .map_err(|error| PdfError::Message(format!("cannot read the embedded-file name tree: {error}")))?;
            let kid = kid
                .as_dict()
                .map_err(|_| PdfError::Message("embedded-file name tree child is not a dictionary".to_string()))?;
            collect_name_tree(document, kid, depth + 1, entries)?;
        }
    }
    Ok(())
}

fn filespec_dictionary<'a>(document: &'a Document, object: &'a Object) -> Result<&'a lopdf::Dictionary, PdfError> {
    let (_, object) = document
        .dereference(object)
        .map_err(|error| PdfError::Message(format!("cannot read the attachment file specification: {error}")))?;
    object
        .as_dict()
        .map_err(|_| PdfError::Message("attachment file specification is not a dictionary".to_string()))
}

fn embedded_stream<'a>(document: &'a Document, filespec: &'a lopdf::Dictionary) -> Result<&'a Stream, PdfError> {
    let ef = filespec
        .get(b"EF")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, object)| object.as_dict().ok())
        .ok_or_else(|| PdfError::Message("attachment has no embedded-file dictionary".to_string()))?;
    let stream = ef
        .get(b"UF")
        .or_else(|_| ef.get(b"F"))
        .map_err(|_| PdfError::Message("attachment has no embedded-file stream".to_string()))?;
    let (_, stream) = document
        .dereference(stream)
        .map_err(|error| PdfError::Message(format!("cannot read the attachment stream: {error}")))?;
    stream
        .as_stream()
        .map_err(|_| PdfError::Message("attachment embedded file is not a stream".to_string()))
}

fn display_name(key: &str, filespec: &lopdf::Dictionary) -> String {
    filespec_string(filespec, b"UF")
        .or_else(|| filespec_string(filespec, b"F"))
        .unwrap_or_else(|| key.to_string())
}

fn filespec_string(filespec: &lopdf::Dictionary, key: &[u8]) -> Option<String> {
    filespec.get(key).ok().and_then(|object| object.as_str().ok()).map(decode_pdf_text)
}

fn declared_size(document: &Document, filespec: &lopdf::Dictionary) -> Option<usize> {
    let ef = filespec
        .get(b"EF")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, object)| object.as_dict().ok())?;
    let stream = ef.get(b"UF").or_else(|_| ef.get(b"F")).ok()?;
    let (_, stream) = document.dereference(stream).ok()?;
    let stream = stream.as_stream().ok()?;
    let params = stream
        .dict
        .get(b"Params")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, object)| object.as_dict().ok())?;
    params
        .get(b"Size")
        .ok()
        .and_then(|size| size.as_i64().ok())
        .and_then(|size| usize::try_from(size).ok())
}

/// Cheap size fallback for streams without `/Params /Size`: only an
/// uncompressed stream can be measured without decoding it. Listing never
/// decompresses attachment data, so a malicious PDF cannot force gigabytes of
/// decoding just by being listed; extraction enforces the byte limit.
fn stream_size(stream: &Stream) -> Option<usize> {
    if stream.dict.get(b"Filter").is_ok() {
        return None;
    }
    Some(stream.content.len())
}

fn relationship(filespec: &lopdf::Dictionary) -> PdfAttachmentRelationship {
    match filespec.get(b"AFRelationship").ok().and_then(|object| object.as_name().ok()) {
        Some(b"Data") => PdfAttachmentRelationship::Data,
        Some(b"Source") => PdfAttachmentRelationship::Source,
        Some(b"Alternative") => PdfAttachmentRelationship::Alternative,
        Some(b"Supplement") => PdfAttachmentRelationship::Supplement,
        Some(b"EncryptedPayload") => PdfAttachmentRelationship::EncryptedPayload,
        Some(b"FormData") => PdfAttachmentRelationship::FormData,
        Some(b"Schema") => PdfAttachmentRelationship::Schema,
        _ => PdfAttachmentRelationship::Unspecified,
    }
}

fn decode_pdf_text(bytes: &[u8]) -> String {
    if let Some(bytes) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|chunk| u16::from_be_bytes(*chunk)).collect();
        String::from_utf16_lossy(&units)
    } else if let Some(bytes) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|chunk| u16::from_le_bytes(*chunk)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
    use lopdf::encryption::{EncryptionState, EncryptionVersion};
    use lopdf::{dictionary, ObjectId, Permissions as LopdfPermissions};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    fn base_document() -> Document {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        document
    }

    fn embedded_file(document: &mut Document, name: &str, bytes: &[u8], compress: bool) -> ObjectId {
        let mut stream = Stream::new(
            dictionary! {
                "Type" => "EmbeddedFile",
                "Subtype" => Object::Name(b"text/plain".to_vec()),
                "Params" => Object::Dictionary(dictionary! { "Size" => bytes.len() as i64 }),
            },
            bytes.to_vec(),
        );
        if compress {
            stream.compress().unwrap();
        }
        let stream_id = document.add_object(stream);
        document.add_object(dictionary! {
            "Type" => "Filespec",
            "F" => Object::string_literal(name),
            "UF" => Object::string_literal(name),
            "Desc" => Object::string_literal("Source data"),
            "AFRelationship" => Object::Name(b"Data".to_vec()),
            "EF" => Object::Dictionary(dictionary! { "F" => Object::Reference(stream_id) }),
        })
    }

    fn save(mut document: Document, names: Object) -> Vec<u8> {
        document.catalog_mut().unwrap().set("Names", names);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    fn save_encrypted(mut document: Document, names: Object, user: &str, owner: &str) -> Vec<u8> {
        document.catalog_mut().unwrap().set("Names", names);
        let file_key = [7u8; 32];
        let crypt_filters: BTreeMap<Vec<u8>, Arc<dyn CryptFilter>> =
            BTreeMap::from([(b"StdCF".to_vec(), Arc::new(Aes256CryptFilter) as Arc<dyn CryptFilter>)]);
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters,
            file_encryption_key: &file_key,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: owner,
            user_password: user,
            permissions: LopdfPermissions::all(),
        })
        .unwrap();
        document.encrypt(&state).unwrap();
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn reads_encrypted_attachments_with_a_password() {
        let mut document = base_document();
        let file = embedded_file(&mut document, "secret.txt", b"classified", false);
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("secret.txt"),
                    Object::Reference(file),
                ],
            }),
        });
        let pdf = save_encrypted(document, names, "user-pw", "owner-pw");

        let mut document = base_document();
        let file = embedded_file(&mut document, "open.txt", b"open", false);
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("open.txt"),
                    Object::Reference(file),
                ],
            }),
        });
        let open_pdf = save_encrypted(document, names, "", "owner-pw");
        assert_eq!(
            extract_pdf_attachment_with_password(&open_pdf, "open.txt", Some("")).unwrap(),
            b"open"
        );
        assert!(decrypt_pdf(&open_pdf, "").is_ok());

        let error = list_pdf_attachments(&pdf).unwrap_err();
        assert!(error.to_string().contains("password"), "{error}");
        let listed = list_pdf_attachments_with_password(&pdf, Some("user-pw")).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "secret.txt");
        assert_eq!(
            extract_pdf_attachment_with_password(&pdf, "secret.txt", Some("owner-pw")).unwrap(),
            b"classified"
        );
        let error = extract_pdf_attachment_with_password(&pdf, "secret.txt", Some("wrong")).unwrap_err();
        assert!(error.to_string().contains("password"), "{error}");

        let plain = decrypt_pdf(&pdf, "user-pw").unwrap();
        assert!(!plain.windows(8).any(|window| window == b"/Encrypt"));
        assert_eq!(decrypt_pdf(&plain, "anything").unwrap(), plain);
        assert_eq!(list_pdf_attachments(&plain).unwrap().len(), 1);
        assert_eq!(extract_pdf_attachment(&plain, "secret.txt").unwrap(), b"classified");
        assert!(decrypt_pdf(&pdf, "wrong").is_err());
    }

    #[test]
    fn lists_and_extracts_embedded_files() {
        let mut document = base_document();
        let first = embedded_file(&mut document, "a.txt", b"abc", false);
        let second = embedded_file(&mut document, "b.bin", b"0123456789", true);
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("a.txt"),
                    Object::Reference(first),
                    Object::string_literal("b.bin"),
                    Object::Reference(second),
                ],
            }),
        });
        let pdf = save(document, names);

        let listed = list_pdf_attachments(&pdf).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "a.txt");
        assert_eq!(listed[0].mime_type, "text/plain");
        assert_eq!(listed[0].size, 3);
        assert_eq!(listed[0].description.as_deref(), Some("Source data"));
        assert_eq!(listed[0].relationship, PdfAttachmentRelationship::Data);
        assert_eq!(listed[1].name, "b.bin");
        assert_eq!(listed[1].size, 10);

        assert_eq!(extract_pdf_attachment(&pdf, "a.txt").unwrap(), b"abc");
        assert_eq!(extract_pdf_attachment(&pdf, "b.bin").unwrap(), b"0123456789");
        assert!(extract_pdf_attachment(&pdf, "missing.txt").is_err());
    }

    #[test]
    fn walks_nested_name_trees() {
        let mut document = base_document();
        let file = embedded_file(&mut document, "nested.txt", b"nested", false);
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Kids" => vec![Object::Dictionary(dictionary! {
                    "Names" => vec![
                        Object::string_literal("nested.txt"),
                        Object::Reference(file),
                    ],
                })],
            }),
        });
        let pdf = save(document, names);
        let listed = list_pdf_attachments(&pdf).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "nested.txt");
        assert_eq!(extract_pdf_attachment(&pdf, "nested.txt").unwrap(), b"nested");
    }

    #[test]
    fn reads_associated_files_without_a_name_tree() {
        let mut document = base_document();
        let file = embedded_file(&mut document, "af.txt", b"af", false);
        document
            .catalog_mut()
            .unwrap()
            .set("AF", Object::Array(vec![Object::Reference(file)]));
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let listed = list_pdf_attachments(&bytes).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "af.txt");
        assert_eq!(extract_pdf_attachment(&bytes, "af.txt").unwrap(), b"af");
    }

    #[test]
    fn rejects_malformed_name_trees_and_encrypted_input() {
        let document = base_document();
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![Object::string_literal("only-a-name")],
            }),
        });
        let pdf = save(document, names);
        assert!(list_pdf_attachments(&pdf).is_err());

        let mut document = Document::load_mem(&pdf).unwrap();
        let encrypt_id = document.add_object(dictionary! { "Filter" => "Standard" });
        document.trailer.set("Encrypt", encrypt_id);
        let mut encrypted = Vec::new();
        document.save_to(&mut encrypted).unwrap();
        let error = list_pdf_attachments(&encrypted).unwrap_err();
        assert!(error.to_string().contains("encrypted"), "{error}");
    }

    #[test]
    fn falls_back_to_stream_size_and_decodes_utf16_names() {
        let mut document = base_document();
        let stream_id = document.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"no-params".to_vec()));
        let mut be_name = vec![0xFE, 0xFF];
        for unit in "café.txt".encode_utf16() {
            be_name.extend_from_slice(&unit.to_be_bytes());
        }
        let filespec_id = document.add_object(dictionary! {
            "Type" => "Filespec",
            "UF" => Object::String(be_name, lopdf::StringFormat::Literal),
            "EF" => Object::Dictionary(dictionary! { "F" => Object::Reference(stream_id) }),
        });
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("fallback"),
                    Object::Reference(filespec_id),
                ],
            }),
        });
        let pdf = save(document, names);
        let listed = list_pdf_attachments(&pdf).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "café.txt");
        assert_eq!(listed[0].size, 9);
        assert_eq!(extract_pdf_attachment(&pdf, "café.txt").unwrap(), b"no-params");

        let mut document = base_document();
        let original = b"compressed ".repeat(100);
        let mut compressed = Stream::new(dictionary! { "Type" => "EmbeddedFile" }, original.clone());
        compressed.compress().unwrap();
        assert!(compressed.dict.get(b"Filter").is_ok());
        let stream_id = document.add_object(compressed);
        let filespec_id = document.add_object(dictionary! {
            "Type" => "Filespec",
            "UF" => Object::string_literal("compressed.bin"),
            "EF" => Object::Dictionary(dictionary! { "F" => Object::Reference(stream_id) }),
        });
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("compressed.bin"),
                    Object::Reference(filespec_id),
                ],
            }),
        });
        let pdf = save(document, names);
        let listed = list_pdf_attachments(&pdf).unwrap();
        assert_eq!(listed[0].size, 0);
        assert_eq!(extract_pdf_attachment(&pdf, "compressed.bin").unwrap(), original);

        let mut document = base_document();
        let stream_id = document.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"le".to_vec()));
        let mut le_name = vec![0xFF, 0xFE];
        for unit in "le.txt".encode_utf16() {
            le_name.extend_from_slice(&unit.to_le_bytes());
        }
        let filespec_id = document.add_object(dictionary! {
            "Type" => "Filespec",
            "UF" => Object::String(le_name, lopdf::StringFormat::Literal),
            "EF" => Object::Dictionary(dictionary! { "F" => Object::Reference(stream_id) }),
        });
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("le"),
                    Object::Reference(filespec_id),
                ],
            }),
        });
        let pdf = save(document, names);
        let listed = list_pdf_attachments(&pdf).unwrap();
        assert_eq!(listed[0].name, "le.txt");
    }

    #[test]
    fn rejects_ambiguous_names_and_oversized_declared_sizes() {
        let mut document = base_document();
        let first = embedded_file(&mut document, "dup.txt", b"one", false);
        let second = embedded_file(&mut document, "dup.txt", b"two", false);
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("a"),
                    Object::Reference(first),
                    Object::string_literal("b"),
                    Object::Reference(second),
                ],
            }),
        });
        let pdf = save(document, names);
        let error = extract_pdf_attachment(&pdf, "dup.txt").unwrap_err();
        assert!(error.to_string().contains("ambiguous"), "{error}");

        let mut document = base_document();
        let stream_id = document.add_object(Stream::new(
            dictionary! {
                "Type" => "EmbeddedFile",
                "Params" => Object::Dictionary(dictionary! {
                    "Size" => (PDF_ATTACHMENT_MAX_BYTES + 1) as i64,
                }),
            },
            b"tiny".to_vec(),
        ));
        let filespec_id = document.add_object(dictionary! {
            "Type" => "Filespec",
            "UF" => Object::string_literal("big.bin"),
            "EF" => Object::Dictionary(dictionary! { "F" => Object::Reference(stream_id) }),
        });
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => vec![
                    Object::string_literal("big.bin"),
                    Object::Reference(filespec_id),
                ],
            }),
        });
        let pdf = save(document, names);
        let error = extract_pdf_attachment(&pdf, "big.bin").unwrap_err();
        assert!(error.to_string().contains("exceeds"), "{error}");
    }

    #[test]
    fn maps_every_relationship() {
        let mut document = base_document();
        let relationships = [
            ("Data", PdfAttachmentRelationship::Data),
            ("Source", PdfAttachmentRelationship::Source),
            ("Alternative", PdfAttachmentRelationship::Alternative),
            ("Supplement", PdfAttachmentRelationship::Supplement),
            ("EncryptedPayload", PdfAttachmentRelationship::EncryptedPayload),
            ("FormData", PdfAttachmentRelationship::FormData),
            ("Schema", PdfAttachmentRelationship::Schema),
            ("Unknown", PdfAttachmentRelationship::Unspecified),
        ];
        let mut names = Vec::new();
        for (index, (name, _)) in relationships.iter().enumerate() {
            let filespec = embedded_file(&mut document, &format!("{index}.txt"), b"x", false);
            if let Ok(object) = document.get_object_mut(filespec) {
                object
                    .as_dict_mut()
                    .unwrap()
                    .set("AFRelationship", Object::Name(name.as_bytes().to_vec()));
            }
            names.push(Object::string_literal(format!("{index}.txt")));
            names.push(Object::Reference(filespec));
        }
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => names,
            }),
        });
        let pdf = save(document, names);
        let listed = list_pdf_attachments(&pdf).unwrap();
        for (index, (_, expected)) in relationships.iter().enumerate() {
            assert_eq!(listed[index].relationship, *expected);
        }
    }

    #[test]
    fn rejects_more_than_the_attachment_limit_in_a_name_tree() {
        let mut document = base_document();
        let file = embedded_file(&mut document, "many.txt", b"x", false);
        let mut names = Vec::new();
        for index in 0..=PDF_ATTACHMENT_MAX_COUNT {
            names.push(Object::string_literal(format!("{index}.txt")));
            names.push(Object::Reference(file));
        }
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(dictionary! {
                "Names" => names,
            }),
        });
        let pdf = save(document, names);
        let error = list_pdf_attachments(&pdf).unwrap_err();
        assert!(error.to_string().contains("more than"), "{error}");
    }

    #[test]
    fn rejects_too_many_af_entries_and_deep_name_trees() {
        let mut document = base_document();
        let file = embedded_file(&mut document, "af.txt", b"af", false);
        document
            .catalog_mut()
            .unwrap()
            .set("AF", Object::Array(vec![Object::Reference(file); PDF_ATTACHMENT_MAX_COUNT + 1]));
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let error = list_pdf_attachments(&bytes).unwrap_err();
        assert!(error.to_string().contains("more than"), "{error}");

        let mut document = base_document();
        let file = embedded_file(&mut document, "deep.txt", b"deep", false);
        let mut node = dictionary! {
            "Names" => vec![
                Object::string_literal("deep.txt"),
                Object::Reference(file),
            ],
        };
        for _ in 0..34 {
            node = dictionary! { "Kids" => vec![Object::Dictionary(node)] };
        }
        let names = Object::Dictionary(dictionary! {
            "EmbeddedFiles" => Object::Dictionary(node),
        });
        let pdf = save(document, names);
        let error = list_pdf_attachments(&pdf).unwrap_err();
        assert!(error.to_string().contains("too deep"), "{error}");
    }
}
