//! PDF vocabulary and renderer port.
//!
//! Shared by the service and every PDF backend: the options and profile types
//! of the public API plus the [`PdfRenderer`] port the service renders through.
//! The Chromium implementation lives in [`crate::pdf_backend`].

use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use isis_report_core::meta::Meta;

/// PDF page format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub enum PageFormat {
    /// ISO A0.
    A0,
    /// ISO A1.
    A1,
    /// ISO A2.
    A2,
    /// ISO A3.
    A3,
    /// ISO A4 (default).
    #[default]
    A4,
    /// ISO A5.
    A5,
    /// ISO A6.
    A6,
    /// US Letter.
    Letter,
    /// US Legal.
    Legal,
    /// US Tabloid.
    Tabloid,
    /// US Ledger (landscape Tabloid).
    Ledger,
    /// Custom CSS lengths.
    Custom {
        /// Page width.
        width: String,
        /// Page height.
        height: String,
    },
}

impl PageFormat {
    pub(crate) fn inches(&self) -> Option<(f64, f64)> {
        match self {
            Self::A0 => Some((33.11, 46.81)),
            Self::A1 => Some((23.39, 33.11)),
            Self::A2 => Some((16.54, 23.39)),
            Self::A3 => Some((11.69, 16.54)),
            Self::A4 => Some((8.27, 11.69)),
            Self::A5 => Some((5.83, 8.27)),
            Self::A6 => Some((4.13, 5.83)),
            Self::Letter => Some((8.5, 11.0)),
            Self::Legal => Some((8.5, 14.0)),
            Self::Tabloid => Some((11.0, 17.0)),
            Self::Ledger => Some((17.0, 11.0)),
            Self::Custom { width, height } => Some((css_inches(width)?, css_inches(height)?)),
        }
    }
}

impl std::str::FromStr for PageFormat {
    type Err = PdfError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_uppercase();
        match normalized.as_str() {
            "A0" => Ok(Self::A0),
            "A1" => Ok(Self::A1),
            "A2" => Ok(Self::A2),
            "A3" => Ok(Self::A3),
            "A4" => Ok(Self::A4),
            "A5" => Ok(Self::A5),
            "A6" => Ok(Self::A6),
            "LETTER" => Ok(Self::Letter),
            "LEGAL" => Ok(Self::Legal),
            "TABLOID" => Ok(Self::Tabloid),
            "LEDGER" => Ok(Self::Ledger),
            _ => Err(PdfError::Message(format!(
                "Invalid PDF page format {value:?} (expected A0-A6, Letter, Legal, Tabloid or Ledger)"
            ))),
        }
    }
}

/// Page margins in CSS lengths (e.g. `.15in`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Margins {
    /// Top margin.
    pub top: String,
    /// Bottom margin.
    pub bottom: String,
    /// Left margin.
    pub left: String,
    /// Right margin.
    pub right: String,
}

impl Margins {
    /// Set the top margin.
    pub fn with_top(mut self, top: impl Into<String>) -> Self {
        self.top = top.into();
        self
    }

    /// Set the bottom margin.
    pub fn with_bottom(mut self, bottom: impl Into<String>) -> Self {
        self.bottom = bottom.into();
        self
    }

    /// Set the left margin.
    pub fn with_left(mut self, left: impl Into<String>) -> Self {
        self.left = left.into();
        self
    }

    /// Set the right margin.
    pub fn with_right(mut self, right: impl Into<String>) -> Self {
        self.right = right.into();
        self
    }

    /// Use the same value for all four margins.
    pub fn all(margin: impl Into<String>) -> Self {
        let margin = margin.into();
        Self {
            top: margin.clone(),
            bottom: margin.clone(),
            left: margin.clone(),
            right: margin,
        }
    }
}

impl Default for Margins {
    fn default() -> Self {
        Self {
            top: ".15in".to_string(),
            bottom: ".4in".to_string(),
            left: ".15in".to_string(),
            right: ".15in".to_string(),
        }
    }
}

/// Optional metadata overrides for the generated PDF.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct PdfMetadata {
    /// Document title.
    pub title: Option<String>,
    /// Document author.
    pub author: Option<String>,
    /// Document subject.
    pub subject: Option<String>,
    /// Document keywords (comma-separated).
    pub keywords: Option<String>,
    /// Creating application.
    pub creator: Option<String>,
    /// BCP-47 language tag.
    pub language: Option<String>,
    /// Factur-X/ZUGFeRD invoice description; requires PDF/A-3b.
    #[serde(default)]
    pub factur_x: Option<FacturX>,
}

impl PdfMetadata {
    /// Create empty metadata.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the document title.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set the document author.
    pub fn with_author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }

    /// Set the document subject.
    pub fn with_subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    /// Set the document keywords.
    pub fn with_keywords(mut self, keywords: impl Into<String>) -> Self {
        self.keywords = Some(keywords.into());
        self
    }

    /// Set the creating application.
    pub fn with_creator(mut self, creator: impl Into<String>) -> Self {
        self.creator = Some(creator.into());
        self
    }

    /// Set the BCP-47 language tag.
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }

    /// Attach a Factur-X/ZUGFeRD invoice description (requires PDF/A-3b).
    pub fn with_factur_x(mut self, factur_x: FacturX) -> Self {
        self.factur_x = Some(factur_x);
        self
    }

    /// Return `true` when no metadata fields are set.
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.author.is_none()
            && self.subject.is_none()
            && self.keywords.is_none()
            && self.creator.is_none()
            && self.language.is_none()
            && self.factur_x.is_none()
    }

    /// Derive metadata from the normalized report metadata.
    pub fn from_meta(meta: &Meta) -> Self {
        Self {
            title: meta.title().map(str::to_string),
            author: meta.author().or_else(|| meta.company()).map(str::to_string),
            subject: meta.subject().or_else(|| meta.sub_title()).map(str::to_string),
            keywords: meta.keywords().map(str::to_string),
            creator: None,
            language: Some(meta.locale()),
            ..Self::default()
        }
    }

    /// Apply non-empty overrides on top of this metadata.
    pub fn with_overrides(mut self, overrides: &PdfMetadata) -> Self {
        if overrides.title.is_some() {
            self.title = overrides.title.clone();
        }
        if overrides.author.is_some() {
            self.author = overrides.author.clone();
        }
        if overrides.subject.is_some() {
            self.subject = overrides.subject.clone();
        }
        if overrides.keywords.is_some() {
            self.keywords = overrides.keywords.clone();
        }
        if overrides.creator.is_some() {
            self.creator = overrides.creator.clone();
        }
        if overrides.language.is_some() {
            self.language = overrides.language.clone();
        }
        if overrides.factur_x.is_some() {
            self.factur_x = overrides.factur_x.clone();
        }
        self
    }
}

