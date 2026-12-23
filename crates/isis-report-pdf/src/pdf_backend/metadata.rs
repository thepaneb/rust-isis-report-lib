//! PDF metadata, XMP, encryption and attachment post-processing.

use super::*;

/// Unmodified ICC sRGB profile used for PDF/A output intents.
pub(super) const SRGB_ICC: &[u8] = include_bytes!("../../assets/sRGB2014.icc");

pub(super) fn pdf_date_now() -> String {
    chrono::Utc::now().format("D:%Y%m%d%H%M%SZ").to_string()
}

pub(super) fn xmp_date_now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub(super) fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(super) fn document_title(metadata: &PdfMetadata) -> &str {
    metadata.title.as_deref().unwrap_or("Isis Report")
}

pub(super) fn pdf_file_id(metadata: &PdfMetadata, date: &str) -> Object {
    let mut hasher = Sha256::new();
    hasher.update(document_title(metadata).as_bytes());
    hasher.update(date.as_bytes());
    hasher.update(metadata.language.as_deref().unwrap_or_default().as_bytes());
    let digest = hasher.finalize();
    let id = digest[..16].to_vec();
    Object::Array(vec![
        Object::String(id.clone(), lopdf::StringFormat::Hexadecimal),
        Object::String(id, lopdf::StringFormat::Hexadecimal),
    ])
}

pub(super) fn validate_attachments(attachments: &[PdfAttachment], pdf_a: Option<PdfAConformance>) -> Result<(), PdfError> {
    if pdf_a == Some(PdfAConformance::A4f) && attachments.is_empty() {
        return Err(PdfError::Message(
            "PDF/A-4f requires at least one embedded file; add an attachment".to_string(),
        ));
    }
    if attachments.is_empty() {
        return Ok(());
    }
    if matches!(
        pdf_a,
        Some(PdfAConformance::A1a)
            | Some(PdfAConformance::A1b)
            | Some(PdfAConformance::A2a)
            | Some(PdfAConformance::A2b)
            | Some(PdfAConformance::A2u)
            | Some(PdfAConformance::A4)
    ) {
        return Err(PdfError::Message(
            "this PDF/A conformance does not allow embedded files; use PDF/A-3b, PDF/A-4e, PDF/A-4f or no PDF/A profile".to_string(),
        ));
    }
    let mut names = std::collections::HashSet::new();
    for attachment in attachments {
        let name = attachment.name.trim();
        if name.is_empty() {
            return Err(PdfError::Message("attachment name cannot be empty".to_string()));
        }
        if attachment.name.contains('\0') {
            return Err(PdfError::Message("attachment name cannot contain NUL".to_string()));
        }
        if attachment.mime_type.trim().is_empty() {
            return Err(PdfError::Message(format!("attachment {name:?} has an empty MIME type")));
        }
        if !names.insert(name) {
            return Err(PdfError::Message(format!("duplicate attachment name {name:?}")));
        }
    }
    Ok(())
}

pub(super) fn validate_encryption(encryption: &PdfEncryption, pdf_a: Option<PdfAConformance>) -> Result<(), PdfError> {
    if pdf_a.is_some() {
        return Err(PdfError::Message("PDF/A does not allow encryption".to_string()));
    }
    if encryption.user_password.is_empty() && encryption.owner_password.is_empty() {
        return Err(PdfError::Message("encryption requires a user or owner password".to_string()));
    }
    for (label, password) in [("user", &encryption.user_password), ("owner", &encryption.owner_password)] {
        if password.len() > 127 {
            return Err(PdfError::Message(format!(
                "the {label} password exceeds the 127-byte AES-256 limit"
            )));
        }
        if password.contains('\0') {
            return Err(PdfError::Message(format!("the {label} password contains NUL")));
        }
    }
    Ok(())
}