/// PDF/A conformance target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum PdfAConformance {
    // The pre-1.3 variants keep their original order: adding a variant in the
    // middle changes the discriminants of the later ones, which semver-checks
    // treats as a breaking change. New variants are always appended.
    /// PDF/A-1b (ISO 19005-1, PDF 1.4 basic conformance).
    #[serde(rename = "1b")]
    A1b,
    /// PDF/A-2b (ISO 19005-2, basic conformance).
    #[serde(rename = "2b")]
    A2b,
    /// PDF/A-3b (ISO 19005-3, basic conformance; embedded files allowed).
    #[serde(rename = "3b")]
    A3b,
    /// PDF/A-4 (ISO 19005-4, PDF 2.0; base conformance).
    #[serde(rename = "4")]
    A4,
    /// PDF/A-4e (ISO 19005-4, PDF 2.0; engineering profile).
    #[serde(rename = "4e")]
    A4e,
    /// PDF/A-4f (ISO 19005-4, PDF 2.0; embedded files allowed).
    #[serde(rename = "4f")]
    A4f,
    /// PDF/A-1a (ISO 19005-1, PDF 1.4 accessible conformance).
    #[serde(rename = "1a")]
    A1a,
    /// PDF/A-2a (ISO 19005-2, accessible conformance).
    #[serde(rename = "2a")]
    A2a,
    /// PDF/A-2u (ISO 19005-2, Unicode conformance).
    #[serde(rename = "2u")]
    A2u,
    /// PDF/A-3a (ISO 19005-3, accessible conformance; embedded files allowed).
    #[serde(rename = "3a")]
    A3a,
    /// PDF/A-3u (ISO 19005-3, Unicode conformance; embedded files allowed).
    #[serde(rename = "3u")]
    A3u,
}

impl PdfAConformance {
    /// PDF/A part number (`2`, `3` or `4`).
    pub fn part(self) -> u8 {
        match self {
            Self::A1a | Self::A1b => 1,
            Self::A2a | Self::A2b | Self::A2u => 2,
            Self::A3a | Self::A3b | Self::A3u => 3,
            Self::A4 | Self::A4e | Self::A4f => 4,
        }
    }

    /// PDF/A conformance letter (`B`, `E`, `F`), or an empty string for
    /// PDF/A-4 base conformance, which has no conformance level.
    pub fn conformance(self) -> &'static str {
        match self {
            Self::A1a | Self::A2a | Self::A3a => "A",
            Self::A1b | Self::A2b | Self::A3b => "B",
            Self::A2u | Self::A3u => "U",
            Self::A4 => "",
            Self::A4e => "E",
            Self::A4f => "F",
        }
    }

    /// True for the level A (accessible) conformance of PDF/A-2a and 3a.
    ///
    /// Level A requires tagged PDF, logical structure and Unicode text
    /// mapping, so the output is rendered and post-processed like PDF/UA.
    pub fn is_level_a(self) -> bool {
        matches!(self, Self::A1a | Self::A2a | Self::A3a)
    }
}

/// How an embedded file relates to the PDF document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum PdfAttachmentRelationship {
    /// No specific relationship.
    #[default]
    Unspecified,
    /// Source data for the document.
    Data,
    /// The document is a source for this file.
    Source,
    /// Alternative representation of the document.
    Alternative,
    /// Supplemental material.
    Supplement,
    /// Encrypted payload.
    EncryptedPayload,
    /// Form data.
    FormData,
    /// Schema definition.
    Schema,
}

impl PdfAttachmentRelationship {
    pub(crate) fn pdf_name(self) -> &'static str {
        match self {
            Self::Unspecified => "Unspecified",
            Self::Data => "Data",
            Self::Source => "Source",
            Self::Alternative => "Alternative",
            Self::Supplement => "Supplement",
            Self::EncryptedPayload => "EncryptedPayload",
            Self::FormData => "FormData",
            Self::Schema => "Schema",
        }
    }
}

mod base64_bytes {
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_err(serde::de::Error::custom)
    }
}

/// An embedded file attached to a PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PdfAttachment {
    /// File name shown in PDF readers.
    pub name: String,
    /// Optional description.
    #[serde(default)]
    pub description: Option<String>,
    /// MIME type (for example `application/pdf`).
    pub mime_type: String,
    /// File contents; serialized as base64.
    #[serde(with = "base64_bytes")]
    pub data: Vec<u8>,
    /// Relationship to the document.
    #[serde(default)]
    pub relationship: PdfAttachmentRelationship,
}

impl PdfAttachment {
    /// Create an attachment with the default `/Unspecified` relationship.
    pub fn new(name: impl Into<String>, mime_type: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            description: None,
            mime_type: mime_type.into(),
            data: data.into(),
            relationship: PdfAttachmentRelationship::Unspecified,
        }
    }

    /// Set the attachment description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Set the PDF/A-3 `/AFRelationship`.
    pub fn with_relationship(mut self, relationship: PdfAttachmentRelationship) -> Self {
        self.relationship = relationship;
        self
    }
}

/// Factur-X/ZUGFeRD conformance level of the embedded invoice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub enum FacturXLevel {
    /// MINIMUM profile.
    Minimum,
    /// BASIC WL profile.
    BasicWl,
    /// BASIC profile.
    Basic,
    /// EN 16931 profile (default).
    #[default]
    En16931,
    /// EXTENDED profile.
    Extended,
}

impl FacturXLevel {
    /// The level name declared in the XMP metadata.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minimum => "MINIMUM",
            Self::BasicWl => "BASIC WL",
            Self::Basic => "BASIC",
            Self::En16931 => "EN16931",
            Self::Extended => "EXTENDED",
        }
    }
}

/// A Factur-X (ZUGFeRD 2.x) invoice embedded in a PDF/A-3 document.
///
/// The XML is attached as `factur-x.xml` with the `/Data` relationship and the
/// XMP metadata declares it, as the Factur-X specification requires. Use
/// [`PdfProfile::with_factur_x`], which also selects PDF/A-3b.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FacturX {
    /// The CII XML invoice.
    pub xml: String,
    /// Embedded file name.
    pub file_name: String,
    /// Factur-X version declared in the metadata.
    pub version: String,
    /// Conformance level declared in the metadata.
    pub level: FacturXLevel,
}

impl FacturX {
    /// Create a Factur-X invoice from its CII XML (EN 16931, version 1.0).
    pub fn new(xml: impl Into<String>) -> Self {
        Self {
            xml: xml.into(),
            file_name: "factur-x.xml".to_string(),
            version: "1.0".to_string(),
            level: FacturXLevel::En16931,
        }
    }

    /// Set the embedded file name.
    pub fn with_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = name.into();
        self
    }

    /// Set the Factur-X version declared in the metadata.
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = version.into();
        self
    }

    /// Set the conformance level.
    pub fn with_level(mut self, level: FacturXLevel) -> Self {
        self.level = level;
        self
    }

    /// The embedded-file attachment for this invoice.
    pub fn attachment(&self) -> PdfAttachment {
        PdfAttachment::new(self.file_name.clone(), "application/xml", self.xml.clone().into_bytes())
            .with_description("Factur-X invoice")
            .with_relationship(PdfAttachmentRelationship::Data)
    }
}

/// Permissions for encrypted PDF output.
///
/// Defaults to allowing every operation. Use [`PdfPermissions::none`] and the
/// `with_*` methods to build a restricted set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PdfPermissions {
    /// Allow printing.
    pub print: bool,
    /// Allow high-quality printing.
    pub print_high_quality: bool,
    /// Allow general content modification.
    pub modify: bool,
    /// Allow text and graphics extraction.
    pub copy: bool,
    /// Allow annotations.
    pub annotate: bool,
    /// Allow filling existing form fields.
    pub fill_forms: bool,
    /// Allow page/document assembly.
    pub assemble: bool,
}

impl PdfPermissions {
    /// Allow every operation.
    pub fn all() -> Self {
        Self {
            print: true,
            print_high_quality: true,
            modify: true,
            copy: true,
            annotate: true,
            fill_forms: true,
            assemble: true,
        }
    }

    /// Deny every operation.
    pub fn none() -> Self {
        Self {
            print: false,
            print_high_quality: false,
            modify: false,
            copy: false,
            annotate: false,
            fill_forms: false,
            assemble: false,
        }
    }

    /// Allow or deny printing.
    pub fn with_print(mut self, allow: bool) -> Self {
        self.print = allow;
        if !allow {
            self.print_high_quality = false;
        }
        self
    }

    /// Allow or deny high-quality printing. Allowing it also allows printing.
    pub fn with_high_quality_print(mut self, allow: bool) -> Self {
        self.print_high_quality = allow;
        if allow {
            self.print = true;
        }
        self
    }

    /// Allow or deny general content modification.
    pub fn with_modify(mut self, allow: bool) -> Self {
        self.modify = allow;
        self
    }

    /// Allow or deny text and graphics extraction.
    pub fn with_copy(mut self, allow: bool) -> Self {
        self.copy = allow;
        self
    }

    /// Allow or deny annotations.
    pub fn with_annotate(mut self, allow: bool) -> Self {
        self.annotate = allow;
        self
    }

    /// Allow or deny filling existing form fields.
    pub fn with_fill_forms(mut self, allow: bool) -> Self {
        self.fill_forms = allow;
        self
    }

    /// Allow or deny page/document assembly.
    pub fn with_assemble(mut self, allow: bool) -> Self {
        self.assemble = allow;
        self
    }
}

impl Default for PdfPermissions {
    fn default() -> Self {
        Self::all()
    }
}

/// Security metadata of an opened PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PdfSecurityInfo {
    /// Whether the input was encrypted.
    pub encrypted: bool,
    /// Encryption algorithm version (`V`); `0` when unencrypted.
    pub version: i64,
    /// Encryption revision (`R`); `0` when unencrypted.
    pub revision: i64,
    /// Key length in bits, when the security handler reports it.
    pub key_length: Option<usize>,
    /// Whether the XMP metadata stream is encrypted.
    pub encrypt_metadata: bool,
    /// Operations allowed for the password used to open the document.
    pub permissions: PdfPermissions,
}

impl PdfSecurityInfo {
    /// Human-readable permission list (`all`, `none` or comma-separated names).
    pub fn permission_names(&self) -> String {
        permissions_text(self.permissions)
    }
}

pub(crate) fn permissions_text(permissions: PdfPermissions) -> String {
    let flags = [
        ("print", permissions.print),
        ("high-quality-print", permissions.print_high_quality),
        ("modify", permissions.modify),
        ("copy", permissions.copy),
        ("annotate", permissions.annotate),
        ("fill-forms", permissions.fill_forms),
        ("assemble", permissions.assemble),
    ];
    let allowed: Vec<&str> = flags.iter().filter(|(_, allowed)| *allowed).map(|(name, _)| *name).collect();
    if allowed.len() == flags.len() {
        "all".to_string()
    } else if allowed.is_empty() {
        "none".to_string()
    } else {
        allowed.join(",")
    }
}

/// AES-256 encryption settings for the generated PDF.
///
/// Passwords are redacted from [`Debug`] output. PDF/A and encryption are
/// mutually exclusive and rejected before rendering.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfEncryption {
    /// Password required to open the document; may be empty for owner-only
    /// permissions.
    pub user_password: String,
    /// Password that unlocks full permissions.
    pub owner_password: String,
    /// Operations allowed for the user password.
    pub permissions: PdfPermissions,
    /// Encrypt the XMP metadata stream (default `true`).
    pub encrypt_metadata: bool,
}