pub(super) fn to_lopdf_permissions(permissions: PdfPermissions) -> LopdfPermissions {
    let mut bits = LopdfPermissions::all();
    if !permissions.print {
        bits.remove(LopdfPermissions::PRINTABLE | LopdfPermissions::PRINTABLE_IN_HIGH_QUALITY);
    } else if !permissions.print_high_quality {
        bits.remove(LopdfPermissions::PRINTABLE_IN_HIGH_QUALITY);
    }
    if !permissions.modify {
        bits.remove(LopdfPermissions::MODIFIABLE);
    }
    if !permissions.copy {
        bits.remove(LopdfPermissions::COPYABLE);
    }
    if !permissions.annotate {
        bits.remove(LopdfPermissions::ANNOTABLE);
    }
    if !permissions.fill_forms {
        bits.remove(LopdfPermissions::FILLABLE);
    }
    if !permissions.assemble {
        bits.remove(LopdfPermissions::ASSEMBLABLE);
    }
    bits
}

pub(super) fn apply_encryption(document: &mut Document, encryption: &PdfEncryption) -> Result<(), PdfError> {
    let mut file_key = [0u8; 32];
    getrandom::fill(&mut file_key).map_err(|error| PdfError::Message(format!("Cannot generate the PDF encryption key: {error}")))?;
    let crypt_filters: BTreeMap<Vec<u8>, Arc<dyn CryptFilter>> =
        BTreeMap::from([(b"StdCF".to_vec(), Arc::new(Aes256CryptFilter) as Arc<dyn CryptFilter>)]);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: encryption.encrypt_metadata,
        crypt_filters,
        file_encryption_key: &file_key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: &encryption.owner_password,
        user_password: &encryption.user_password,
        permissions: to_lopdf_permissions(encryption.permissions),
    })
    .map_err(|error| PdfError::Message(format!("Cannot initialize PDF encryption: {error}")))?;
    document
        .encrypt(&state)
        .map_err(|error| PdfError::Message(format!("Cannot encrypt the PDF: {error}")))
}

pub(super) fn build_attachment_objects(document: &mut Document, attachments: &[PdfAttachment]) -> (Vec<Object>, Vec<Object>) {
    let mut names = Vec::new();
    let mut associated = Vec::new();
    for attachment in attachments {
        let file_id = document.add_object(Stream::new(
            dictionary! {
                "Type" => "EmbeddedFile",
                "Subtype" => Object::Name(attachment.mime_type.as_bytes().to_vec()),
                "Params" => Object::Dictionary(dictionary! {
                    "Size" => attachment.data.len() as i64,
                }),
            },
            attachment.data.clone(),
        ));
        let mut filespec = dictionary! {
            "Type" => "Filespec",
            "F" => Object::string_literal(attachment.name.clone()),
            "UF" => Object::string_literal(attachment.name.clone()),
            "Desc" => Object::string_literal(attachment.description.clone().unwrap_or_else(|| attachment.name.clone())),
            "AFRelationship" => Object::Name(attachment.relationship.pdf_name().as_bytes().to_vec()),
            "EF" => Object::Dictionary(dictionary! {
                "F" => Object::Reference(file_id),
            }),
        };
        if let Some(description) = &attachment.description {
            filespec.set("Desc", Object::string_literal(description.clone()));
        }
        let filespec_id = document.add_object(filespec);
        names.push(Object::string_literal(attachment.name.clone()));
        names.push(Object::Reference(filespec_id));
        associated.push(Object::Reference(filespec_id));
    }
    (names, associated)
}