impl fmt::Debug for PdfEncryption {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PdfEncryption")
            .field("user_password", &"***")
            .field("owner_password", &"***")
            .field("permissions", &self.permissions)
            .field("encrypt_metadata", &self.encrypt_metadata)
            .finish()
    }
}

impl PdfEncryption {
    /// Create AES-256 encryption with all permissions allowed.
    pub fn new(user_password: impl Into<String>, owner_password: impl Into<String>) -> Self {
        Self {
            user_password: user_password.into(),
            owner_password: owner_password.into(),
            permissions: PdfPermissions::all(),
            encrypt_metadata: true,
        }
    }

    /// Replace the permission set.
    pub fn with_permissions(mut self, permissions: PdfPermissions) -> Self {
        self.permissions = permissions;
        self
    }

    /// Encrypt or leave the XMP metadata stream in clear text.
    pub fn with_encrypt_metadata(mut self, encrypt: bool) -> Self {
        self.encrypt_metadata = encrypt;
        self
    }
}

/// PDF metadata/accessibility options kept separate from [`PdfOptions`].
///
/// New fields can be added here without changing the exhaustively
/// constructible [`PdfOptions`] struct. The profile is `#[non_exhaustive]` so
/// later PDF/A or accessibility switches stay additive as well.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct PdfProfile {
    /// Enable PDF/UA-1 metadata and tagged output.
    pub pdf_ua: bool,
    /// Enable PDF/UA-2 metadata and tagged output (PDF 2.0). Takes precedence
    /// over [`pdf_ua`](Self::pdf_ua) when both are set.
    pub pdf_ua2: bool,
    /// Optional PDF/A conformance target.
    pub pdf_a: Option<PdfAConformance>,
    /// Optional metadata overrides for the generated PDF.
    pub metadata: Option<PdfMetadata>,
    /// Files embedded in the PDF.
    pub attachments: Vec<PdfAttachment>,
    /// Optional AES-256 encryption. Not serialized to avoid storing passwords.
    #[serde(skip)]
    pub encryption: Option<PdfEncryption>,
}

impl PdfProfile {
    /// Create an empty profile.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enable PDF/UA-1 metadata and tagged output.
    pub fn with_pdf_ua(mut self, pdf_ua: bool) -> Self {
        self.pdf_ua = pdf_ua;
        self
    }

    /// Enable PDF/UA-2 metadata and tagged output (PDF 2.0).
    ///
    /// PDF/UA-2 takes precedence over PDF/UA-1 and can be combined with
    /// PDF/A-4.
    pub fn with_pdf_ua2(mut self, pdf_ua2: bool) -> Self {
        self.pdf_ua2 = pdf_ua2;
        self
    }

    /// True when either PDF/UA level is enabled.
    pub fn is_pdf_ua(&self) -> bool {
        self.pdf_ua || self.pdf_ua2
    }

    /// Set the PDF/A conformance target.
    pub fn with_pdf_a(mut self, pdf_a: PdfAConformance) -> Self {
        self.pdf_a = Some(pdf_a);
        self
    }

    /// Attach a Factur-X/ZUGFeRD invoice and select PDF/A-3b.
    pub fn with_factur_x(mut self, factur_x: FacturX) -> Self {
        self.pdf_a = Some(PdfAConformance::A3b);
        self.metadata.get_or_insert_with(PdfMetadata::new).factur_x = Some(factur_x);
        self
    }

    /// Set metadata overrides.
    pub fn with_metadata(mut self, metadata: PdfMetadata) -> Self {
        self.metadata = Some(metadata);
        self
    }

    /// Add one embedded file.
    pub fn with_attachment(mut self, attachment: PdfAttachment) -> Self {
        self.attachments.push(attachment);
        self
    }

    /// Add several embedded files.
    pub fn with_attachments(mut self, attachments: impl IntoIterator<Item = PdfAttachment>) -> Self {
        self.attachments.extend(attachments);
        self
    }

    /// Encrypt the generated PDF with AES-256.
    pub fn with_encryption(mut self, encryption: PdfEncryption) -> Self {
        self.encryption = Some(encryption);
        self
    }

    /// Disable encryption.
    pub fn without_encryption(mut self) -> Self {
        self.encryption = None;
        self
    }

    /// Resolve metadata from the report metadata plus explicit overrides.
    pub fn resolved_metadata(&self, meta: &Meta) -> PdfMetadata {
        let resolved = PdfMetadata::from_meta(meta);
        match &self.metadata {
            Some(overrides) => resolved.with_overrides(overrides),
            None => resolved,
        }
    }
}

/// One font detected in a PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct PdfFontInfo {
    /// Base font name (`/BaseFont`).
    pub name: String,
    /// Font subtype (`Type0`, `TrueType`, `Type1`, ...).
    pub subtype: Option<String>,
    /// Whether the PDF carries a `FontFile`, `FontFile2` or `FontFile3` stream.
    pub embedded: bool,
    /// Font-file key when present (`FontFile`, `FontFile2` or `FontFile3`).
    pub font_file: Option<String>,
}

/// Embedded-font audit for a PDF.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct PdfFontAudit {
    /// One entry per font dictionary.
    pub fonts: Vec<PdfFontInfo>,
}

impl PdfFontAudit {
    /// Fonts without an embedded font file.
    pub fn missing_embeddings(&self) -> impl Iterator<Item = &PdfFontInfo> {
        self.fonts.iter().filter(|font| !font.embedded)
    }

    /// Return `true` when at least one font was found and every font is embedded.
    pub fn all_embedded(&self) -> bool {
        !self.fonts.is_empty() && self.fonts.iter().all(|font| font.embedded)
    }
}

/// PDF backend selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[non_exhaustive]
pub enum PdfBackend {
    /// Built-in Chromium/CDP backend (default).
    #[default]
    Chromium,
    /// External `weasyprint` executable.
    #[serde(rename = "weasyprint")]
    ExternalWeasyPrint,
}
/// Declared capabilities for a PDF backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfBackendCapabilities {
    /// Human-readable backend name.
    pub name: &'static str,
    /// Supports PDF/UA tagging and conformance.
    pub pdf_ua: bool,
    /// Supports PDF/A output intents and conformance.
    pub pdf_a: bool,
    /// Supports embedded attachments.
    pub attachments: bool,
    /// Supports PDF encryption.
    pub encryption: bool,
    /// Supports metadata overrides.
    pub metadata: bool,
    /// Supports page ranges.
    pub page_ranges: bool,
    /// Supports scale.
    pub scale: bool,
    /// Supports render timeout.
    pub timeout: bool,
    /// Supports debug artifact output.
    pub debug_dir: bool,
    /// Supports header/footer templates.
    pub header_footer_templates: bool,
    /// Supports display-header-footer mode.
    pub display_header_footer: bool,
    /// Supports allowed-host network policy.
    pub allowed_hosts: bool,
    /// Supports preferring CSS page size.
    pub prefer_css_page_size: bool,
    /// Supports disabling print background rendering.
    pub print_background_control: bool,
}

impl PdfBackend {
    /// Declared capabilities for this backend.
    pub const fn capabilities(self) -> PdfBackendCapabilities {
        match self {
            Self::Chromium => PdfBackendCapabilities {
                name: "Chromium",
                pdf_ua: true,
                pdf_a: true,
                attachments: true,
                encryption: true,
                metadata: true,
                page_ranges: true,
                scale: true,
                timeout: true,
                debug_dir: true,
                header_footer_templates: true,
                display_header_footer: true,
                allowed_hosts: true,
                prefer_css_page_size: true,
                print_background_control: true,
            },
            Self::ExternalWeasyPrint => PdfBackendCapabilities {
                name: "WeasyPrint",
                pdf_ua: false,
                pdf_a: false,
                attachments: false,
                encryption: false,
                metadata: false,
                page_ranges: false,
                scale: false,
                timeout: false,
                debug_dir: false,
                header_footer_templates: false,
                display_header_footer: false,
                allowed_hosts: false,
                prefer_css_page_size: false,
                print_background_control: false,
            },
        }
    }
}

/// Portable PDF options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PdfOptions {
    /// Backend selection.
    pub backend: PdfBackend,
    /// Page size.
    pub format: PageFormat,
    /// Landscape orientation.
    pub landscape: bool,
    /// Render the header/footer templates.
    pub display_header_footer: bool,
    /// Chromium header template.
    pub header_template: Option<String>,
    /// Chromium footer template.
    pub footer_template: Option<String>,
    /// Page margins.
    pub margin: Margins,
    /// Print CSS backgrounds.
    pub print_background: bool,
    /// Page scale (0.1 to 2.0).
    pub scale: Option<f64>,
    /// Page ranges such as `1-3,5`.
    pub page_ranges: Option<String>,
    /// Custom page width (requires `height`).
    pub width: Option<String>,
    /// Custom page height (requires `width`).
    pub height: Option<String>,
    /// Render timeout in milliseconds.
    pub timeout_ms: Option<u64>,
    /// Emit a PDF outline/bookmark tree.
    pub outline: bool,
    /// Emit tagged/accessible PDF.
    pub tagged: bool,
    /// Prefer CSS `@page` size.
    pub prefer_css_page_size: bool,
    /// Hosts allowed to load external resources; `None` blocks all.
    pub allowed_hosts: Option<Vec<String>>,
    /// Write `report.html`, `report.png` and `trace.json` here.
    pub debug_dir: Option<PathBuf>,
    /// Left side of the WeasyPrint page footer (set from `printed_at` by the service).
    #[serde(default)]
    pub weasyprint_footer_left: Option<String>,
    /// Whether `with_backend` selected the backend explicitly.
    #[serde(skip)]
    pub(crate) backend_explicit: bool,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            backend: PdfBackend::Chromium,
            format: PageFormat::A4,
            landscape: false,
            display_header_footer: true,
            header_template: None,
            footer_template: None,
            margin: Margins::default(),
            print_background: true,
            scale: None,
            page_ranges: None,
            width: None,
            height: None,
            timeout_ms: None,
            outline: false,
            tagged: false,
            prefer_css_page_size: false,
            allowed_hosts: None,
            debug_dir: None,
            weasyprint_footer_left: None,
            backend_explicit: false,
        }
    }
}

impl PdfOptions {
    /// Select the PDF backend explicitly.
    pub fn with_backend(mut self, backend: PdfBackend) -> Self {
        self.backend = backend;
        self.backend_explicit = true;
        self
    }

    /// Resolve the effective backend: explicit selection, then
    /// `ISIS_REPORT_PDF_BACKEND`, then Chromium.
    ///
    /// Mirrors the Python reference's `resolve_backend`: an explicit
    /// [`with_backend`](Self::with_backend) wins over the environment variable;
    /// an empty variable falls back to Chromium and an unknown value fails
    /// closed.
    pub fn resolve_backend(&self) -> Result<PdfBackend, PdfError> {
        if self.uses_explicit_backend() {
            return Ok(self.backend);
        }
        let value = match env::var("ISIS_REPORT_PDF_BACKEND") {
            Ok(value) => Some(value),
            Err(env::VarError::NotPresent) => None,
            Err(env::VarError::NotUnicode(_)) => {
                return Err(PdfError::Message(
                    "Invalid PDF backend (non-Unicode value) (expected one of: chromium, weasyprint)".to_string(),
                ))
            }
        };
        resolve_backend_value(None, value.as_deref())
    }

    fn uses_explicit_backend(&self) -> bool {
        self.backend_explicit || self.backend != PdfBackend::Chromium
    }

    /// Set the page size.
    pub fn with_format(mut self, format: PageFormat) -> Self {
        self.format = format;
        self
    }

    /// Enable or disable landscape orientation.
    pub fn with_landscape(mut self, landscape: bool) -> Self {
        self.landscape = landscape;
        self
    }

    /// Render or suppress the Chromium header/footer templates.
    pub fn with_display_header_footer(mut self, display: bool) -> Self {
        self.display_header_footer = display;
        self
    }

    /// Set the Chromium header template.
    pub fn with_header_template(mut self, template: impl Into<String>) -> Self {
        self.header_template = Some(template.into());
        self
    }

    /// Set the Chromium footer template.
    pub fn with_footer_template(mut self, template: impl Into<String>) -> Self {
        self.footer_template = Some(template.into());
        self
    }