pub(super) fn xmp_metadata(metadata: &PdfMetadata, pdf_ua: bool, pdf_ua2: bool, pdf_a: Option<PdfAConformance>) -> String {
    let now = xmp_date_now();
    let mut description = String::new();
    description.push_str(&format!(
        "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>",
        xml_escape(document_title(metadata))
    ));
    if let Some(author) = &metadata.author {
        description.push_str(&format!(
            "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>",
            xml_escape(author)
        ));
    }
    if let Some(subject) = &metadata.subject {
        description.push_str(&format!(
            "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>",
            xml_escape(subject)
        ));
    }
    if let Some(language) = &metadata.language {
        description.push_str(&format!(
            "<dc:language><rdf:Bag><rdf:li>{}</rdf:li></rdf:Bag></dc:language>",
            xml_escape(language)
        ));
    }
    if let Some(keywords) = &metadata.keywords {
        description.push_str(&format!("<pdf:Keywords>{}</pdf:Keywords>", xml_escape(keywords)));
    }
    if let Some(creator) = &metadata.creator {
        description.push_str(&format!("<xmp:CreatorTool>{}</xmp:CreatorTool>", xml_escape(creator)));
    }
    let producer = format!("isis-report-lib {}", env!("CARGO_PKG_VERSION"));
    description.push_str(&format!("<pdf:Producer>{}</pdf:Producer>", xml_escape(&producer)));
    description.push_str(&format!(
        "<xmp:CreateDate>{now}</xmp:CreateDate><xmp:ModifyDate>{now}</xmp:ModifyDate><xmp:MetadataDate>{now}</xmp:MetadataDate>"
    ));
    if pdf_ua2 {
        description.push_str("<pdfuaid:part>2</pdfuaid:part><pdfuaid:rev>2024</pdfuaid:rev>");
    } else if pdf_ua {
        description.push_str("<pdfuaid:part>1</pdfuaid:part>");
    }
    if let Some(pdf_a) = pdf_a {
        description.push_str(&format!("<pdfaid:part>{}</pdfaid:part>", pdf_a.part()));
        let conformance = pdf_a.conformance();
        if !conformance.is_empty() {
            description.push_str(&format!("<pdfaid:conformance>{conformance}</pdfaid:conformance>"));
        }
        if pdf_a.part() == 4 {
            description.push_str("<pdfaid:rev>2020</pdfaid:rev>");
        }
    }
    let mut extension_schemas = String::new();
    if (pdf_ua || pdf_ua2) && pdf_a.is_some() {
        extension_schemas.push_str(
            "<rdf:li rdf:parseType=\"Resource\">\
             <pdfaSchema:schema>PDF/UA Universal Accessibility Schema</pdfaSchema:schema>\
             <pdfaSchema:namespaceURI>http://www.aiim.org/pdfua/ns/id/</pdfaSchema:namespaceURI>\
             <pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>\
             <pdfaSchema:property><rdf:Seq><rdf:li rdf:parseType=\"Resource\">\
             <pdfaProperty:name>part</pdfaProperty:name>\
             <pdfaProperty:valueType>Integer</pdfaProperty:valueType>\
             <pdfaProperty:category>internal</pdfaProperty:category>\
             <pdfaProperty:description>Part of ISO 14289 standard</pdfaProperty:description>\
             </rdf:li></rdf:Seq></pdfaSchema:property>\
             </rdf:li>",
        );
    }
    let mut factur_x_namespace = "";
    if let Some(factur_x) = &metadata.factur_x {
        description.push_str(&format!(
            "<fx:DocumentType>INVOICE</fx:DocumentType>\
             <fx:DocumentFileName>{}</fx:DocumentFileName>\
             <fx:Version>{}</fx:Version>\
             <fx:ConformanceLevel>{}</fx:ConformanceLevel>",
            xml_escape(&factur_x.file_name),
            xml_escape(&factur_x.version),
            factur_x.level.as_str()
        ));
        extension_schemas.push_str(
            "<rdf:li rdf:parseType=\"Resource\">\
             <pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>\
             <pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>\
             <pdfaSchema:prefix>fx</pdfaSchema:prefix>\
             <pdfaSchema:property><rdf:Seq>\
             <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>DocumentFileName</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>name of the embedded XML invoice file</pdfaProperty:description></rdf:li>\
             <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>DocumentType</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>INVOICE</pdfaProperty:description></rdf:li>\
             <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>Version</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The version of the Factur-X XML schema</pdfaProperty:description></rdf:li>\
             <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>ConformanceLevel</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The conformance level of the embedded Factur-X XML</pdfaProperty:description></rdf:li>\
             </rdf:Seq></pdfaSchema:property>\
             </rdf:li>",
        );
        factur_x_namespace = "xmlns:fx=\"urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#\" ";
    }
    let pdfa_extensions = if extension_schemas.is_empty() {
        String::new()
    } else {
        format!("<pdfaExtension:schemas><rdf:Bag>{extension_schemas}</rdf:Bag></pdfaExtension:schemas>")
    };
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" \
         xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\" \
         xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\" \
         xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" \
         xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" \
         xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\" {factur_x_namespace}>{description}{pdfa_extensions}</rdf:Description>\n\
         </rdf:RDF>\n\
         </x:xmpmeta>\n\
         <?xpacket end=\"w\"?>"
    )
}