    /// Set all page margins.
    pub fn with_margin(mut self, margin: Margins) -> Self {
        self.margin = margin;
        self
    }

    /// Print CSS backgrounds.
    pub fn with_print_background(mut self, print_background: bool) -> Self {
        self.print_background = print_background;
        self
    }

    /// Set the page scale (0.1 to 2.0).
    pub fn with_scale(mut self, scale: f64) -> Self {
        self.scale = Some(scale);
        self
    }

    /// Set the page ranges, such as `1-3,5`.
    pub fn with_page_ranges(mut self, ranges: impl Into<String>) -> Self {
        self.page_ranges = Some(ranges.into());
        self
    }

    /// Set a custom page width and height.
    pub fn with_size(mut self, width: impl Into<String>, height: impl Into<String>) -> Self {
        self.width = Some(width.into());
        self.height = Some(height.into());
        self
    }

    /// Set the render timeout in milliseconds.
    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = Some(timeout_ms);
        self
    }

    /// Emit a PDF outline/bookmark tree.
    pub fn with_outline(mut self, outline: bool) -> Self {
        self.outline = outline;
        self
    }

    /// Emit a tagged/accessible PDF.
    pub fn with_tagged(mut self, tagged: bool) -> Self {
        self.tagged = tagged;
        self
    }

    /// Prefer the CSS `@page` size.
    pub fn with_prefer_css_page_size(mut self, prefer: bool) -> Self {
        self.prefer_css_page_size = prefer;
        self
    }

    /// Set the hosts allowed to load external resources.
    pub fn with_allowed_hosts(mut self, hosts: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.allowed_hosts = Some(hosts.into_iter().map(Into::into).collect());
        self
    }

    /// Write `report.html`, `report.png` and `trace.json` to this directory.
    pub fn with_debug_dir(mut self, directory: impl Into<PathBuf>) -> Self {
        self.debug_dir = Some(directory.into());
        self
    }

    /// Set the WeasyPrint left footer text.
    pub fn with_weasyprint_footer_left(mut self, text: impl Into<String>) -> Self {
        self.weasyprint_footer_left = Some(text.into());
        self
    }

    /// Validate option ranges before launching a browser.
    pub fn validate(&self) -> Result<(), PdfError> {
        if self.width.is_some() != self.height.is_some() {
            return Err(PdfError::Message("PDF width and height must be provided together".to_string()));
        }
        for size in [self.width.as_deref(), self.height.as_deref()].into_iter().flatten() {
            if css_inches(size).filter(|value| *value > 0.0).is_none() {
                return Err(PdfError::Message(
                    "Invalid PDF width/height (expected a positive CSS length)".to_string(),
                ));
            }
        }
        if let PageFormat::Custom { width, height } = &self.format {
            if css_inches(width).filter(|value| *value > 0.0).is_none() || css_inches(height).filter(|value| *value > 0.0).is_none() {
                return Err(PdfError::Message(
                    "Invalid custom PDF page size (expected positive CSS lengths)".to_string(),
                ));
            }
        }
        if let Some(scale) = self.scale {
            if !(0.1..=2.0).contains(&scale) {
                return Err(PdfError::Message(
                    "Invalid PDF scale (expected a number between 0.1 and 2)".to_string(),
                ));
            }
        }
        if let Some(page_ranges) = &self.page_ranges {
            if page_ranges.trim().is_empty() {
                return Err(PdfError::Message(
                    "Invalid PDF page_ranges (expected a non-empty string such as '1-3,5')".to_string(),
                ));
            }
        }
        if self.timeout_ms == Some(0) {
            return Err(PdfError::Message(
                "Invalid PDF timeout (expected a positive number of milliseconds)".to_string(),
            ));
        }
        for (label, margin) in [
            ("top", &self.margin.top),
            ("bottom", &self.margin.bottom),
            ("left", &self.margin.left),
            ("right", &self.margin.right),
        ] {
            if margin_inches(margin).filter(|value| *value >= 0.0).is_none() {
                return Err(PdfError::Message(format!(
                    "Invalid PDF margin.{label} (expected a non-negative CSS length)"
                )));
            }
        }
        if self.debug_dir.as_ref().is_some_and(|directory| directory.as_os_str().is_empty()) {
            return Err(PdfError::Message("PDF debug directory must be a non-empty path".to_string()));
        }
        Ok(())
    }
}

const FOOTER_STRINGS: [(&str, &str, &str, &str); 7] = [
    ("pt", "Impresso em", "Página", "de"),
    ("en", "Printed on", "Page", "of"),
    ("es", "Impreso el", "Página", "de"),
    ("fr", "Imprimé le", "Page", "sur"),
    ("de", "Gedruckt am", "Seite", "von"),
    ("it", "Stampato il", "Pagina", "di"),
    ("nl", "Afgedrukt op", "Pagina", "van"),
];

/// `(printed, page, of)` footer labels for the locale, English when unsupported.
pub fn footer_labels(locale: &str) -> (&'static str, &'static str, &'static str) {
    let language = locale.replace('_', "-").split('-').next().unwrap_or_default().to_ascii_lowercase();
    for (code, printed, page, of) in FOOTER_STRINGS {
        if code == language {
            return (printed, page, of);
        }
    }
    ("Printed on", "Page", "of")
}

fn resolve_backend_value(explicit: Option<PdfBackend>, env_value: Option<&str>) -> Result<PdfBackend, PdfError> {
    if let Some(backend) = explicit {
        return Ok(backend);
    }
    match env_value {
        None | Some("") => Ok(PdfBackend::Chromium),
        Some("chromium") => Ok(PdfBackend::Chromium),
        Some("weasyprint") => Ok(PdfBackend::ExternalWeasyPrint),
        Some(value) => Err(PdfError::Message(format!(
            "Invalid PDF backend {value:?} (expected one of: chromium, weasyprint)"
        ))),
    }
}

pub(crate) const FOOTER_LOGO: &str = r##"<svg width="28" height="28" viewBox="0 0 86 86" fill="none" xmlns="http://www.w3.org/2000/svg" style="vertical-align:middle"><path d="M27.3331 25.9999C22.9331 27.8666 18.2665 29.3332 17.0665 29.3332C15.7332 29.3332 14.6665 30.2666 14.6665 31.4666C14.6665 33.9999 19.8665 33.0666 28.5331 29.1999C35.5998 25.9999 44.9331 25.9999 52.133 29.3332C55.733 30.9332 58.533 31.3332 59.1997 30.6666C60.7997 29.0666 60.7997 29.0666 52.3997 25.5999C43.4664 21.8666 37.1997 21.9999 27.3331 25.9999Z" fill="#0A2F46"/><path d="M64.7998 23.8666C62.9331 24.5333 62.6664 25.1999 63.7331 25.8666C64.9331 26.5332 62.9331 29.7332 57.3331 35.9999C50.3998 43.7332 48.7998 45.0665 46.7998 43.7332C44.9332 42.5332 43.1998 43.7332 36.2665 50.5332C28.7999 58.1331 27.5999 58.7998 23.0666 58.3998C18.7999 58.1331 17.8666 57.4665 17.5999 54.6665C17.1999 51.8665 17.3333 51.7332 19.1999 53.1998C21.3333 55.0665 25.3332 54.3998 25.3332 52.1331C25.3332 49.5998 21.3333 46.9332 18.5333 47.5998C15.0666 48.5332 13.3333 53.0665 14.9333 57.3331C16.5333 61.4664 18.2666 62.6664 23.4666 62.6664C27.7332 62.6664 35.3332 57.8665 41.1999 51.4665C44.1332 48.3998 44.6665 48.2665 46.6665 49.9998C48.6665 51.7331 49.7332 50.9332 58.1331 41.3332C63.1998 35.4665 68.2664 30.7999 69.3331 31.0666C70.6664 31.1999 71.4664 29.9999 71.7331 26.9332C72.1331 22.3999 70.3997 21.5999 64.7998 23.8666Z" fill="#0A2F46"/><path d="M27.9998 32.6666C23.9998 34.3999 19.3332 35.8666 17.7332 35.9999C13.7332 35.9999 13.5999 39.9999 17.4665 39.9999C19.0665 39.9999 23.8665 41.5999 28.1331 43.4665C33.0665 45.7332 36.7998 46.6665 38.2664 45.9999C40.2664 45.1999 40.2664 44.9332 38.6664 44.3999C37.5998 43.9999 33.9998 42.5332 30.6665 41.0665L24.6665 38.3999L29.9998 35.8666C35.3331 33.4666 35.3331 33.4666 35.9998 36.2666C37.0664 40.3999 40.6664 42.2665 43.1997 40.1332C44.3997 39.0665 45.3331 37.1999 45.3331 35.8666C45.3331 33.4666 45.5997 33.4666 49.8664 35.1999C54.133 36.9332 55.9997 36.7999 55.9997 34.5332C55.9997 32.7999 45.3331 29.3333 40.2664 29.3333C37.5998 29.4666 31.9998 30.9332 27.9998 32.6666ZM41.5998 36.2666C39.5998 38.2666 38.1331 36.7999 39.1998 33.8666C39.8664 32.1332 40.3998 31.8666 41.5998 33.0666C42.7997 34.2666 42.7997 35.0666 41.5998 36.2666ZM52.133 50.5332C49.3331 54.3998 48.2664 61.3331 50.3997 61.3331C51.5997 61.3331 60.533 50.6665 59.8663 50.2665C59.5997 49.9998 58.3997 49.1998 57.0664 48.2665C55.1997 46.7999 54.533 47.1999 52.133 50.5332Z" fill="#0A2F46"/></svg>"##;

/// Build the PDF page footer: timestamp left, page count center, brand right.
pub fn default_footer(printed_at: Option<&str>, locale: &str) -> String {
    let (printed_label, page_label, of_label) = footer_labels(locale);
    let date_html = printed_at
        .map(|printed_at| format!("<span>{printed_label} {printed_at}</span>"))
        .unwrap_or_else(|| "<span></span>".to_string());
    format!(
        "<div style=\"width:100%;font-size:10px;display:flex;justify-content:space-between;align-items:center;padding:0 .4in;\">{date_html}<span>{page_label} <span class='pageNumber'></span> {of_label} <span class='totalPages'></span></span><span>powered by {FOOTER_LOGO}</span></div>"
    )
}

pub(crate) fn css_inches(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let (number, factor) = if let Some(number) = value.strip_suffix("in") {
        (number, 1.0)
    } else if let Some(number) = value.strip_suffix("cm") {
        (number, 1.0 / 2.54)
    } else if let Some(number) = value.strip_suffix("mm") {
        (number, 1.0 / 25.4)
    } else if let Some(number) = value.strip_suffix("pt") {
        (number, 1.0 / 72.0)
    } else if let Some(number) = value.strip_suffix("pc") {
        (number, 1.0 / 6.0)
    } else if let Some(number) = value.strip_suffix("px") {
        (number, 1.0 / 96.0)
    } else {
        (value, 1.0 / 96.0)
    };
    let number: f64 = number.trim().parse().ok()?;
    Some(number * factor)
}

pub(crate) fn margin_inches(margin: &str) -> Option<f64> {
    css_inches(margin)
}

/// Process-wide PDF pool metrics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfPoolStats {
    /// Number of live worker threads (0 when the pool is not started).
    pub workers: usize,
    /// Workers currently rendering or queued.
    pub active_workers: usize,
    /// Render jobs accepted but not yet completed.
    pub in_flight: usize,
    /// Chromium launches since process start.
    pub browser_launches: usize,
    /// Completed render jobs since process start.
    pub renders: usize,
    /// Browser closes triggered by the idle timeout.
    pub idle_closes: usize,
}

/// PDF backend error.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PdfError {
    /// The backend is not implemented for this build.
    #[error("PDF backend is not implemented yet")]
    NotImplemented,
    /// Backend or option error.
    #[error("PDF backend error: {0}")]
    Message(String),
}
/// Everything one PDF render needs.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct PdfRenderRequest<'a> {
    /// HTML document to render.
    pub html: &'a str,
    /// Page and print options.
    pub options: &'a PdfOptions,
    /// Resolved document metadata.
    pub metadata: &'a PdfMetadata,
    /// Enable PDF/UA-1 metadata and tagged output.
    pub pdf_ua: bool,
    /// Enable PDF/UA-2 metadata and tagged output (PDF 2.0).
    pub pdf_ua2: bool,
    /// PDF/A conformance target.
    pub pdf_a: Option<PdfAConformance>,
    /// Files embedded in the PDF.
    pub attachments: &'a [PdfAttachment],
    /// Anchor to title map used for the outline.
    pub toc: &'a BTreeMap<String, String>,
    /// AES-256 encryption settings.
    pub encryption: Option<&'a PdfEncryption>,
}