#[cfg(test)]
pub(super) fn apply_pdf_metadata(
    pdf: Vec<u8>,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    tagged: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
) -> Result<Vec<u8>, PdfError> {
    apply_pdf_metadata_with_toc(pdf, metadata, pdf_ua, tagged, pdf_a, attachments, &BTreeMap::new(), None)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_pdf_metadata_with_toc(
    pdf: Vec<u8>,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    tagged: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    toc_titles: &BTreeMap<String, String>,
    encryption: Option<&PdfEncryption>,
) -> Result<Vec<u8>, PdfError> {
    apply_pdf_metadata_with_toc_ua2(pdf, metadata, pdf_ua, false, tagged, pdf_a, attachments, toc_titles, encryption)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_pdf_metadata_with_toc_ua2(
    pdf: Vec<u8>,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_ua2: bool,
    tagged: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    toc_titles: &BTreeMap<String, String>,
    encryption: Option<&PdfEncryption>,
) -> Result<Vec<u8>, PdfError> {
    let ua = pdf_ua || pdf_ua2;
    let accessible = ua || pdf_a.is_some_and(PdfAConformance::is_level_a);
    if ua && encryption.is_some() {
        return Err(PdfError::Message("PDF/UA output cannot be encrypted in this release".to_string()));
    }
    let factur_x_attachment = metadata.factur_x.as_ref().map(FacturX::attachment);
    if let Some(factur_x) = factur_x_attachment.as_ref() {
        if pdf_a != Some(PdfAConformance::A3b) {
            return Err(PdfError::Message(
                "Factur-X requires PDF/A-3b; use PdfProfile::with_factur_x".to_string(),
            ));
        }
        if attachments.iter().any(|attachment| attachment.name == factur_x.name) {
            return Err(PdfError::Message(format!("Factur-X is already attached as {:?}", factur_x.name)));
        }
    }
    let merged_attachments;
    let attachments: &[PdfAttachment] = match &factur_x_attachment {
        Some(extra) => {
            merged_attachments = attachments
                .iter()
                .cloned()
                .chain(std::iter::once(extra.clone()))
                .collect::<Vec<_>>();
            &merged_attachments
        }
        None => attachments,
    };
    if metadata.is_empty() && !accessible && !tagged && pdf_a.is_none() && attachments.is_empty() && encryption.is_none() {
        return Ok(pdf);
    }
    let mut document = Document::load_mem(&pdf).map_err(|error| PdfError::Message(format!("Cannot parse the generated PDF: {error}")))?;
    if pdf_ua2 {
        document.version = "2.0".to_string();
    }
    if let Some(pdf_a) = pdf_a {
        document.version = match pdf_a.part() {
            4 => "2.0".to_string(),
            1 => "1.4".to_string(),
            _ => "1.7".to_string(),
        };
    }
    if accessible {
        mark_untagged_content_as_artifacts(&mut document)?;
        apply_link_contents(&mut document, toc_titles);
    }
    let current_catalog = document
        .catalog()
        .map_err(|error| PdfError::Message(format!("Cannot read the generated PDF catalog: {error}")))?
        .clone();
    let (attachment_names, attachment_associated) = build_attachment_objects(&mut document, attachments);
    let mut names = existing_dictionary(&document, &current_catalog, b"Names");
    let mut mark_info = existing_dictionary(&document, &current_catalog, b"MarkInfo");
    let mut viewer_preferences = existing_dictionary(&document, &current_catalog, b"ViewerPreferences");

    let now = pdf_date_now();
    let mut info = lopdf::Dictionary::new();
    info.set("Title", Object::string_literal(document_title(metadata)));
    if let Some(author) = &metadata.author {
        info.set("Author", Object::string_literal(author.clone()));
    }
    if let Some(subject) = &metadata.subject {
        info.set("Subject", Object::string_literal(subject.clone()));
    }
    if let Some(keywords) = &metadata.keywords {
        info.set("Keywords", Object::string_literal(keywords.clone()));
    }
    if let Some(creator) = &metadata.creator {
        info.set("Creator", Object::string_literal(creator.clone()));
    }
    info.set(
        "Producer",
        Object::string_literal(format!("isis-report-lib {}", env!("CARGO_PKG_VERSION"))),
    );
    info.set("CreationDate", Object::string_literal(now.clone()));
    info.set("ModDate", Object::string_literal(now.clone()));
    let info_id = if pdf_a.is_some_and(|pdf_a| pdf_a.part() == 4) {
        None
    } else {
        Some(document.add_object(info))
    };

    let output_intent_id = if pdf_a.is_some() {
        let icc_id = document.add_object(Stream::new(
            dictionary! {
                "N" => 3,
                "Alternate" => "DeviceRGB",
            },
            SRGB_ICC.to_vec(),
        ));
        Some(document.add_object(dictionary! {
            "Type" => "OutputIntent",
            "S" => "GTS_PDFA1",
            "OutputCondition" => Object::string_literal("sRGB IEC61966-2.1"),
            "OutputConditionIdentifier" => Object::string_literal("sRGB IEC61966-2.1"),
            "Info" => Object::string_literal("sRGB IEC61966-2.1"),
            "DestOutputProfile" => Object::Reference(icc_id),
        }))
    } else {
        None
    };

    let xmp_id = document.add_object(Stream::new(
        dictionary! {
            "Type" => "Metadata",
            "Subtype" => "XML",
        },
        xmp_metadata(metadata, pdf_ua, pdf_ua2, pdf_a).into_bytes(),
    ));

    let catalog = document
        .catalog_mut()
        .map_err(|error| PdfError::Message(format!("Cannot edit the generated PDF catalog: {error}")))?;
    if let Some(language) = &metadata.language {
        catalog.set("Lang", Object::string_literal(language.clone()));
    }
    if tagged {
        mark_info.set("Marked", true);
        catalog.set("MarkInfo", Object::Dictionary(mark_info));
    }
    viewer_preferences.set("DisplayDocTitle", true);
    catalog.set("ViewerPreferences", Object::Dictionary(viewer_preferences));
    if let Some(intent_id) = output_intent_id {
        catalog.set("OutputIntents", Object::Array(vec![Object::Reference(intent_id)]));
    }
    if !attachment_names.is_empty() {
        names.set(
            "EmbeddedFiles",
            Object::Dictionary(dictionary! { "Names" => Object::Array(attachment_names) }),
        );
        catalog.set("Names", Object::Dictionary(names));
        catalog.set("AF", Object::Array(attachment_associated));
    }
    catalog.set("Metadata", Object::Reference(xmp_id));

    if pdf_ua2 {
        prepare_pdf_ua2(&mut document)?;
    }
    if pdf_a.is_some_and(|pdf_a| pdf_a.part() == 1) {
        validate_pdf_a1_features(&document)?;
        add_cid_sets(&mut document)?;
        add_table_role_map(&mut document)?;
    }

    if let Some(info_id) = info_id {
        document.trailer.set("Info", Object::Reference(info_id));
    } else {
        document.trailer.remove(b"Info");
    }
    if pdf_a.is_some() {
        document.trailer.set("ID", pdf_file_id(metadata, &now));
    }
    if pdf_a.is_some_and(|pdf_a| pdf_a.part() == 1) {
        // PDF/A-1 is PDF 1.4: no cross-reference streams or object streams.
        document.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    }
    if let Some(encryption) = encryption {
        validate_encryption(encryption, pdf_a)?;
        apply_encryption(&mut document, encryption)?;
    }
    let mut output = Vec::with_capacity(pdf.len() + 1024);
    if encryption.is_some() {
        // Encrypted documents must be written with a classic xref table and
        // top-level objects so readers can decrypt them without object streams.
        document.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
        for key in [
            b"Type".as_slice(),
            b"W",
            b"Index",
            b"Length",
            b"Filter",
            b"DecodeParms",
            b"Prev",
            b"XRefStm",
        ] {
            document.trailer.remove(key);
        }
    }
    document
        .save_to(&mut output)
        .map_err(|error| PdfError::Message(format!("Cannot save the PDF metadata: {error}")))?;
    Ok(output)
}