impl<'a> PdfRenderRequest<'a> {
    /// Build a request with every field explicit.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        html: &'a str,
        options: &'a PdfOptions,
        metadata: &'a PdfMetadata,
        pdf_ua: bool,
        pdf_ua2: bool,
        pdf_a: Option<PdfAConformance>,
        attachments: &'a [PdfAttachment],
        toc: &'a BTreeMap<String, String>,
        encryption: Option<&'a PdfEncryption>,
    ) -> Self {
        Self {
            html,
            options,
            metadata,
            pdf_ua,
            pdf_ua2,
            pdf_a,
            attachments,
            toc,
            encryption,
        }
    }
}

/// Future returned by [`PdfRenderer::render_async`].
pub type PdfRenderFuture<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, PdfError>> + Send + 'a>>;

/// Port for PDF backends: the service renders through this trait.
///
/// Implement it to plug another engine (WeasyPrint, an in-process renderer or
/// a test double) without touching the service layer.
pub trait PdfRenderer: Send + Sync {
    /// Render one request to PDF bytes.
    fn render_async<'a>(&'a self, request: PdfRenderRequest<'a>) -> PdfRenderFuture<'a>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_resolution_matches_python_defaults_and_env_fallback() {
        assert_eq!(resolve_backend_value(None, None).unwrap(), PdfBackend::Chromium);
        assert_eq!(resolve_backend_value(None, Some("")).unwrap(), PdfBackend::Chromium);
        assert_eq!(
            resolve_backend_value(None, Some("weasyprint")).unwrap(),
            PdfBackend::ExternalWeasyPrint
        );
        assert_eq!(resolve_backend_value(None, Some("chromium")).unwrap(), PdfBackend::Chromium);
        assert_eq!(
            resolve_backend_value(Some(PdfBackend::Chromium), Some("weasyprint")).unwrap(),
            PdfBackend::Chromium
        );
        let error = resolve_backend_value(None, Some("pagedjs")).unwrap_err();
        assert!(error.to_string().contains("Invalid PDF backend"), "{error}");

        assert!(!PdfOptions::default().uses_explicit_backend());
        assert!(PdfOptions::default().with_backend(PdfBackend::Chromium).uses_explicit_backend());
        let deserialized: PdfOptions = serde_json::from_value(serde_json::json!({
            "backend": "weasyprint",
            "format": "A4",
            "landscape": false,
            "display_header_footer": true,
            "header_template": null,
            "footer_template": null,
            "margin": {"top": ".15in", "bottom": ".4in", "left": ".15in", "right": ".15in"},
            "print_background": true,
            "scale": null,
            "page_ranges": null,
            "width": null,
            "height": null,
            "timeout_ms": null,
            "outline": false,
            "tagged": false,
            "prefer_css_page_size": false,
            "allowed_hosts": null,
            "debug_dir": null
        }))
        .unwrap();
        assert!(deserialized.uses_explicit_backend());
    }

    #[test]
    fn footer_labels_cover_all_reference_languages() {
        assert_eq!(footer_labels("pt-BR"), ("Impresso em", "Página", "de"));
        assert_eq!(footer_labels("en-US"), ("Printed on", "Page", "of"));
        assert_eq!(footer_labels("es-MX"), ("Impreso el", "Página", "de"));
        assert_eq!(footer_labels("fr-FR"), ("Imprimé le", "Page", "sur"));
        assert_eq!(footer_labels("de-DE"), ("Gedruckt am", "Seite", "von"));
        assert_eq!(footer_labels("it-IT"), ("Stampato il", "Pagina", "di"));
        assert_eq!(footer_labels("nl-NL"), ("Afgedrukt op", "Pagina", "van"));
        assert_eq!(footer_labels("ja-JP"), ("Printed on", "Page", "of"));
    }

    #[test]
    fn facturx_permissions_and_metadata_builders_cover_all_variants() {
        for (level, expected) in [
            (FacturXLevel::Minimum, "MINIMUM"),
            (FacturXLevel::BasicWl, "BASIC WL"),
            (FacturXLevel::Basic, "BASIC"),
            (FacturXLevel::En16931, "EN16931"),
            (FacturXLevel::Extended, "EXTENDED"),
        ] {
            assert_eq!(level.as_str(), expected);
        }
        let invoice = FacturX::new("<xml/>")
            .with_file_name("custom.xml")
            .with_version("2.0")
            .with_level(FacturXLevel::Extended);
        assert_eq!(invoice.file_name, "custom.xml");
        assert_eq!(invoice.version, "2.0");
        assert_eq!(invoice.level, FacturXLevel::Extended);
        assert_eq!(invoice.attachment().name, "custom.xml");

        assert_eq!(PdfPermissions::default(), PdfPermissions::all());
        assert_eq!(PdfPermissions::none(), PdfPermissions::none());
        let permissions = PdfPermissions::none()
            .with_high_quality_print(true)
            .with_modify(true)
            .with_copy(true)
            .with_annotate(true)
            .with_fill_forms(true)
            .with_assemble(true);
        assert!(permissions.print && permissions.print_high_quality);
        assert!(!permissions.with_print(false).print_high_quality);

        let base = PdfMetadata::new().with_title("Base");
        let merged = base.with_overrides(&PdfMetadata::new().with_factur_x(invoice));
        assert_eq!(merged.title.as_deref(), Some("Base"));
        assert!(merged.factur_x.is_some());
        let options = PdfOptions::default()
            .with_weasyprint_footer_left("left")
            .with_footer_template("<footer/>");
        assert_eq!(options.weasyprint_footer_left.as_deref(), Some("left"));
        assert_eq!(options.footer_template.as_deref(), Some("<footer/>"));
    }
}
