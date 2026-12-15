//! Chromium/CDP PDF backend for `isis-report-lib`.
//!
//! Chromium is reused through a small process-wide worker pool (one browser per
//! worker thread), so consecutive PDFs avoid a browser launch. Pages run with
//! JavaScript disabled, service workers bypassed and outbound http(s) blocked
//! unless `allowed_hosts` is set. PDF options map to CDP's `Page.printToPDF`.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use crate::payload::Meta;

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::emulation::SetScriptExecutionDisabledParams;
use chromiumoxide::cdp::browser_protocol::fetch::{
    ContinueRequestParams, EnableParams as FetchEnableParams, EventRequestPaused, FailRequestParams, RequestPattern,
};
use chromiumoxide::cdp::browser_protocol::network::{BlockPattern, ErrorReason, SetBlockedUrLsParams, SetBypassServiceWorkerParams};
use chromiumoxide::cdp::browser_protocol::page::{CaptureScreenshotFormat, PrintToPdfParams};
use chromiumoxide::cdp::browser_protocol::tracing::{
    EndParams as TracingEndParams, EventDataCollected, EventTracingComplete, StartParams as TracingStartParams, StartTransferMode,
    TraceConfig, TraceConfigRecordMode,
};
use chromiumoxide::page::ScreenshotParams;
use chromiumoxide::Page;
use futures::StreamExt;
use lopdf::content::{Content, Operation};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::encryption::{EncryptionState, EncryptionVersion, Permissions as LopdfPermissions};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};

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
    fn inches(&self) -> Option<(f64, f64)> {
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

    /// Return `true` when no metadata fields are set.
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.author.is_none()
            && self.subject.is_none()
            && self.keywords.is_none()
            && self.creator.is_none()
            && self.language.is_none()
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
    fn pdf_name(self) -> &'static str {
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

fn permissions_from_lopdf(bits: LopdfPermissions) -> PdfPermissions {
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

fn permissions_text(permissions: PdfPermissions) -> String {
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

fn is_font_dictionary(dictionary: &lopdf::Dictionary) -> bool {
    dictionary
        .get(b"Type")
        .ok()
        .and_then(|object| object.as_name().ok())
        .is_some_and(|name| name == b"Font")
        || dictionary.has(b"BaseFont")
}

fn font_subtype(dictionary: &lopdf::Dictionary) -> Option<String> {
    dictionary
        .get(b"Subtype")
        .ok()
        .and_then(|object| object.as_name().ok())
        .map(|name| String::from_utf8_lossy(name).into_owned())
}

fn font_name(dictionary: &lopdf::Dictionary) -> Option<String> {
    match dictionary.get(b"BaseFont").ok()? {
        Object::Name(name) => Some(String::from_utf8_lossy(name).into_owned()),
        Object::String(text, _) => Some(String::from_utf8_lossy(text).into_owned()),
        _ => None,
    }
}

fn resolve_dictionary<'a>(document: &'a Document, object: &'a Object) -> Option<&'a lopdf::Dictionary> {
    match object {
        Object::Dictionary(dictionary) => Some(dictionary),
        Object::Reference(id) => document.get_object(*id).ok().and_then(|object| object.as_dict().ok()),
        _ => None,
    }
}

fn resolves_to_stream(document: &Document, object: &Object) -> bool {
    match object {
        Object::Stream(_) => true,
        Object::Reference(id) => document.get_object(*id).is_ok_and(|object| matches!(object, Object::Stream(_))),
        _ => false,
    }
}

fn font_file_key(document: &Document, descriptor: &lopdf::Dictionary) -> Option<String> {
    for key in [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"] {
        if descriptor.get(key).is_ok_and(|object| resolves_to_stream(document, object)) {
            return Some(String::from_utf8_lossy(key).into_owned());
        }
    }
    None
}

fn audit_type0_font(document: &Document, font: &lopdf::Dictionary) -> (String, Option<String>) {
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
        }
    }
}

impl PdfOptions {
    /// Select the PDF backend.
    pub fn with_backend(mut self, backend: PdfBackend) -> Self {
        self.backend = backend;
        self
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

const DEBUG_MAX_BYTES: u64 = 50 * 1024 * 1024;
/// Unmodified ICC sRGB profile used for PDF/A output intents.
const SRGB_ICC: &[u8] = include_bytes!("../assets/sRGB2014.icc");

#[cfg(feature = "weasyprint-cli")]
struct TempWorkspace(PathBuf);

#[cfg(feature = "weasyprint-cli")]
impl TempWorkspace {
    fn new() -> Result<Self, PdfError> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let directory = std::env::temp_dir().join(format!("isis-report-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&directory).map_err(|error| PdfError::Message(format!("Cannot create a temporary directory: {error}")))?;
        Ok(Self(directory))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "weasyprint-cli")]
impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const FOOTER_STRINGS: [(&str, &str, &str); 2] = [("Impresso em", "Página", "de"), ("Printed on", "Page", "of")];

const FOOTER_LOGO: &str = r##"<svg width="28" height="28" viewBox="0 0 86 86" fill="none" xmlns="http://www.w3.org/2000/svg" style="vertical-align:middle"><path d="M27.3331 25.9999C22.9331 27.8666 18.2665 29.3332 17.0665 29.3332C15.7332 29.3332 14.6665 30.2666 14.6665 31.4666C14.6665 33.9999 19.8665 33.0666 28.5331 29.1999C35.5998 25.9999 44.9331 25.9999 52.133 29.3332C55.733 30.9332 58.533 31.3332 59.1997 30.6666C60.7997 29.0666 60.7997 29.0666 52.3997 25.5999C43.4664 21.8666 37.1997 21.9999 27.3331 25.9999Z" fill="#0A2F46"/><path d="M64.7998 23.8666C62.9331 24.5333 62.6664 25.1999 63.7331 25.8666C64.9331 26.5332 62.9331 29.7332 57.3331 35.9999C50.3998 43.7332 48.7998 45.0665 46.7998 43.7332C44.9332 42.5332 43.1998 43.7332 36.2665 50.5332C28.7999 58.1331 27.5999 58.7998 23.0666 58.3998C18.7999 58.1331 17.8666 57.4665 17.5999 54.6665C17.1999 51.8665 17.3333 51.7332 19.1999 53.1998C21.3333 55.0665 25.3332 54.3998 25.3332 52.1331C25.3332 49.5998 21.3333 46.9332 18.5333 47.5998C15.0666 48.5332 13.3333 53.0665 14.9333 57.3331C16.5333 61.4664 18.2666 62.6664 23.4666 62.6664C27.7332 62.6664 35.3332 57.8665 41.1999 51.4665C44.1332 48.3998 44.6665 48.2665 46.6665 49.9998C48.6665 51.7331 49.7332 50.9332 58.1331 41.3332C63.1998 35.4665 68.2664 30.7999 69.3331 31.0666C70.6664 31.1999 71.4664 29.9999 71.7331 26.9332C72.1331 22.3999 70.3997 21.5999 64.7998 23.8666Z" fill="#0A2F46"/><path d="M27.9998 32.6666C23.9998 34.3999 19.3332 35.8666 17.7332 35.9999C13.7332 35.9999 13.5999 39.9999 17.4665 39.9999C19.0665 39.9999 23.8665 41.5999 28.1331 43.4665C33.0665 45.7332 36.7998 46.6665 38.2664 45.9999C40.2664 45.1999 40.2664 44.9332 38.6664 44.3999C37.5998 43.9999 33.9998 42.5332 30.6665 41.0665L24.6665 38.3999L29.9998 35.8666C35.3331 33.4666 35.3331 33.4666 35.9998 36.2666C37.0664 40.3999 40.6664 42.2665 43.1997 40.1332C44.3997 39.0665 45.3331 37.1999 45.3331 35.8666C45.3331 33.4666 45.5997 33.4666 49.8664 35.1999C54.133 36.9332 55.9997 36.7999 55.9997 34.5332C55.9997 32.7999 45.3331 29.3333 40.2664 29.3333C37.5998 29.4666 31.9998 30.9332 27.9998 32.6666ZM41.5998 36.2666C39.5998 38.2666 38.1331 36.7999 39.1998 33.8666C39.8664 32.1332 40.3998 31.8666 41.5998 33.0666C42.7997 34.2666 42.7997 35.0666 41.5998 36.2666ZM52.133 50.5332C49.3331 54.3998 48.2664 61.3331 50.3997 61.3331C51.5997 61.3331 60.533 50.6665 59.8663 50.2665C59.5997 49.9998 58.3997 49.1998 57.0664 48.2665C55.1997 46.7999 54.533 47.1999 52.133 50.5332Z" fill="#0A2F46"/></svg>"##;

/// Build the PDF page footer: timestamp left, page count center, brand right.
pub fn default_footer(printed_at: Option<&str>, locale: &str) -> String {
    let lang = if locale.replace('_', "-").to_lowercase().starts_with("pt") {
        0
    } else {
        1
    };
    let (printed_label, page_label, of_label) = FOOTER_STRINGS[lang];
    let date_html = printed_at
        .map(|printed_at| format!("<span>{printed_label} {printed_at}</span>"))
        .unwrap_or_else(|| "<span></span>".to_string());
    format!(
        "<div style=\"width:100%;font-size:10px;display:flex;justify-content:space-between;align-items:center;padding:0 .4in;\">{date_html}<span>{page_label} <span class='pageNumber'></span> {of_label} <span class='totalPages'></span></span><span>powered by {FOOTER_LOGO}</span></div>"
    )
}

fn css_inches(value: &str) -> Option<f64> {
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

fn margin_inches(margin: &str) -> Option<f64> {
    css_inches(margin)
}

struct DebugTrace {
    directory: PathBuf,
    events: Arc<Mutex<Vec<serde_json::Value>>>,
    data_task: tokio::task::JoinHandle<()>,
    complete_task: tokio::task::JoinHandle<()>,
    complete_rx: tokio::sync::oneshot::Receiver<()>,
}

impl DebugTrace {
    async fn start(browser: &Browser, directory: &Path, html: &str) -> Result<Self, PdfError> {
        if directory.as_os_str().is_empty() {
            return Err(PdfError::Message("PDF debug directory must be a non-empty path".to_string()));
        }
        if directory.exists() && !directory.is_dir() {
            return Err(PdfError::Message(format!(
                "PDF debug directory is not a directory: {}",
                directory.display()
            )));
        }
        std::fs::create_dir_all(directory).map_err(|error| PdfError::Message(format!("Cannot create the debug directory: {error}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700));
        }
        write_debug_html(directory, html)?;

        let mut data_stream = browser.event_listener::<EventDataCollected>().await.map_err(|error| {
            cleanup_debug_artifacts(directory);
            PdfError::Message(format!("Cannot listen for trace data: {error}"))
        })?;
        let mut complete_stream = browser.event_listener::<EventTracingComplete>().await.map_err(|error| {
            cleanup_debug_artifacts(directory);
            PdfError::Message(format!("Cannot listen for trace completion: {error}"))
        })?;
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let data_task = tokio::spawn(async move {
            while let Some(event) = data_stream.next().await {
                if let Ok(mut collected) = sink.lock() {
                    collected.extend(event.value.iter().cloned());
                }
            }
        });
        let (complete_tx, complete_rx) = tokio::sync::oneshot::channel();
        let complete_task = tokio::spawn(async move {
            if complete_stream.next().await.is_some() {
                let _ = complete_tx.send(());
            }
        });

        let trace_config = TraceConfig::builder()
            .record_mode(TraceConfigRecordMode::RecordAsMuchAsPossible)
            .trace_buffer_size_in_kb(50.0 * 1024.0)
            .included_categories([
                "devtools.timeline",
                "disabled-by-default-devtools.timeline",
                "blink.user_timing",
                "loading",
                "v8",
            ])
            .build();
        let start = TracingStartParams::builder()
            .transfer_mode(StartTransferMode::ReportEvents)
            .trace_config(trace_config)
            .build();
        if let Err(error) = browser.execute(start).await {
            data_task.abort();
            complete_task.abort();
            cleanup_debug_artifacts(directory);
            return Err(PdfError::Message(format!("Cannot start the CDP trace: {error}")));
        }

        Ok(Self {
            directory: directory.to_path_buf(),
            events,
            data_task,
            complete_task,
            complete_rx,
        })
    }

    async fn abort(self, browser: &Browser) {
        let _ = tokio::time::timeout(Duration::from_secs(5), browser.execute(TracingEndParams::default())).await;
        self.data_task.abort();
        self.complete_task.abort();
    }

    async fn finish(self, browser: &Browser) -> Result<(), PdfError> {
        let end = browser.execute(TracingEndParams::default()).await;
        let _ = tokio::time::timeout(Duration::from_secs(5), self.complete_rx).await;
        // Events are queued on the listener task; give it a moment to drain
        // the last dataCollected chunks before writing.
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.data_task.abort();
        self.complete_task.abort();
        end.map_err(|error| PdfError::Message(format!("Cannot stop the CDP trace: {error}")))?;

        let events = self
            .events
            .lock()
            .map_err(|_| PdfError::Message("Trace data lock was poisoned".to_string()))?
            .clone();
        let bytes = serde_json::to_vec(&events).map_err(|error| PdfError::Message(format!("Cannot serialize the CDP trace: {error}")))?;
        write_debug_trace(&self.directory, &bytes)
    }
}

const DEFAULT_MAX_POOL_WORKERS: usize = 4;
const MAX_POOL_WORKERS: usize = 8;
const DEFAULT_IDLE_SECS: u64 = 300;
static BROWSER_LAUNCHES: AtomicUsize = AtomicUsize::new(0);
static PDF_RENDERS: AtomicUsize = AtomicUsize::new(0);
static PDF_IDLE_CLOSES: AtomicUsize = AtomicUsize::new(0);
static PDF_POOL: LazyLock<Mutex<Option<Arc<PdfPool>>>> = LazyLock::new(|| Mutex::new(None));

struct PoolJob {
    html: String,
    options: PdfOptions,
    allowed_hosts: Option<Vec<String>>,
    reply: oneshot::Sender<Result<Vec<u8>, PdfError>>,
}

enum PoolMessage {
    Render(Box<PoolJob>),
    Shutdown,
}

struct WorkerHandle {
    sender: mpsc::UnboundedSender<PoolMessage>,
    in_flight: Arc<AtomicUsize>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

struct PdfPool {
    workers: Vec<WorkerHandle>,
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

fn pool_worker_count() -> usize {
    std::env::var("ISIS_REPORT_PDF_WORKERS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|value| value.get())
                .unwrap_or(1)
                .clamp(1, DEFAULT_MAX_POOL_WORKERS)
        })
        .min(MAX_POOL_WORKERS)
}

fn pool_idle_timeout() -> Option<Duration> {
    let seconds = std::env::var("ISIS_REPORT_PDF_IDLE_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_IDLE_SECS);
    (seconds > 0).then(|| Duration::from_secs(seconds))
}

impl PdfPool {
    fn new() -> Result<Self, PdfError> {
        let count = pool_worker_count();
        let mut workers = Vec::with_capacity(count);
        for index in 0..count {
            workers.push(spawn_worker(index, pool_idle_timeout())?);
        }
        Ok(Self { workers })
    }

    fn pick(&self) -> &WorkerHandle {
        self.workers
            .iter()
            .min_by_key(|worker| worker.in_flight.load(Ordering::Relaxed))
            .expect("a PDF pool has at least one worker")
    }

    fn shutdown(&self) {
        for worker in &self.workers {
            let _ = worker.sender.send(PoolMessage::Shutdown);
        }
        for worker in &self.workers {
            if let Ok(mut guard) = worker.thread.lock() {
                if let Some(thread) = guard.take() {
                    let _ = thread.join();
                }
            }
        }
    }
}

impl Drop for PdfPool {
    fn drop(&mut self) {
        for worker in &self.workers {
            let _ = worker.sender.send(PoolMessage::Shutdown);
        }
    }
}

fn spawn_worker(index: usize, idle: Option<Duration>) -> Result<WorkerHandle, PdfError> {
    let (sender, mut receiver) = mpsc::unbounded_channel::<PoolMessage>();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let thread = std::thread::Builder::new()
        .name(format!("isis-report-pdf-{index}"))
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    log::error!("Cannot start the PDF worker runtime: {error}");
                    return;
                }
            };
            runtime.block_on(async move {
                let mut state = WorkerState::default();
                loop {
                    let message = match idle {
                        Some(idle) => match tokio::time::timeout(idle, receiver.recv()).await {
                            Ok(Some(message)) => message,
                            Ok(None) => break,
                            Err(_) => {
                                PDF_IDLE_CLOSES.fetch_add(1, Ordering::Relaxed);
                                state.reset().await;
                                continue;
                            }
                        },
                        None => match receiver.recv().await {
                            Some(message) => message,
                            None => break,
                        },
                    };
                    match message {
                        PoolMessage::Render(job) => {
                            PDF_RENDERS.fetch_add(1, Ordering::Relaxed);
                            let job = *job;
                            let result = state.render(&job.html, &job.options, job.allowed_hosts.as_deref()).await;
                            let _ = job.reply.send(result);
                        }
                        PoolMessage::Shutdown => break,
                    }
                }
                state.reset().await;
            });
        })
        .map_err(|error| PdfError::Message(format!("Cannot spawn the PDF worker: {error}")))?;
    Ok(WorkerHandle {
        sender,
        in_flight,
        thread: Mutex::new(Some(thread)),
    })
}

async fn remove_profile(path: PathBuf) {
    for _ in 0..50 {
        if std::fs::remove_dir_all(&path).is_ok() || !path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = std::fs::remove_dir_all(path);
}

fn create_profile_dir() -> Result<PathBuf, PdfError> {
    let base = std::env::temp_dir();
    for _ in 0..16 {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|error| PdfError::Message(format!("Cannot generate a Chromium profile name: {error}")))?;
        let path = base.join(format!(
            "isis-report-chromium-{}-{:016x}",
            std::process::id(),
            u64::from_le_bytes(bytes)
        ));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(PdfError::Message(format!("Cannot create the Chromium profile directory: {error}"))),
        }
    }
    Err(PdfError::Message("Cannot create a unique Chromium profile directory".to_string()))
}

#[derive(Default)]
struct WorkerState {
    browser: Option<Browser>,
    handler: Option<tokio::task::JoinHandle<()>>,
    profile: Option<PathBuf>,
}

impl WorkerState {
    async fn ensure_browser(&mut self) -> Result<(), PdfError> {
        let healthy = match self.browser.as_ref() {
            Some(browser) if !self.handler.as_ref().is_some_and(tokio::task::JoinHandle::is_finished) => browser.version().await.is_ok(),
            _ => false,
        };
        if healthy {
            return Ok(());
        }
        self.reset().await;
        let profile = create_profile_dir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o700));
        }
        let config = match BrowserConfig::builder()
            .user_data_dir(&profile)
            .launch_timeout(Duration::from_secs(60))
            .build()
        {
            Ok(config) => config,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&profile);
                return Err(PdfError::Message(format!("Cannot configure Chromium: {error}")));
            }
        };
        let (browser, mut handler) = match Browser::launch(config).await {
            Ok(launched) => launched,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&profile);
                return Err(PdfError::Message(format!("Cannot launch Chromium: {error}")));
            }
        };
        BROWSER_LAUNCHES.fetch_add(1, Ordering::SeqCst);
        self.handler = Some(tokio::spawn(async move {
            while let Some(event) = handler.next().await {
                if event.is_err() {
                    break;
                }
            }
        }));
        self.browser = Some(browser);
        self.profile = Some(profile);
        Ok(())
    }

    async fn reset(&mut self) {
        if let Some(mut browser) = self.browser.take() {
            let _ = tokio::time::timeout(Duration::from_secs(5), browser.close()).await;
        }
        if let Some(handler) = self.handler.take() {
            handler.abort();
        }
        if let Some(profile) = self.profile.take() {
            remove_profile(profile).await;
        }
    }

    async fn render(&mut self, html: &str, options: &PdfOptions, allowed_hosts: Option<&[String]>) -> Result<Vec<u8>, PdfError> {
        self.ensure_browser().await?;
        let result = {
            let browser = self.browser.as_ref().expect("browser was just ensured");
            render_with_browser(browser, html, options, allowed_hosts).await
        };
        if result.is_err() {
            let healthy = match self.browser.as_ref() {
                Some(browser) => browser.version().await.is_ok(),
                None => false,
            };
            if !healthy {
                self.reset().await;
            }
        }
        result
    }
}

fn pool_handle() -> Result<Arc<PdfPool>, PdfError> {
    let mut guard = PDF_POOL
        .lock()
        .map_err(|_| PdfError::Message("PDF pool lock was poisoned".to_string()))?;
    if guard.is_none() {
        *guard = Some(Arc::new(PdfPool::new()?));
    }
    guard
        .as_ref()
        .cloned()
        .ok_or_else(|| PdfError::Message("PDF pool is unavailable".to_string()))
}

fn invalidate_pool(pool: &Arc<PdfPool>) {
    if let Ok(mut guard) = PDF_POOL.lock() {
        if guard.as_ref().is_some_and(|current| Arc::ptr_eq(current, pool)) {
            *guard = None;
        }
    }
}

/// Ask the shared Chromium workers to close their browsers.
///
/// Blocks until every worker has closed its browser and exited. Call this
/// before process shutdown if the process keeps other output pipes open.
pub fn shutdown_pdf_pool() {
    let pool = PDF_POOL.lock().ok().and_then(|mut guard| guard.take());
    if let Some(pool) = pool {
        pool.shutdown();
    }
}

/// Process-wide PDF pool metrics.
pub fn pdf_pool_stats() -> PdfPoolStats {
    let pool = PDF_POOL.lock().ok().and_then(|guard| guard.as_ref().cloned());
    let (workers, active_workers, in_flight) = match pool.as_ref() {
        Some(pool) => {
            let in_flight = pool.workers.iter().map(|worker| worker.in_flight.load(Ordering::Relaxed)).sum();
            let active_workers = pool
                .workers
                .iter()
                .filter(|worker| worker.in_flight.load(Ordering::Relaxed) > 0)
                .count();
            (pool.workers.len(), active_workers, in_flight)
        }
        None => (0, 0, 0),
    };
    PdfPoolStats {
        workers,
        active_workers,
        in_flight,
        browser_launches: BROWSER_LAUNCHES.load(Ordering::Relaxed),
        renders: PDF_RENDERS.load(Ordering::Relaxed),
        idle_closes: PDF_IDLE_CLOSES.load(Ordering::Relaxed),
    }
}

struct InFlightGuard(Arc<AtomicUsize>);

impl InFlightGuard {
    fn new(counter: Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self(counter)
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn pool_render(html: &str, options: &PdfOptions, allowed_hosts: Option<Vec<String>>) -> Result<Vec<u8>, PdfError> {
    let mut last_error = None;
    for attempt in 0..2 {
        let pool = pool_handle()?;
        let worker = pool.pick();
        let _guard = InFlightGuard::new(Arc::clone(&worker.in_flight));
        let (reply, response) = oneshot::channel();
        let message = PoolMessage::Render(Box::new(PoolJob {
            html: html.to_string(),
            options: options.clone(),
            allowed_hosts: allowed_hosts.clone(),
            reply,
        }));
        if worker.sender.send(message).is_err() {
            last_error = Some(PdfError::Message("PDF worker is not running".to_string()));
            invalidate_pool(&pool);
            if attempt == 0 {
                continue;
            }
            break;
        }
        match response.await {
            Ok(result) => return result,
            Err(_) => {
                last_error = Some(PdfError::Message("PDF worker dropped the request".to_string()));
                invalidate_pool(&pool);
                if attempt == 0 {
                    continue;
                }
            }
        }
    }
    Err(last_error.unwrap_or_else(|| PdfError::Message("PDF pool is unavailable".to_string())))
}

/// Render HTML to PDF with Chromium (CDP).
pub async fn render_html_to_pdf(html: &str, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    options.validate()?;
    if options.backend == PdfBackend::ExternalWeasyPrint {
        return render_weasyprint(html, options).await;
    }
    let allowed_hosts = options.allowed_hosts.as_deref().map(validate_allowed_hosts).transpose()?;
    pool_render(html, options, allowed_hosts).await
}

/// Render HTML to PDF and apply document metadata/PDF-UA post-processing.
pub async fn render_html_to_pdf_with_metadata(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_and_pdf_a(html, options, metadata, pdf_ua, None).await
}

/// Render HTML to PDF and apply document metadata, PDF/UA and PDF/A
/// post-processing.
pub async fn render_html_to_pdf_with_metadata_and_pdf_a(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_and_attachments(html, options, metadata, pdf_ua, pdf_a, &[]).await
}

/// Render HTML to PDF and apply metadata, PDF/UA, PDF/A and attachments.
pub async fn render_html_to_pdf_with_metadata_and_attachments(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_attachments_and_toc(html, options, metadata, pdf_ua, pdf_a, attachments, &BTreeMap::new(), None).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn render_html_to_pdf_with_metadata_attachments_and_toc(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    toc_titles: &BTreeMap<String, String>,
    encryption: Option<&PdfEncryption>,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
        html,
        options,
        metadata,
        pdf_ua,
        false,
        pdf_a,
        attachments,
        toc_titles,
        encryption,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_ua2: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    toc_titles: &BTreeMap<String, String>,
    encryption: Option<&PdfEncryption>,
) -> Result<Vec<u8>, PdfError> {
    let ua = pdf_ua || pdf_ua2;
    if ua && options.backend == PdfBackend::ExternalWeasyPrint {
        return Err(PdfError::Message(
            "PDF/UA requires the Chromium backend; WeasyPrint does not emit tagged PDF".to_string(),
        ));
    }
    if pdf_a.is_some() && options.backend == PdfBackend::ExternalWeasyPrint {
        return Err(PdfError::Message(
            "PDF/A requires the Chromium backend; WeasyPrint output is not post-processed for PDF/A".to_string(),
        ));
    }
    if !pdf_ua2 && pdf_ua && pdf_a.is_some_and(|pdf_a| pdf_a.part() == 4) {
        return Err(PdfError::Message(
            "PDF/A-4 uses PDF 2.0 and cannot be combined with PDF/UA-1; use PDF/UA-2".to_string(),
        ));
    }
    if pdf_ua2 && pdf_a.is_some_and(|pdf_a| pdf_a.part() != 4) {
        return Err(PdfError::Message(
            "PDF/UA-2 requires PDF 2.0; combine it with PDF/A-4 or no PDF/A profile".to_string(),
        ));
    }
    if !pdf_ua2 && pdf_ua && pdf_a.is_some_and(|pdf_a| pdf_a.part() == 1) {
        return Err(PdfError::Message(
            "PDF/A-1 uses PDF 1.4 and cannot be combined with PDF/UA-1".to_string(),
        ));
    }
    if ua && encryption.is_some() {
        return Err(PdfError::Message("PDF/UA output cannot be encrypted in this release".to_string()));
    }
    if let Some(encryption) = encryption {
        validate_encryption(encryption, pdf_a)?;
    }
    validate_attachments(attachments, pdf_a)?;
    let level_a = pdf_a.is_some_and(PdfAConformance::is_level_a);
    let tagged = options.tagged || options.outline || ua || level_a;
    let effective = effective_pdf_options(options, ua, level_a);
    let pdf = render_html_to_pdf(html, &effective).await?;
    apply_pdf_metadata_with_toc_ua2(pdf, metadata, pdf_ua, pdf_ua2, tagged, pdf_a, attachments, toc_titles, encryption)
}

/// Adjust the caller options for the requested conformance profile.
///
/// PDF/UA always needs a tagged PDF. Chromium's generated header/footer is
/// not part of the tagged structure, so it is disabled for PDF/UA.
fn effective_pdf_options(options: &PdfOptions, pdf_ua: bool, level_a: bool) -> PdfOptions {
    let mut effective = options.clone();
    if pdf_ua || level_a {
        effective.tagged = true;
    }
    if pdf_ua {
        effective.display_header_footer = false;
    }
    effective
}

fn pdf_date_now() -> String {
    chrono::Utc::now().format("D:%Y%m%d%H%M%SZ").to_string()
}

fn xmp_date_now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn document_title(metadata: &PdfMetadata) -> &str {
    metadata.title.as_deref().unwrap_or("Isis Report")
}

fn pdf_file_id(metadata: &PdfMetadata, date: &str) -> Object {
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

fn validate_attachments(attachments: &[PdfAttachment], pdf_a: Option<PdfAConformance>) -> Result<(), PdfError> {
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

fn validate_encryption(encryption: &PdfEncryption, pdf_a: Option<PdfAConformance>) -> Result<(), PdfError> {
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

fn to_lopdf_permissions(permissions: PdfPermissions) -> LopdfPermissions {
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

fn apply_encryption(document: &mut Document, encryption: &PdfEncryption) -> Result<(), PdfError> {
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

fn build_attachment_objects(document: &mut Document, attachments: &[PdfAttachment]) -> (Vec<Object>, Vec<Object>) {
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

fn xmp_metadata(metadata: &PdfMetadata, pdf_ua: bool, pdf_ua2: bool, pdf_a: Option<PdfAConformance>) -> String {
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
    let pdfa_ua_extension = if (pdf_ua || pdf_ua2) && pdf_a.is_some() {
        "<pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType=\"Resource\">\
         <pdfaSchema:schema>PDF/UA Universal Accessibility Schema</pdfaSchema:schema>\
         <pdfaSchema:namespaceURI>http://www.aiim.org/pdfua/ns/id/</pdfaSchema:namespaceURI>\
         <pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>\
         <pdfaSchema:property><rdf:Seq><rdf:li rdf:parseType=\"Resource\">\
         <pdfaProperty:name>part</pdfaProperty:name>\
         <pdfaProperty:valueType>Integer</pdfaProperty:valueType>\
         <pdfaProperty:category>internal</pdfaProperty:category>\
         <pdfaProperty:description>Part of ISO 14289 standard</pdfaProperty:description>\
         </rdf:li></rdf:Seq></pdfaSchema:property>\
         </rdf:li></rdf:Bag></pdfaExtension:schemas>"
    } else {
        ""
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
         xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">{description}{pdfa_ua_extension}</rdf:Description>\n\
         </rdf:RDF>\n\
         </x:xmpmeta>\n\
         <?xpacket end=\"w\"?>"
    )
}

fn existing_dictionary(document: &Document, catalog: &lopdf::Dictionary, key: &[u8]) -> lopdf::Dictionary {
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

fn wrap_untagged_operations(operations: Vec<Operation>) -> Vec<Operation> {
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

fn mark_untagged_content_as_artifacts(document: &mut Document) -> Result<(), PdfError> {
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

fn pdf_text_string(value: &str) -> Object {
    if value.is_ascii() {
        return Object::string_literal(value);
    }
    let mut bytes = vec![0xFE, 0xFF];
    for unit in value.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, lopdf::StringFormat::Literal)
}

fn apply_link_contents(document: &mut Document, toc_titles: &BTreeMap<String, String>) {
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

const MAX_STRUCTURE_DEPTH: usize = 256;

fn object_number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(value) => Some(*value as f64),
        Object::Real(value) => Some(f64::from(*value)),
        _ => None,
    }
}

fn structure_k(document: &Document, id: ObjectId) -> Vec<Object> {
    match document.get_dictionary(id).ok().and_then(|dictionary| dictionary.get(b"K").ok()) {
        Some(Object::Array(items)) => items.clone(),
        Some(item) => vec![item.clone()],
        None => Vec::new(),
    }
}

fn set_structure_k(document: &mut Document, id: ObjectId, items: Vec<Object>) -> Result<(), PdfError> {
    let dictionary = document
        .get_dictionary_mut(id)
        .map_err(|error| PdfError::Message(format!("Cannot edit a structure element: {error}")))?;
    match items.len() {
        1 => dictionary.set("K", items.into_iter().next().unwrap()),
        _ => dictionary.set("K", Object::Array(items)),
    }
    Ok(())
}

fn structure_kind(document: &Document, id: ObjectId) -> Option<Vec<u8>> {
    document
        .get_dictionary(id)
        .ok()
        .and_then(|dictionary| dictionary.get(b"S").ok())
        .and_then(|object| object.as_name().ok())
        .map(<[u8]>::to_vec)
}

fn is_content_item(object: &Object) -> bool {
    match object {
        Object::Integer(_) => true,
        Object::Dictionary(dictionary) => {
            dictionary.get(b"MCID").is_ok() || dictionary.get(b"Type").and_then(Object::as_name).ok() == Some(b"MCR")
        }
        _ => false,
    }
}

fn new_structure_element(document: &mut Document, kind: &[u8], parent: ObjectId, kid: Object) -> ObjectId {
    document.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => Object::Name(kind.to_vec()),
        "P" => Object::Reference(parent),
        "K" => kid,
    })
}

fn first_structure_child(document: &Document, id: ObjectId) -> Option<ObjectId> {
    structure_k(document, id).iter().find_map(|item| item.as_reference().ok())
}

fn flatten_non_struct(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) -> Result<(), PdfError> {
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

fn repair_content_items(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) -> Result<(), PdfError> {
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

fn collect_table_rows(document: &Document, id: ObjectId, rows: &mut Vec<ObjectId>, depth: usize) {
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

fn table_cells(document: &Document, row: ObjectId) -> Vec<ObjectId> {
    structure_k(document, row)
        .into_iter()
        .filter_map(|item| item.as_reference().ok())
        .filter(|id| matches!(structure_kind(document, *id).as_deref(), Some(b"TD" | b"TH")))
        .collect()
}

fn pad_table_rows(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) -> Result<(), PdfError> {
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

fn fix_parent_entries(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) {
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

/// Structure element references and text positions for destination rewriting.
struct DestinationMap {
    page_first: HashMap<ObjectId, ObjectId>,
    mcid_elements: HashMap<(ObjectId, i64), ObjectId>,
    mcid_positions: HashMap<(ObjectId, i64), f64>,
    fallback: ObjectId,
}

fn collect_destination_map(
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

fn page_text_positions(document: &Document, page: ObjectId) -> Vec<(i64, f64)> {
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

fn lookup_name_tree(document: &Document, node: &lopdf::Dictionary, name: &[u8], depth: usize) -> Option<Object> {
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

fn named_destination(document: &Document, name: &[u8]) -> Option<Object> {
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

fn destination_array(document: &Document, destination: &Object) -> Option<Vec<Object>> {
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

fn destination_y(array: &[Object]) -> Option<f64> {
    let kind = array.get(1)?.as_name().ok()?;
    match kind {
        b"XYZ" => array.get(3).and_then(object_number),
        b"FitH" | b"FitBH" => array.get(2).and_then(object_number),
        _ => None,
    }
}

fn structure_destination(document: &Document, destination: &Object, map: &DestinationMap) -> Option<Object> {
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

fn apply_structure_destinations(document: &mut Document) -> Result<(), PdfError> {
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

fn collect_outline_items(document: &Document, node: ObjectId, items: &mut Vec<ObjectId>, visited: &mut HashSet<ObjectId>, depth: usize) {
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

/// Reject transparency and JPEG 2000 constructs that PDF/A-1 forbids.
///
/// Chromium keeps CSS opacity (for example the watermark) as an ExtGState
/// alpha, a soft mask or a transparency group, and PDF/A-1 is PDF 1.4 without
/// transparency. Failing here is better than writing a file that veraPDF will
/// reject.
fn validate_pdf_a1_features(document: &Document) -> Result<(), PdfError> {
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

fn add_cid_sets(document: &mut Document) -> Result<(), PdfError> {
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

fn width_cids(widths: &Object) -> HashSet<u16> {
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

fn cid_set_bytes(cids: &HashSet<u16>) -> Vec<u8> {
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

fn ensure_figure_alt(document: &mut Document, id: ObjectId, visited: &mut HashSet<ObjectId>, depth: usize) {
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
fn prepare_pdf_ua2(document: &mut Document) -> Result<(), PdfError> {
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

#[cfg(test)]
fn apply_pdf_metadata(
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
fn apply_pdf_metadata_with_toc(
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
fn apply_pdf_metadata_with_toc_ua2(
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

async fn render_with_browser(
    browser: &Browser,
    html: &str,
    options: &PdfOptions,
    allowed_hosts: Option<&[String]>,
) -> Result<Vec<u8>, PdfError> {
    let trace = match options.debug_dir.as_deref() {
        Some(directory) => Some(DebugTrace::start(browser, directory, html).await?),
        None => None,
    };
    let result = render_page(browser, html, options, allowed_hosts).await;
    if let Some(trace) = trace {
        if result.is_ok() {
            if let Err(error) = trace.finish(browser).await {
                log::warn!("Cannot finish the PDF debug trace: {error}");
            }
        } else {
            trace.abort(browser).await;
            if let Some(directory) = options.debug_dir.as_deref() {
                cleanup_debug_artifacts(directory);
            }
        }
    }
    result
}

async fn render_page(browser: &Browser, html: &str, options: &PdfOptions, allowed_hosts: Option<&[String]>) -> Result<Vec<u8>, PdfError> {
    let page = browser
        .new_page("about:blank")
        .await
        .map_err(|error| PdfError::Message(format!("Cannot open a Chromium page: {error}")))?;
    let operations = async {
        let guard_task = configure_page(&page, allowed_hosts).await?;
        page.set_content(html)
            .await
            .map_err(|error| PdfError::Message(format!("Cannot load the report HTML: {error}")))?;
        if let Some(debug_dir) = &options.debug_dir {
            write_debug_png(
                debug_dir,
                &page
                    .screenshot(
                        ScreenshotParams::builder()
                            .format(CaptureScreenshotFormat::Png)
                            .full_page(true)
                            .build(),
                    )
                    .await
                    .map_err(|error| PdfError::Message(format!("Cannot capture the debug PNG: {error}")))?,
            )?;
        }
        let params = print_params(options);
        let result = page
            .pdf(params)
            .await
            .map_err(|error| PdfError::Message(format!("Chromium printToPDF failed: {error}")));
        guard_task.abort();
        result
    };
    let result = match options.timeout_ms {
        Some(timeout_ms) => tokio::time::timeout(Duration::from_millis(timeout_ms), operations)
            .await
            .map_err(|_| PdfError::Message(format!("PDF generation timed out after {timeout_ms} ms")))?,
        None => operations.await,
    };
    let _ = page.close().await;
    result
}

async fn configure_page(page: &Page, allowed_hosts: Option<&[String]>) -> Result<tokio::task::JoinHandle<()>, PdfError> {
    page.execute(SetScriptExecutionDisabledParams::new(true))
        .await
        .map_err(|error| PdfError::Message(format!("Cannot disable JavaScript: {error}")))?;
    page.execute(SetBypassServiceWorkerParams::new(true))
        .await
        .map_err(|error| PdfError::Message(format!("Cannot bypass service workers: {error}")))?;
    // Fetch does not see WebSockets; block those outright.
    page.execute(
        SetBlockedUrLsParams::builder()
            .url_patterns([BlockPattern::new("ws://*", true), BlockPattern::new("wss://*", true)])
            .build(),
    )
    .await
    .map_err(|error| PdfError::Message(format!("Cannot block WebSockets: {error}")))?;

    let mut intercept = page
        .event_listener::<EventRequestPaused>()
        .await
        .map_err(|error| PdfError::Message(format!("Cannot listen for network requests: {error}")))?;
    let guard_page = page.clone();
    let allowed = allowed_hosts.map(ToOwned::to_owned);
    let guard = tokio::spawn(async move {
        while let Some(event) = intercept.next().await {
            let url = event.request.url.clone();
            if is_host_allowed(&url, allowed.as_deref()) {
                let _ = guard_page.execute(ContinueRequestParams::new(event.request_id.clone())).await;
            } else {
                let host = url::Url::parse(&url)
                    .ok()
                    .and_then(|url| url.host_str().map(ToOwned::to_owned))
                    .unwrap_or_else(|| "?".to_string());
                log::warn!(
                    "Blocked outbound request to {} (not in allowed_hosts).",
                    crate::logging::log_value(&host)
                );
                if let Ok(params) = FailRequestParams::builder()
                    .request_id(event.request_id.clone())
                    .error_reason(ErrorReason::BlockedByClient)
                    .build()
                {
                    let _ = guard_page.execute(params).await;
                }
            }
        }
    });
    page.execute(
        FetchEnableParams::builder()
            .patterns([RequestPattern::builder().url_pattern("*").build()])
            .build(),
    )
    .await
    .map_err(|error| PdfError::Message(format!("Cannot enable network interception: {error}")))?;
    Ok(guard)
}

fn print_params(options: &PdfOptions) -> PrintToPdfParams {
    let mut builder = PrintToPdfParams::builder()
        .landscape(options.landscape)
        .display_header_footer(options.display_header_footer)
        .print_background(options.print_background)
        .prefer_css_page_size(options.prefer_css_page_size)
        .generate_tagged_pdf(options.tagged || options.outline)
        .generate_document_outline(options.outline);
    if let Some(scale) = options.scale {
        builder = builder.scale(scale);
    }
    if let Some(page_ranges) = &options.page_ranges {
        builder = builder.page_ranges(page_ranges.clone());
    }
    let size = match (&options.width, &options.height) {
        (Some(width), Some(height)) => match (css_inches(width), css_inches(height)) {
            (Some(width), Some(height)) => Some((width, height)),
            _ => None,
        },
        _ => options.format.inches(),
    };
    if let Some((width, height)) = size {
        builder = builder.paper_width(width).paper_height(height);
    }
    if let Some(header) = &options.header_template {
        builder = builder.header_template(header.clone());
    }
    if let Some(footer) = &options.footer_template {
        builder = builder.footer_template(footer.clone());
    } else if options.display_header_footer {
        builder = builder.footer_template(default_footer(None, "pt-BR"));
    }
    builder = builder
        .margin_top(margin_inches(&options.margin.top).unwrap_or(0.15))
        .margin_bottom(margin_inches(&options.margin.bottom).unwrap_or(0.4))
        .margin_left(margin_inches(&options.margin.left).unwrap_or(0.15))
        .margin_right(margin_inches(&options.margin.right).unwrap_or(0.15));
    builder.build()
}

/// Validate and normalize an outbound host allow-list (bare hostnames only).
pub fn validate_allowed_hosts(hosts: &[String]) -> Result<Vec<String>, PdfError> {
    let mut cleaned = Vec::with_capacity(hosts.len());
    for entry in hosts {
        let host = entry.trim().to_lowercase();
        let host = host.trim_end_matches('.');
        if host.is_empty()
            || host.starts_with('.')
            || host.contains('*')
            || host.contains('/')
            || host.contains(':')
            || host.contains('@')
            || host.contains('?')
            || host.contains('#')
            || host.chars().any(char::is_whitespace)
        {
            return Err(PdfError::Message(format!(
                "Invalid allowed_hosts entry (bare hostname, no scheme/port/path/wildcard): {entry:?}"
            )));
        }
        cleaned.push(host.to_string());
    }
    Ok(cleaned)
}

/// Pure network policy predicate: only http(s) is gated; other schemes pass.
pub fn is_host_allowed(url: &str, allowed_hosts: Option<&[String]>) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return true;
    }
    let Some(allowed_hosts) = allowed_hosts else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.to_lowercase();
    let host = host.trim_end_matches('.');
    !host.is_empty()
        && allowed_hosts
            .iter()
            .any(|allowed| allowed.trim().trim_end_matches('.').eq_ignore_ascii_case(host))
}

fn cleanup_debug_artifacts(directory: &Path) {
    for name in ["report.html", "report.png", "trace.json"] {
        let _ = std::fs::remove_file(directory.join(name));
    }
}

fn write_debug_html(directory: &std::path::Path, html: &str) -> Result<(), PdfError> {
    std::fs::create_dir_all(directory).map_err(|error| PdfError::Message(format!("Cannot create the debug directory: {error}")))?;
    if html.len() as u64 > DEBUG_MAX_BYTES {
        return Err(PdfError::Message(format!(
            "PDF debug HTML artifact exceeds {DEBUG_MAX_BYTES} bytes"
        )));
    }
    std::fs::write(directory.join("report.html"), html).map_err(|error| PdfError::Message(format!("Cannot write the debug HTML: {error}")))
}

fn write_debug_png(directory: &std::path::Path, png: &[u8]) -> Result<(), PdfError> {
    if png.len() as u64 > DEBUG_MAX_BYTES {
        return Err(PdfError::Message(format!("PDF debug PNG artifact exceeds {DEBUG_MAX_BYTES} bytes")));
    }
    std::fs::write(directory.join("report.png"), png).map_err(|error| PdfError::Message(format!("Cannot write the debug PNG: {error}")))
}

fn write_debug_trace(directory: &std::path::Path, trace: &[u8]) -> Result<(), PdfError> {
    if trace.len() as u64 > DEBUG_MAX_BYTES {
        return Err(PdfError::Message(format!(
            "PDF debug trace artifact exceeds {DEBUG_MAX_BYTES} bytes"
        )));
    }
    std::fs::write(directory.join("trace.json"), trace).map_err(|error| PdfError::Message(format!("Cannot write the debug trace: {error}")))
}

async fn render_weasyprint(html: &str, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    #[cfg(not(feature = "weasyprint-cli"))]
    {
        let _ = (html, options);
        Err(PdfError::Message(
            "WeasyPrint backend requires the 'weasyprint-cli' feature and a weasyprint binary".to_string(),
        ))
    }
    #[cfg(feature = "weasyprint-cli")]
    {
        if html.to_lowercase().contains("dir=\"rtl\"") || html.to_lowercase().contains("dir='rtl'") {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support right-to-left documents (meta.direction='rtl'); use the Chromium backend".to_string(),
            ));
        }
        if options.allowed_hosts.as_ref().is_some_and(|hosts| !hosts.is_empty()) {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support allowed_hosts; external resources are blocked".to_string(),
            ));
        }
        if options.debug_dir.is_some() {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support debug_dir (Playwright-specific artifacts)".to_string(),
            ));
        }
        if options.page_ranges.is_some() || options.scale.is_some() || options.timeout_ms.is_some() {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support page_ranges, scale or timeout".to_string(),
            ));
        }
        if options.header_template.is_some() || options.footer_template.is_some() {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support header_template/footer_template".to_string(),
            ));
        }
        if options.display_header_footer {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support Playwright header/footer templates".to_string(),
            ));
        }
        if html.contains("http://") || html.contains("https://") {
            return Err(PdfError::Message(
                "WeasyPrint backend blocks external resources; use data URIs".to_string(),
            ));
        }
        let directory = TempWorkspace::new()?;
        let html_path = directory.path().join("report.html");
        let pdf_path = directory.path().join("report.pdf");
        std::fs::write(&html_path, html).map_err(|error| PdfError::Message(format!("Cannot write the temporary HTML: {error}")))?;
        let (width, height) = match (&options.width, &options.height) {
            (Some(width), Some(height)) => (width.clone(), height.clone()),
            _ => match &options.format {
                PageFormat::Custom { width, height } => (width.clone(), height.clone()),
                other => {
                    let (width, height) = other.inches().unwrap_or((8.27, 11.69));
                    (format!("{width}in"), format!("{height}in"))
                }
            },
        };
        let orientation = if options.landscape { " landscape" } else { "" };
        let margin = format!(
            "{} {} {} {}",
            options.margin.top, options.margin.right, options.margin.bottom, options.margin.left
        );
        let css = format!("@page {{ size: {width} {height}{orientation}; margin: {margin}; }}");
        let css_path = directory.path().join("page.css");
        std::fs::write(&css_path, css).map_err(|error| PdfError::Message(format!("Cannot write the temporary CSS: {error}")))?;
        let status = tokio::process::Command::new("weasyprint")
            .arg("-s")
            .arg(&css_path)
            .arg(&html_path)
            .arg(&pdf_path)
            .status()
            .await
            .map_err(|error| PdfError::Message(format!("Cannot run weasyprint: {error}")))?;
        if !status.success() {
            return Err(PdfError::Message(format!("weasyprint exited with status {status}")));
        }
        std::fs::read(&pdf_path).map_err(|error| PdfError::Message(format!("Cannot read the WeasyPrint PDF: {error}")))
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;

    #[test]
    fn option_builders_apply_values() {
        let margins = Margins::default()
            .with_top("1in")
            .with_bottom("2in")
            .with_left("3in")
            .with_right("4in");
        assert_eq!(margins.top, "1in");
        assert_eq!(margins.bottom, "2in");
        assert_eq!(margins.left, "3in");
        assert_eq!(margins.right, "4in");

        let all = Margins::all("5mm");
        assert_eq!(all.top, "5mm");
        assert_eq!(all.bottom, "5mm");
        assert_eq!(all.left, "5mm");
        assert_eq!(all.right, "5mm");

        let options = PdfOptions::default()
            .with_backend(PdfBackend::Chromium)
            .with_format(PageFormat::Letter)
            .with_landscape(true)
            .with_display_header_footer(false)
            .with_header_template("<header></header>")
            .with_footer_template("<footer></footer>")
            .with_margin(all)
            .with_print_background(false)
            .with_scale(0.8)
            .with_page_ranges("1-3")
            .with_size("8.5in", "11in")
            .with_timeout_ms(1234)
            .with_outline(true)
            .with_tagged(true)
            .with_prefer_css_page_size(true)
            .with_allowed_hosts(["example.com", "cdn.example.com"])
            .with_debug_dir("target/pdf-debug");
        assert_eq!(options.backend, PdfBackend::Chromium);
        assert_eq!(options.format, PageFormat::Letter);
        assert!(options.landscape);
        assert!(!options.display_header_footer);
        assert_eq!(options.header_template.as_deref(), Some("<header></header>"));
        assert_eq!(options.footer_template.as_deref(), Some("<footer></footer>"));
        assert_eq!(options.margin.top, "5mm");
        assert!(!options.print_background);
        assert_eq!(options.scale, Some(0.8));
        assert_eq!(options.page_ranges.as_deref(), Some("1-3"));
        assert_eq!(options.width.as_deref(), Some("8.5in"));
        assert_eq!(options.height.as_deref(), Some("11in"));
        assert_eq!(options.timeout_ms, Some(1234));
        assert!(options.outline);
        assert!(options.tagged);
        assert!(options.prefer_css_page_size);
        assert_eq!(
            options.allowed_hosts.as_deref(),
            Some(["example.com".to_string(), "cdn.example.com".to_string()].as_slice())
        );
        assert_eq!(options.debug_dir.as_deref(), Some(std::path::Path::new("target/pdf-debug")));
    }

    struct PoolCleanup;

    impl Drop for PoolCleanup {
        fn drop(&mut self) {
            shutdown_pdf_pool();
        }
    }

    struct EnvGuard {
        key: &'static str,
        previous: Option<std::ffi::OsString>,
    }

    impl EnvGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let previous = std::env::var_os(key);
            std::env::set_var(key, value);
            Self { key, previous }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }

    fn profile_dirs_for_current_process() -> Vec<PathBuf> {
        let prefix = format!("isis-report-chromium-{}-", std::process::id());
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(&prefix))
            })
            .collect()
    }

    fn page_size(bytes: &[u8]) -> (f32, f32) {
        let document = lopdf::Document::load_mem(bytes).unwrap();
        let page_id = *document.get_pages().values().next().unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let media_box = page.get(b"MediaBox").unwrap().as_array().unwrap();
        (media_box[2].as_float().unwrap(), media_box[3].as_float().unwrap())
    }

    #[test]
    fn css_lengths() {
        assert!((css_inches(".15in").unwrap() - 0.15).abs() < 1e-9);
        assert!((css_inches("1cm").unwrap() - 1.0 / 2.54).abs() < 1e-9);
        assert!((css_inches("96px").unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(css_inches("2em"), None);
        assert_eq!(css_inches(""), None);
    }

    #[test]
    fn default_footer_is_localized() {
        assert!(default_footer(Some("2024-01-01 10:00"), "pt-BR").contains("Impresso em"));
        assert!(default_footer(Some("2024-01-01 10:00"), "en-US").contains("Printed on"));
        assert!(default_footer(None, "en-US").contains("pageNumber"));
    }

    #[test]
    fn page_formats_parse() {
        assert_eq!("A4".parse::<PageFormat>().unwrap(), PageFormat::A4);
        assert_eq!("letter".parse::<PageFormat>().unwrap(), PageFormat::Letter);
        assert!("A9".parse::<PageFormat>().is_err());
    }

    #[test]
    fn validates_options() {
        let mut options = PdfOptions {
            width: Some("8.5in".to_string()),
            ..PdfOptions::default()
        };
        assert!(options.validate().is_err());
        options.height = Some("11in".to_string());
        assert!(options.validate().is_ok());
        options.scale = Some(3.0);
        assert!(options.validate().is_err());
        options.scale = Some(1.0);
        options.page_ranges = Some(" ".to_string());
        assert!(options.validate().is_err());
        options.page_ranges = None;
        options.margin.top = "-1in".to_string();
        assert!(options.validate().is_err());
    }

    #[test]
    fn page_formats_and_css_lengths() {
        let cases = [
            (PageFormat::A0, (33.11, 46.81)),
            (PageFormat::A1, (23.39, 33.11)),
            (PageFormat::A2, (16.54, 23.39)),
            (PageFormat::A3, (11.69, 16.54)),
            (PageFormat::A4, (8.27, 11.69)),
            (PageFormat::A5, (5.83, 8.27)),
            (PageFormat::A6, (4.13, 5.83)),
            (PageFormat::Letter, (8.5, 11.0)),
            (PageFormat::Legal, (8.5, 14.0)),
            (PageFormat::Tabloid, (11.0, 17.0)),
            (PageFormat::Ledger, (17.0, 11.0)),
        ];
        for (format, expected) in cases {
            assert_eq!(format.inches(), Some(expected), "{format:?}");
        }
        assert_eq!(
            PageFormat::Custom {
                width: "1in".to_string(),
                height: "2in".to_string()
            }
            .inches(),
            Some((1.0, 2.0))
        );
        assert!(PageFormat::Custom {
            width: "bad".to_string(),
            height: "2in".to_string()
        }
        .inches()
        .is_none());

        assert!((css_inches("1in").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("2.54cm").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("25.4mm").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("72pt").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("6pc").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("96px").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("96").unwrap() - 1.0).abs() < 1e-9);
        assert!(css_inches("").is_none());
        assert!(css_inches("bad").is_none());
    }

    #[test]
    fn validates_custom_sizes_timeouts_scales_and_margins() {
        let mut options = PdfOptions {
            width: Some("8in".to_string()),
            ..PdfOptions::default()
        };
        assert!(options.validate().is_err());
        options.width = Some("bad".to_string());
        options.height = Some("11in".to_string());
        assert!(options.validate().is_err());
        options.width = None;
        options.height = None;
        options.format = PageFormat::Custom {
            width: "0in".to_string(),
            height: "1in".to_string(),
        };
        assert!(options.validate().is_err());
        options.format = PageFormat::Custom {
            width: "1in".to_string(),
            height: "2in".to_string(),
        };
        assert!(options.validate().is_ok());
        options.timeout_ms = Some(0);
        assert!(options.validate().is_err());
        options.timeout_ms = None;
        options.scale = Some(0.05);
        assert!(options.validate().is_err());
        options.scale = Some(1.0);
        options.margin.bottom = " ".to_string();
        assert!(options.validate().is_err());
        options.margin.bottom = "0in".to_string();
        options.debug_dir = Some(std::path::PathBuf::new());
        assert!(options.validate().is_err());
    }

    #[test]
    fn resolves_pdf_metadata_and_ua_defaults() {
        let meta = Meta::new()
            .with_title("T")
            .with_company("ACME")
            .with_subtitle("S")
            .with_author("A")
            .with_subject("Sub")
            .with_keywords("one,two")
            .with_locale("pt-BR");
        let profile = PdfProfile::default();
        assert!(!profile.pdf_ua);
        assert!(profile.metadata.is_none());
        let resolved = profile.resolved_metadata(&meta);
        assert_eq!(resolved.title.as_deref(), Some("T"));
        assert_eq!(resolved.author.as_deref(), Some("A"));
        assert_eq!(resolved.subject.as_deref(), Some("Sub"));
        assert_eq!(resolved.keywords.as_deref(), Some("one,two"));
        assert_eq!(resolved.language.as_deref(), Some("pt-BR"));

        let fallback = Meta::new().with_title("T").with_company("ACME").with_subtitle("S");
        let resolved = profile.resolved_metadata(&fallback);
        assert_eq!(resolved.author.as_deref(), Some("ACME"));
        assert_eq!(resolved.subject.as_deref(), Some("S"));

        let profile = PdfProfile {
            pdf_ua: true,
            pdf_ua2: false,
            pdf_a: None,
            attachments: Vec::new(),
            encryption: None,
            metadata: Some(PdfMetadata {
                title: Some("Override".to_string()),
                creator: Some("Custom".to_string()),
                language: Some("en-US".to_string()),
                ..PdfMetadata::default()
            }),
        };
        assert!(profile.pdf_ua);
        let resolved = profile.resolved_metadata(&meta);
        assert_eq!(resolved.title.as_deref(), Some("Override"));
        assert_eq!(resolved.author.as_deref(), Some("A"));
        assert_eq!(resolved.subject.as_deref(), Some("Sub"));
        assert_eq!(resolved.keywords.as_deref(), Some("one,two"));
        assert_eq!(resolved.creator.as_deref(), Some("Custom"));
        assert_eq!(resolved.language.as_deref(), Some("en-US"));
    }

    fn minimal_pdf() -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(200), Object::Integer(200)],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    fn pdf_with_fonts() -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(200), Object::Integer(200)],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );

        let embedded_file = document.add_object(Stream::new(dictionary! {}, vec![0u8; 8]));
        let embedded_descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "Embedded",
            "FontFile2" => Object::Reference(embedded_file),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "TrueType",
            "BaseFont" => "Embedded",
            "FontDescriptor" => Object::Reference(embedded_descriptor),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let type1_file = document.add_object(Stream::new(dictionary! {}, vec![2u8; 8]));
        let type1_descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "Type1Embedded",
            "FontFile" => Object::Reference(type1_file),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Type1Embedded",
            "FontDescriptor" => Object::Reference(type1_descriptor),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type3",
            "BaseFont" => "Type3Embedded",
        });

        let cid_file = document.add_object(Stream::new(dictionary! {}, vec![1u8; 8]));
        let cid_descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "CIDEmbedded",
            "FontFile3" => Object::Reference(cid_file),
        });
        let cid_font = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType2",
            "BaseFont" => "CIDEmbedded",
            "FontDescriptor" => Object::Reference(cid_descriptor),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "CIDEmbedded",
            "DescendantFonts" => vec![Object::Reference(cid_font)],
        });

        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn audits_embedded_fonts_and_missing_files() {
        let audit = audit_pdf_fonts(&pdf_with_fonts()).unwrap();
        assert_eq!(audit.fonts.len(), 5);
        let embedded = audit.fonts.iter().find(|font| font.name == "Embedded").unwrap();
        assert!(embedded.embedded);
        assert_eq!(embedded.font_file.as_deref(), Some("FontFile2"));
        let type1 = audit.fonts.iter().find(|font| font.name == "Type1Embedded").unwrap();
        assert!(type1.embedded);
        assert_eq!(type1.font_file.as_deref(), Some("FontFile"));
        let type3 = audit.fonts.iter().find(|font| font.name == "Type3Embedded").unwrap();
        assert!(type3.embedded);
        assert_eq!(type3.font_file, None);
        let standard = audit.fonts.iter().find(|font| font.name == "Helvetica").unwrap();
        assert!(!standard.embedded);
        assert_eq!(standard.font_file, None);
        let type0 = audit.fonts.iter().find(|font| font.subtype.as_deref() == Some("Type0")).unwrap();
        assert!(type0.embedded);
        assert_eq!(type0.font_file.as_deref(), Some("FontFile3"));
        assert_eq!(audit.missing_embeddings().count(), 1);
        assert!(!audit.all_embedded());

        assert!(audit_pdf_fonts(b"not a pdf").is_err());

        let mut document = Document::load_mem(&pdf_with_fonts()).unwrap();
        apply_encryption(&mut document, &PdfEncryption::new("user", "owner")).unwrap();
        let mut encrypted = Vec::new();
        document.save_to(&mut encrypted).unwrap();
        assert!(audit_pdf_fonts(&encrypted).is_err());
        assert!(audit_pdf_fonts_with_password(&encrypted, Some("wrong")).is_err());
        let encrypted_audit = audit_pdf_fonts_with_password(&encrypted, Some("user")).unwrap();
        assert_eq!(encrypted_audit.fonts.len(), 5);
        assert_eq!(encrypted_audit.missing_embeddings().count(), 1);
    }

    fn xmp_stream(document: &Document) -> String {
        let catalog = document.catalog().unwrap();
        let reference = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
        let stream = document.get_object(reference).unwrap().as_stream().unwrap();
        String::from_utf8(stream.content.clone()).unwrap()
    }

    #[test]
    fn pdf_metadata_builder_and_serde() {
        let metadata = PdfMetadata::new()
            .with_title("T")
            .with_author("A")
            .with_subject("S")
            .with_keywords("one,two")
            .with_creator("C")
            .with_language("pt-BR");
        assert!(!metadata.is_empty());
        assert!(PdfMetadata::default().is_empty());
        let json = serde_json::to_string(&metadata).unwrap();
        let parsed: PdfMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, metadata);
        let profile: PdfProfile = serde_json::from_str(r#"{"pdf_ua":true}"#).unwrap();
        assert!(profile.pdf_ua);
        assert!(profile.pdf_a.is_none());
        assert!(profile.metadata.is_none());
        assert_eq!(serde_json::to_string(&PdfAConformance::A1a).unwrap(), "\"1a\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A1b).unwrap(), "\"1b\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A2a).unwrap(), "\"2a\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A2b).unwrap(), "\"2b\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A2u).unwrap(), "\"2u\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A3a).unwrap(), "\"3a\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A3u).unwrap(), "\"3u\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A3b).unwrap(), "\"3b\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A4).unwrap(), "\"4\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A4e).unwrap(), "\"4e\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A4f).unwrap(), "\"4f\"");
        let profile: PdfProfile = serde_json::from_str(r#"{"pdf_a":"3b"}"#).unwrap();
        assert_eq!(profile.pdf_a, Some(PdfAConformance::A3b));
        let profile: PdfProfile = serde_json::from_str(r#"{"pdf_a":"4f"}"#).unwrap();
        assert_eq!(profile.pdf_a, Some(PdfAConformance::A4f));
        assert_eq!(PdfAConformance::A1b.part(), 1);
        assert_eq!(PdfAConformance::A1b.conformance(), "B");
        assert!(PdfAConformance::A1a.is_level_a());
        assert!(PdfAConformance::A2a.is_level_a());
        assert!(PdfAConformance::A3a.is_level_a());
        assert!(!PdfAConformance::A2b.is_level_a());
        assert!(!PdfAConformance::A2u.is_level_a());
        assert_eq!(PdfAConformance::A2u.conformance(), "U");
        assert_eq!(PdfAConformance::A3b.conformance(), "B");
        assert_eq!(PdfAConformance::A4.part(), 4);
        assert_eq!(PdfAConformance::A4.conformance(), "");
        assert_eq!(PdfAConformance::A4e.part(), 4);
        assert_eq!(PdfAConformance::A4e.conformance(), "E");
        assert_eq!(PdfAConformance::A4f.part(), 4);
        assert_eq!(PdfAConformance::A4f.conformance(), "F");
    }

    #[test]
    fn writes_pdf_info_xmp_and_ua_catalog_entries() {
        let metadata = PdfMetadata::new()
            .with_title("Q4 & <2026>")
            .with_author("ACME")
            .with_subject("Results")
            .with_keywords("finance, q4")
            .with_creator("isis-report-cli")
            .with_language("pt-BR");
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, true, true, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let catalog = document.catalog().unwrap();
        assert_eq!(catalog.get(b"Lang").unwrap().as_str().unwrap(), b"pt-BR");
        assert!(catalog
            .get(b"MarkInfo")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Marked")
            .unwrap()
            .as_bool()
            .unwrap());
        assert!(catalog
            .get(b"ViewerPreferences")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"DisplayDocTitle")
            .unwrap()
            .as_bool()
            .unwrap());

        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(xmp.contains("Q4 &amp; &lt;2026&gt;"));
        assert!(xmp.contains("<dc:language><rdf:Bag><rdf:li>pt-BR</rdf:li></rdf:Bag></dc:language>"));
        assert!(xmp.contains("<pdf:Producer>isis-report-lib "));

        let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Title").unwrap().as_str().unwrap()),
            "Q4 & <2026>"
        );
        assert_eq!(String::from_utf8_lossy(info.get(b"Author").unwrap().as_str().unwrap()), "ACME");
        assert_eq!(String::from_utf8_lossy(info.get(b"Subject").unwrap().as_str().unwrap()), "Results");
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Keywords").unwrap().as_str().unwrap()),
            "finance, q4"
        );
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Creator").unwrap().as_str().unwrap()),
            "isis-report-cli"
        );
        assert!(info.has(b"CreationDate"));
        assert!(info.has(b"ModDate"));
    }

    #[test]
    fn pdf_ua_marker_and_marked_flag_are_optional() {
        let metadata = PdfMetadata::new().with_title("T");
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let catalog = document.catalog().unwrap();
        assert!(!catalog.has(b"MarkInfo"));
        assert!(!xmp_stream(&document).contains("pdfuaid:part"));

        let source = minimal_pdf();
        let output = apply_pdf_metadata(source.clone(), &PdfMetadata::default(), false, false, None, &[]).unwrap();
        assert_eq!(output, source);

        let output = apply_pdf_metadata(source, &PdfMetadata::default(), true, true, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Title").unwrap().as_str().unwrap()),
            "Isis Report"
        );
        assert!(
            xmp_stream(&document).contains("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Isis Report</rdf:li></rdf:Alt></dc:title>")
        );
    }

    #[test]
    fn attachment_model_and_serde() {
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
            .with_description("Source data")
            .with_relationship(PdfAttachmentRelationship::Data);
        let json = serde_json::to_string(&attachment).unwrap();
        assert!(json.contains("\"data\":\""));
        let parsed: PdfAttachment = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, attachment);
        let profile: PdfProfile = serde_json::from_str(&format!(r#"{{"attachments":[{json}]}}"#)).unwrap();
        assert_eq!(profile.attachments, vec![attachment]);
    }

    #[test]
    fn attachment_relationships_and_batch_builder() {
        let variants = [
            (PdfAttachmentRelationship::Unspecified, "Unspecified"),
            (PdfAttachmentRelationship::Data, "Data"),
            (PdfAttachmentRelationship::Source, "Source"),
            (PdfAttachmentRelationship::Alternative, "Alternative"),
            (PdfAttachmentRelationship::Supplement, "Supplement"),
            (PdfAttachmentRelationship::EncryptedPayload, "EncryptedPayload"),
            (PdfAttachmentRelationship::FormData, "FormData"),
            (PdfAttachmentRelationship::Schema, "Schema"),
        ];
        for (relationship, expected) in variants {
            assert_eq!(relationship.pdf_name(), expected);
        }
        let profile = PdfProfile::new().with_attachments([
            PdfAttachment::new("a.txt", "text/plain", b"a".to_vec()),
            PdfAttachment::new("b.txt", "text/plain", b"b".to_vec()),
        ]);
        assert_eq!(profile.attachments.len(), 2);
    }

    #[test]
    fn font_helpers_cover_variants() {
        let mut document = Document::with_version("1.5");
        let stream_id = document.add_object(Stream::new(dictionary! {}, b"font".to_vec()));
        let descriptor_id = document.add_object(dictionary! {
            "FontFile2" => Object::Reference(stream_id),
        });
        let descriptor = dictionary! {
            "FontFile2" => Object::Reference(stream_id),
        };
        assert_eq!(font_file_key(&document, &descriptor).as_deref(), Some("FontFile2"));
        assert_eq!(font_file_key(&document, &dictionary! {}), None);
        assert!(resolves_to_stream(&document, &Object::Reference(stream_id)));
        assert!(resolves_to_stream(
            &document,
            &Object::Stream(Stream::new(dictionary! {}, Vec::new()))
        ));
        assert!(!resolves_to_stream(&document, &Object::Integer(1)));
        assert!(resolve_dictionary(&document, &Object::Dictionary(dictionary! { "A" => 1 })).is_some());
        assert!(resolve_dictionary(&document, &Object::Reference(descriptor_id)).is_some());
        assert!(resolve_dictionary(&document, &Object::Integer(1)).is_none());
        assert_eq!(
            font_name(&dictionary! { "BaseFont" => Object::string_literal("Name") }).as_deref(),
            Some("Name")
        );
        assert_eq!(font_name(&dictionary! { "BaseFont" => 1 }), None);
        assert_eq!(font_name(&dictionary! {}), None);
    }

    #[test]
    fn audits_type0_descendant_fonts() {
        let mut document = Document::with_version("1.5");
        let stream_id = document.add_object(Stream::new(dictionary! {}, b"font".to_vec()));
        let descriptor_id = document.add_object(dictionary! {
            "FontFile3" => Object::Reference(stream_id),
        });
        let descendant_id = document.add_object(dictionary! {
            "BaseFont" => Object::string_literal("Descendant"),
            "FontDescriptor" => Object::Reference(descriptor_id),
        });
        let font = dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "DescendantFonts" => vec![Object::Reference(descendant_id)],
        };
        let (name, file) = audit_type0_font(&document, &font);
        assert_eq!(name, "Descendant");
        assert_eq!(file.as_deref(), Some("FontFile3"));

        let parent_descriptor_id = document.add_object(dictionary! {
            "FontFile" => Object::Reference(stream_id),
        });
        let font = dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => Object::Name(b"Parent".to_vec()),
            "FontDescriptor" => Object::Reference(parent_descriptor_id),
            "DescendantFonts" => vec![Object::Integer(1)],
        };
        let (name, file) = audit_type0_font(&document, &font);
        assert_eq!(name, "Parent");
        assert_eq!(file.as_deref(), Some("FontFile"));
    }

    #[cfg(feature = "weasyprint-cli")]
    #[test]
    #[ignore = "installs a fake weasyprint executable and runs the external shim"]
    fn weasyprint_backend_runs_the_external_command() {
        // The fake executable is a shell script, so the test only runs on Unix;
        // it is compiled everywhere to keep the test counts stable.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            // The test changes the process PATH, so it only runs on request.
            if std::env::var_os("ISIS_REPORT_WEASYPRINT_TEST").is_none() {
                return;
            }
            let directory = tempfile::tempdir().unwrap();
            let script = directory.path().join("weasyprint");
            std::fs::write(&script, "#!/bin/sh\nout=\"$4\"\nprintf '%%PDF-1.4\\n%%%%EOF\\n' > \"$out\"\n").unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let previous = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![directory.path().to_path_buf()];
            paths.extend(std::env::split_paths(&previous));
            std::env::set_var("PATH", std::env::join_paths(paths).unwrap());

            let options = PdfOptions {
                backend: PdfBackend::ExternalWeasyPrint,
                display_header_footer: false,
                ..PdfOptions::default()
            };
            let result = futures::executor::block_on(render_weasyprint("<html><body><p>Hi</p></body></html>", &options));
            std::env::set_var("PATH", previous);
            let pdf = result.unwrap();
            assert!(pdf.starts_with(b"%PDF-"), "{pdf:?}");
        }
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn debug_dir_rejects_an_empty_path() {
        let options = PdfOptions {
            debug_dir: Some(PathBuf::new()),
            ..PdfOptions::default()
        };
        let error = futures::executor::block_on(render_html_to_pdf("<html></html>", &options)).unwrap_err();
        assert!(error.to_string().contains("non-empty"), "{error}");
    }

    #[test]
    fn print_params_cover_overrides_and_invalid_sizes() {
        let options = PdfOptions {
            page_ranges: Some("1-2".to_string()),
            scale: Some(1.5),
            header_template: Some("<span>H</span>".to_string()),
            footer_template: Some("<span>F</span>".to_string()),
            ..PdfOptions::default()
        };
        let _ = print_params(&options);
        let options = PdfOptions {
            width: Some("bad".to_string()),
            height: Some("2in".to_string()),
            ..PdfOptions::default()
        };
        let _ = print_params(&options);
    }

    #[test]
    fn catalog_dictionary_fallbacks() {
        let document = Document::load_mem(&minimal_pdf()).unwrap();
        let mut catalog = document.catalog().unwrap().clone();
        catalog.set("Bad", Object::Integer(1));
        assert!(existing_dictionary(&document, &catalog, b"Bad").is_empty());
        assert!(existing_dictionary(&document, &catalog, b"Missing").is_empty());
    }

    #[test]
    fn pool_worker_count_falls_back_for_invalid_env() {
        let _guard = EnvGuard::set("ISIS_REPORT_PDF_WORKERS", "0");
        assert!(pool_worker_count() >= 1);
    }

    #[test]
    fn attachment_structure_for_pdfa3_and_plain_pdf() {
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
            .with_description("Source data")
            .with_relationship(PdfAttachmentRelationship::Data);
        for pdf_a in [None, Some(PdfAConformance::A3b)] {
            let output = apply_pdf_metadata(
                minimal_pdf(),
                &PdfMetadata::new().with_title("T"),
                false,
                false,
                pdf_a,
                std::slice::from_ref(&attachment),
            )
            .unwrap();
            let document = Document::load_mem(&output).unwrap();
            let catalog = document.catalog().unwrap();
            let names = catalog.get(b"Names").unwrap().as_dict().unwrap();
            let embedded = names.get(b"EmbeddedFiles").unwrap().as_dict().unwrap();
            let entries = embedded.get(b"Names").unwrap().as_array().unwrap();
            assert_eq!(entries.len(), 2);
            assert_eq!(String::from_utf8_lossy(entries[0].as_str().unwrap()), "data.csv");
            let filespec_id = entries[1].as_reference().unwrap();
            let filespec = document.get_object(filespec_id).unwrap().as_dict().unwrap();
            assert_eq!(String::from_utf8_lossy(filespec.get(b"F").unwrap().as_str().unwrap()), "data.csv");
            assert_eq!(String::from_utf8_lossy(filespec.get(b"UF").unwrap().as_str().unwrap()), "data.csv");
            assert_eq!(filespec.get(b"AFRelationship").unwrap().as_name().unwrap(), b"Data");
            assert_eq!(
                String::from_utf8_lossy(filespec.get(b"Desc").unwrap().as_str().unwrap()),
                "Source data"
            );
            let ef = filespec.get(b"EF").unwrap().as_dict().unwrap();
            let stream_id = ef.get(b"F").unwrap().as_reference().unwrap();
            let stream = document.get_object(stream_id).unwrap().as_stream().unwrap();
            assert_eq!(stream.content, b"a,b\n1,2\n");
            assert_eq!(stream.dict.get(b"Type").unwrap().as_name().unwrap(), b"EmbeddedFile");
            assert_eq!(stream.dict.get(b"Subtype").unwrap().as_name().unwrap(), b"text/csv");
            let associated = catalog.get(b"AF").unwrap().as_array().unwrap();
            assert_eq!(associated, &vec![Object::Reference(filespec_id)]);
            let xmp = xmp_stream(&document);
            if pdf_a.is_some() {
                assert!(xmp.contains("<pdfaid:part>3</pdfaid:part>"));
            } else {
                assert!(!xmp.contains("pdfaid:part"));
            }
        }
    }

    #[test]
    fn attachment_reader_round_trips_writer_output() {
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
            .with_description("Source data")
            .with_relationship(PdfAttachmentRelationship::Data);
        let output = apply_pdf_metadata(
            minimal_pdf(),
            &PdfMetadata::new().with_title("T"),
            false,
            false,
            Some(PdfAConformance::A3b),
            &[attachment],
        )
        .unwrap();
        let listed = crate::list_pdf_attachments(&output).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "data.csv");
        assert_eq!(listed[0].mime_type, "text/csv");
        assert_eq!(listed[0].size, 8);
        assert_eq!(listed[0].description.as_deref(), Some("Source data"));
        assert_eq!(listed[0].relationship, PdfAttachmentRelationship::Data);
        assert_eq!(crate::extract_pdf_attachment(&output, "data.csv").unwrap(), b"a,b\n1,2\n");
    }

    #[tokio::test]
    async fn pdfa2_rejects_attachments() {
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let error = render_html_to_pdf_with_metadata_and_attachments(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            false,
            Some(PdfAConformance::A2b),
            &[attachment],
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("does not allow embedded files"), "{error}");
    }

    #[test]
    fn pdf_ua_forces_tagging_and_disables_header_footer() {
        let options = PdfOptions::default();
        assert!(options.display_header_footer);
        assert!(!options.tagged);
        let effective = effective_pdf_options(&options, true, false);
        assert!(effective.tagged);
        assert!(!effective.display_header_footer);
        let plain = effective_pdf_options(&options, false, false);
        assert!(plain.display_header_footer);
        assert!(!plain.tagged);
    }

    #[test]
    fn marks_untagged_page_content_as_artifacts() {
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let content_id = document.add_object(Stream::new(dictionary! {}, b"q 1 1 1 rg 0 0 10 10 re f Q".to_vec()));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Contents" => content_id,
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

        mark_untagged_content_as_artifacts(&mut document).unwrap();
        let first = document.get_page_content(page_id);
        let text = String::from_utf8_lossy(&first);
        assert!(text.contains("/Artifact BMC"), "{text}");
        assert!(text.trim_end().ends_with("EMC"), "{text}");

        mark_untagged_content_as_artifacts(&mut document).unwrap();
        assert_eq!(document.get_page_content(page_id), first);
    }

    #[test]
    fn link_annotations_receive_real_contents() {
        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        let page_id = *document.get_pages().values().next().unwrap();
        let rect = || vec![Object::Integer(0), Object::Integer(0), Object::Integer(10), Object::Integer(10)];
        let named_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"section-1".to_vec()),
        });
        let string_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::string_literal("section-2"),
        });
        let unicode_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"section-3".to_vec()),
        });
        let uri_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "A" => Object::Dictionary(dictionary! {
                "S" => "URI",
                "URI" => Object::string_literal("https://example.com/report"),
            }),
        });
        let unmatched_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"missing".to_vec()),
        });
        let existing_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"section-1".to_vec()),
            "Contents" => Object::string_literal("Keep"),
        });
        let page = document.get_object_mut(page_id).unwrap().as_dict_mut().unwrap();
        page.set(
            "Annots",
            Object::Array(vec![
                Object::Reference(named_id),
                Object::Reference(string_id),
                Object::Reference(unicode_id),
                Object::Reference(uri_id),
                Object::Reference(unmatched_id),
                Object::Reference(existing_id),
            ]),
        );

        let titles = BTreeMap::from([
            ("section-1".to_string(), "Intro".to_string()),
            ("section-2".to_string(), "Methods".to_string()),
            ("section-3".to_string(), "Introdução".to_string()),
        ]);
        apply_link_contents(&mut document, &titles);

        let contents = |id| {
            document
                .get_dictionary(id)
                .unwrap()
                .get(b"Contents")
                .unwrap()
                .as_str()
                .unwrap()
                .to_vec()
        };
        assert_eq!(contents(named_id), b"Intro");
        assert_eq!(contents(string_id), b"Methods");
        let unicode = contents(unicode_id);
        assert_eq!(&unicode[..2], &[0xFE, 0xFF]);
        let units: Vec<u16> = unicode[2..]
            .chunks(2)
            .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "Introdução");
        assert_eq!(contents(uri_id), b"https://example.com/report");
        assert!(document.get_dictionary(unmatched_id).unwrap().get(b"Contents").is_err());
        assert_eq!(contents(existing_id), b"Keep");
    }

    #[test]
    fn wraps_untagged_operations_as_artifacts() {
        let operations = vec![
            Operation::new("q", Vec::new()),
            Operation::new(
                "BDC",
                vec![Object::Name(b"NonStruct".to_vec()), Object::Dictionary(dictionary! { "MCID" => 0 })],
            ),
            Operation::new("Tj", vec![Object::string_literal("x")]),
            Operation::new("EMC", Vec::new()),
            Operation::new(
                "re",
                vec![Object::Integer(0), Object::Integer(0), Object::Integer(10), Object::Integer(10)],
            ),
            Operation::new("f", Vec::new()),
            Operation::new("Q", Vec::new()),
            Operation::new("EMC", Vec::new()),
        ];
        let wrapped = wrap_untagged_operations(operations);
        let operators: Vec<&str> = wrapped.iter().map(|operation| operation.operator.as_str()).collect();
        assert_eq!(operators, ["BMC", "q", "EMC", "BDC", "Tj", "EMC", "BMC", "re", "f", "Q", "EMC"]);
        assert_eq!(wrapped[0].operands, vec![Object::Name(b"Artifact".to_vec())]);
    }

    #[test]
    fn attachment_validation_rejects_bad_names() {
        assert!(validate_attachments(&[], Some(PdfAConformance::A1b)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A2a)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A2b)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A4)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A4f)).is_err());
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A4f)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A4e)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A3a)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A3u)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A2a)).is_err());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A2u)).is_err());
        assert!(validate_attachments(&[attachment], Some(PdfAConformance::A4)).is_err());
        assert!(validate_attachments(&[], None).is_ok());
        let empty = PdfAttachment::new(" ", "text/plain", Vec::new());
        assert!(validate_attachments(&[empty], Some(PdfAConformance::A3b)).is_err());
        let first = PdfAttachment::new("same.txt", "text/plain", Vec::new());
        let second = PdfAttachment::new("same.txt", "text/plain", Vec::new());
        assert!(validate_attachments(&[first, second], Some(PdfAConformance::A3b)).is_err());
        let missing_mime = PdfAttachment::new("a.txt", "", Vec::new());
        assert!(validate_attachments(&[missing_mime], None).is_err());
        let nul = PdfAttachment::new("a\0b.txt", "text/plain", Vec::new());
        assert!(validate_attachments(&[nul], None).is_err());
    }

    #[test]
    fn cid_sets_cover_width_and_used_cids() {
        let widths = Object::Array(vec![
            Object::Integer(3),
            Object::Array(vec![Object::Integer(500), Object::Integer(600)]),
            Object::Integer(10),
            Object::Integer(12),
            Object::Integer(500),
        ]);
        let cids = width_cids(&widths);
        assert!(cids.contains(&3) && cids.contains(&4) && cids.contains(&10) && cids.contains(&12));
        let bytes = cid_set_bytes(&cids);
        assert_eq!(bytes[0] & 0b0001_1000, 0b0001_1000);
        assert_eq!(cid_set_bytes(&HashSet::new()), vec![0]);
        assert_eq!(width_cids(&Object::Null), HashSet::new());
    }

    #[tokio::test]
    async fn pdf_ua1_rejects_pdfa1() {
        for level in [PdfAConformance::A1a, PdfAConformance::A1b] {
            let error = render_html_to_pdf_with_metadata_and_pdf_a(
                "<html></html>",
                &PdfOptions::default(),
                &PdfMetadata::new().with_title("T"),
                true,
                Some(level),
            )
            .await
            .unwrap_err();
            assert!(error.to_string().contains("PDF/A-1"), "{error}");
        }
    }

    #[test]
    fn pdfa_profile_writes_output_intent_and_xmp() {
        let metadata = PdfMetadata::new().with_title("Archive").with_language("en-US");
        for (level, part, version, conformance) in [
            (PdfAConformance::A1a, "1", "1.4", "A"),
            (PdfAConformance::A1b, "1", "1.4", "B"),
            (PdfAConformance::A2a, "2", "1.7", "A"),
            (PdfAConformance::A2b, "2", "1.7", "B"),
            (PdfAConformance::A2u, "2", "1.7", "U"),
            (PdfAConformance::A3a, "3", "1.7", "A"),
            (PdfAConformance::A3b, "3", "1.7", "B"),
            (PdfAConformance::A3u, "3", "1.7", "U"),
        ] {
            assert_eq!(level.part().to_string(), part);
            let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(level), &[]).unwrap();
            let document = Document::load_mem(&output).unwrap();
            assert_eq!(document.version, version);
            let catalog = document.catalog().unwrap();
            assert!(!catalog.has(b"MarkInfo"));
            let intents = catalog.get(b"OutputIntents").unwrap().as_array().unwrap();
            assert_eq!(intents.len(), 1);
            let intent = match &intents[0] {
                Object::Reference(id) => document.get_object(*id).unwrap().as_dict().unwrap(),
                object => object.as_dict().unwrap(),
            };
            assert_eq!(intent.get(b"S").unwrap().as_name().unwrap(), b"GTS_PDFA1");
            let profile_id = intent.get(b"DestOutputProfile").unwrap().as_reference().unwrap();
            let profile = document.get_object(profile_id).unwrap().as_stream().unwrap();
            assert_eq!(profile.dict.get(b"N").unwrap().as_i64().unwrap(), 3);
            assert_eq!(profile.content.len(), SRGB_ICC.len());
            let xmp = xmp_stream(&document);
            assert!(xmp.contains(&format!("<pdfaid:part>{part}</pdfaid:part>")));
            assert!(xmp.contains(&format!("<pdfaid:conformance>{conformance}</pdfaid:conformance>")));
            assert!(!xmp.contains("pdfuaid:part"));
        }

        let output = apply_pdf_metadata(minimal_pdf(), &metadata, true, true, Some(PdfAConformance::A2b), &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>2</pdfaid:part>"));
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(xmp.contains("<pdfaExtension:schemas>"));
        assert!(xmp.contains("<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>"));
    }

    #[test]
    fn pdfa4f_writes_pdf2_metadata_and_requires_attachments() {
        assert!(validate_attachments(&[], Some(PdfAConformance::A4f)).is_err());
        let metadata = PdfMetadata::new().with_title("Archive").with_language("en-US");
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A4f), &[attachment]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert_eq!(document.version, "2.0");
        assert!(!document.trailer.has(b"Info"));
        let catalog = document.catalog().unwrap();
        assert!(catalog.get(b"Names").unwrap().as_dict().unwrap().has(b"EmbeddedFiles"));
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(xmp.contains("<pdfaid:conformance>F</pdfaid:conformance>"));
        assert!(xmp.contains("<pdfaid:rev>2020</pdfaid:rev>"));
    }

    #[test]
    fn pdf_ua2_xmp_markers() {
        let metadata = PdfMetadata::new().with_title("T").with_language("en-US");
        let xmp = xmp_metadata(&metadata, false, true, None);
        assert!(xmp.contains("<pdfuaid:part>2</pdfuaid:part>"));
        assert!(xmp.contains("<pdfuaid:rev>2024</pdfuaid:rev>"));
        assert!(!xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        let xmp = xmp_metadata(&metadata, true, false, None);
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(!xmp.contains("pdfuaid:rev"));
        let xmp = xmp_metadata(&metadata, true, true, Some(PdfAConformance::A4));
        assert!(xmp.contains("<pdfuaid:part>2</pdfuaid:part>"));
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(xmp.contains("<pdfaExtension:schemas>"));
    }

    #[test]
    fn prepares_a_minimal_structure_tree_for_pdf_ua2() {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let content = Content {
            operations: vec![
                Operation::new(
                    "BDC",
                    vec![Object::Name(b"P".to_vec()), Object::Dictionary(dictionary! { "MCID" => 0 })],
                ),
                Operation::new("Tj", vec![Object::string_literal("hello")]),
                Operation::new("EMC", Vec::new()),
            ],
        }
        .encode()
        .unwrap();
        let content_id = document.add_object(Stream::new(dictionary! {}, content));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Contents" => Object::Reference(content_id),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let paragraph_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "Pg" => Object::Reference(page_id),
            "K" => 0,
        });
        let wrapper_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "NonStruct",
            "K" => vec![Object::Reference(paragraph_id)],
        });
        let list_item = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "LI",
            "K" => 2,
        });
        let figure = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Figure",
            "K" => 3,
        });
        let document_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => vec![Object::Reference(wrapper_id), Object::Integer(1), Object::Reference(list_item), Object::Reference(figure)],
        });
        let struct_root_id = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_id),
        });
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root_id),
        });
        document.trailer.set("Root", catalog_id);

        prepare_pdf_ua2(&mut document).unwrap();

        assert_eq!(document.version, "2.0");
        let root = document.get_dictionary(struct_root_id).unwrap();
        assert!(root.has(b"Namespaces"));
        let document_element = document.get_dictionary(document_id).unwrap();
        assert!(document_element.has(b"NS"));
        let children = structure_k(&document, document_id);
        assert_eq!(children.len(), 4, "{children:?}");
        let wrapper = children[1].as_reference().unwrap();
        assert_eq!(structure_kind(&document, wrapper).as_deref(), Some(b"P".as_slice()));
        let list_item_children = structure_k(&document, list_item);
        let body = list_item_children[0].as_reference().unwrap();
        assert_eq!(structure_kind(&document, body).as_deref(), Some(b"LBody".as_slice()));
        let figure = document.get_dictionary(figure).unwrap();
        assert_eq!(figure.get(b"Alt").unwrap().as_str().unwrap(), b"Figure");
        let mut remaining = Vec::new();
        collect_structure_kinds(&document, document_id, &mut remaining, 0);
        assert!(!remaining.contains(&b"NonStruct".to_vec()), "{remaining:?}");
    }

    fn collect_structure_kinds(document: &Document, id: ObjectId, kinds: &mut Vec<Vec<u8>>, depth: usize) {
        if depth > 64 {
            return;
        }
        if let Some(kind) = structure_kind(document, id) {
            kinds.push(kind);
        }
        for child in structure_k(document, id) {
            if let Ok(child) = child.as_reference() {
                collect_structure_kinds(document, child, kinds, depth + 1);
            }
        }
    }

    #[test]
    fn repairs_table_content_and_pads_rows_for_pdf_ua2() {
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
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let first_cell = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TD", "K" => 0 });
        let second_cell = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TD", "K" => 1 });
        let row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => vec![Object::Reference(first_cell), Object::Reference(second_cell)],
        });
        let sparse_row = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TR", "K" => 2 });
        let table = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Table",
            "K" => vec![Object::Reference(row), Object::Reference(sparse_row), Object::Integer(3)],
        });
        let document_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => Object::Reference(table),
        });
        let struct_root_id = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_id),
        });
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root_id),
        });
        document.trailer.set("Root", catalog_id);

        prepare_pdf_ua2(&mut document).unwrap();

        let mut rows = Vec::new();
        collect_table_rows(&document, table, &mut rows, 0);
        assert_eq!(rows.len(), 3, "{rows:?}");
        let widths: Vec<usize> = rows.iter().map(|row| table_cells(&document, *row).len()).collect();
        assert_eq!(widths, vec![2, 2, 2], "{widths:?}");
    }

    #[test]
    fn ua2_helper_edges() {
        assert_eq!(object_number(&Object::Integer(3)), Some(3.0));
        assert_eq!(object_number(&Object::Real(1.5)), Some(1.5));
        assert_eq!(object_number(&Object::Null), None);
        assert_eq!(
            destination_y(&[Object::Integer(1), Object::Name(b"FitH".to_vec()), Object::Integer(10)]),
            Some(10.0)
        );
        assert_eq!(
            destination_y(&[
                Object::Integer(1),
                Object::Name(b"XYZ".to_vec()),
                Object::Null,
                Object::Integer(20),
                Object::Null
            ]),
            Some(20.0)
        );
        assert_eq!(destination_y(&[Object::Integer(1)]), None);

        assert!(is_content_item(&Object::Integer(1)));
        assert!(is_content_item(&Object::Dictionary(dictionary! { "Type" => "MCR" })));
        assert!(is_content_item(&Object::Dictionary(dictionary! { "MCID" => 1 })));
        assert!(!is_content_item(&Object::Null));

        let node = dictionary! { "Names" => vec![Object::string_literal("a"), Object::Integer(1)] };
        assert_eq!(lookup_name_tree(&Document::new(), &node, b"a", 0), Some(Object::Integer(1)));
        assert_eq!(lookup_name_tree(&Document::new(), &node, b"b", 0), None);
        assert_eq!(lookup_name_tree(&Document::new(), &node, b"a", MAX_STRUCTURE_DEPTH + 1), None);

        let mut empty = Document::with_version("1.7");
        assert!(prepare_pdf_ua2(&mut empty).is_err());
        let struct_root = empty.add_object(dictionary! { "Type" => "StructTreeRoot" });
        let catalog = empty.add_object(dictionary! {
            "Type" => "Catalog",
            "StructTreeRoot" => Object::Reference(struct_root),
        });
        empty.trailer.set("Root", catalog);
        assert!(prepare_pdf_ua2(&mut empty).is_err());
    }

    #[test]
    fn ua2_converts_named_tree_outline_and_action_destinations() {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let content = Content {
            operations: vec![
                Operation::new("BT", Vec::new()),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Integer(12)]),
                Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(40)]),
                Operation::new(
                    "BDC",
                    vec![Object::Name(b"P".to_vec()), Object::Dictionary(dictionary! { "MCID" => 0 })],
                ),
                Operation::new("Tj", vec![Object::string_literal("hello")]),
                Operation::new("EMC", Vec::new()),
                Operation::new("ET", Vec::new()),
            ],
        }
        .encode()
        .unwrap();
        let content_id = document.add_object(Stream::new(dictionary! {}, content));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Contents" => Object::Reference(content_id),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let paragraph = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "Pg" => Object::Reference(page_id),
            "K" => Object::Dictionary(dictionary! {
                "Type" => "MCR",
                "MCID" => 0,
                "Pg" => Object::Reference(page_id),
            }),
        });
        let document_element = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => Object::Reference(paragraph),
        });
        let struct_root = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_element),
        });
        let second_outline = document.add_object(dictionary! {
            "Title" => Object::string_literal("Second"),
            "A" => Object::Dictionary(dictionary! {
                "S" => "GoTo",
                "D" => Object::Array(vec![
                    Object::Reference(page_id),
                    Object::Name(b"FitH".to_vec()),
                    Object::Integer(30),
                ]),
            }),
        });
        let first_outline = document.add_object(dictionary! {
            "Title" => Object::string_literal("First"),
            "Dest" => Object::Array(vec![
                Object::Reference(page_id),
                Object::Name(b"XYZ".to_vec()),
                Object::Integer(0),
                Object::Integer(45),
                Object::Integer(0),
            ]),
            "Next" => Object::Reference(second_outline),
        });
        let outlines = document.add_object(dictionary! {
            "Type" => "Outlines",
            "First" => Object::Reference(first_outline),
        });
        let named = document.add_object(dictionary! {
            "Names" => vec![
                Object::string_literal("target"),
                Object::Array(vec![Object::Reference(page_id), Object::Name(b"Fit".to_vec())]),
            ],
        });
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root),
            "Outlines" => Object::Reference(outlines),
            "Names" => Object::Dictionary(dictionary! {
                "Dests" => Object::Dictionary(dictionary! { "Kids" => vec![Object::Reference(named)] }),
            }),
        });
        document.trailer.set("Root", catalog);

        apply_structure_destinations(&mut document).unwrap();

        let first = document.get_dictionary(first_outline).unwrap();
        assert!(first.get(b"Dest").unwrap().as_array().unwrap()[0].as_reference().is_ok());
        let second = document.get_dictionary(second_outline).unwrap();
        let action = second.get(b"A").unwrap().as_dict().unwrap();
        assert!(action.get(b"D").unwrap().as_array().unwrap()[0].as_reference().is_ok());
        let named_dest = named_destination(&document, b"target").unwrap();
        assert!(structure_destination(
            &document,
            &named_dest,
            &DestinationMap {
                page_first: HashMap::from([(page_id, paragraph)]),
                mcid_elements: HashMap::new(),
                mcid_positions: HashMap::new(),
                fallback: document_element,
            }
        )
        .is_some());
    }

    #[test]
    fn rejects_transparency_and_jpx_for_pdfa1() {
        let document = Document::load_mem(&minimal_pdf()).unwrap();
        assert!(validate_pdf_a1_features(&document).is_ok());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "ca" => Object::Real(0.5) });
        let error = validate_pdf_a1_features(&document).unwrap_err();
        assert!(error.to_string().contains("transparency"), "{error}");

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "CA" => Object::Integer(1) });
        assert!(validate_pdf_a1_features(&document).is_ok());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "BM" => Object::Name(b"Multiply".to_vec()) });
        assert!(validate_pdf_a1_features(&document).is_err());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "SMask" => Object::Name(b"None".to_vec()) });
        assert!(validate_pdf_a1_features(&document).is_ok());
        document.add_object(dictionary! { "SMask" => Object::Integer(1) });
        assert!(validate_pdf_a1_features(&document).is_err());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! {
            "Group" => Object::Dictionary(dictionary! { "S" => "Transparency", "CS" => "DeviceRGB" })
        });
        assert!(validate_pdf_a1_features(&document).is_err());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(Stream::new(
            dictionary! { "Filter" => Object::Array(vec![Object::Name(b"JPXDecode".to_vec())]) },
            Vec::new(),
        ));
        let error = validate_pdf_a1_features(&document).unwrap_err();
        assert!(error.to_string().contains("JPEG 2000"), "{error}");

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "ca" => Object::Real(0.5) });
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let error = apply_pdf_metadata(bytes, &PdfMetadata::default(), false, false, Some(PdfAConformance::A1b), &[]).unwrap_err();
        assert!(error.to_string().contains("transparency"), "{error}");
    }

    #[test]
    fn pdfa4_base_and_e_write_pdf2_metadata() {
        let metadata = PdfMetadata::new().with_title("Archive").with_language("en-US");
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A4), &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert_eq!(document.version, "2.0");
        assert!(!document.trailer.has(b"Info"));
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(!xmp.contains("pdfaid:conformance"));
        assert!(xmp.contains("<pdfaid:rev>2020</pdfaid:rev>"));

        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A4e), &[attachment]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert_eq!(document.version, "2.0");
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(xmp.contains("<pdfaid:conformance>E</pdfaid:conformance>"));
    }

    #[tokio::test]
    async fn pdfa4f_rejects_pdf_ua() {
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let error = render_html_to_pdf_with_metadata_and_attachments(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            true,
            Some(PdfAConformance::A4f),
            &[attachment],
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("PDF/UA-1"), "{error}");
    }

    #[test]
    fn rejects_pdf_ua_with_encryption() {
        let encryption = PdfEncryption::new("user", "owner");
        let error = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::default(),
            true,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap_err();
        assert!(error.to_string().contains("PDF/UA"), "{error}");
    }

    #[test]
    fn high_quality_print_permission_can_be_revoked() {
        let bits = to_lopdf_permissions(PdfPermissions::all().with_high_quality_print(false));
        assert!(!bits.contains(LopdfPermissions::PRINTABLE_IN_HIGH_QUALITY));
        let bits = to_lopdf_permissions(PdfPermissions::all().with_print(false));
        assert!(!bits.contains(LopdfPermissions::PRINTABLE));
    }

    #[test]
    fn encryption_builders_and_validation() {
        let permissions = PdfPermissions::none()
            .with_print(true)
            .with_high_quality_print(true)
            .with_copy(false)
            .with_modify(false)
            .with_annotate(false)
            .with_fill_forms(false)
            .with_assemble(false);
        assert!(permissions.print);
        assert!(permissions.print_high_quality);
        assert!(!permissions.copy);
        assert!(!permissions.modify);

        let encryption = PdfEncryption::new("user-secret", "owner-secret").with_permissions(permissions);
        let debug = format!("{encryption:?}");
        assert!(!debug.contains("user-secret"), "{debug}");
        assert!(!debug.contains("owner-secret"), "{debug}");
        assert!(debug.contains("***"));

        let profile = PdfProfile::new().with_encryption(encryption.clone());
        assert_eq!(profile.encryption.as_ref(), Some(&encryption));
        assert!(profile.without_encryption().encryption.is_none());

        assert!(validate_encryption(&PdfEncryption::new("", ""), None).is_err());
        assert!(validate_encryption(&PdfEncryption::new("user", ""), None).is_ok());
        assert!(validate_encryption(&PdfEncryption::new("", "owner"), None).is_ok());
        assert!(validate_encryption(&PdfEncryption::new("x".repeat(128), "owner"), None).is_err());
        assert!(validate_encryption(&PdfEncryption::new("user\0name", "owner"), None).is_err());
        assert!(validate_encryption(&PdfEncryption::new("user", "owner"), Some(PdfAConformance::A3b)).is_err());
    }

    #[test]
    fn applies_aes256_encryption_and_permissions() {
        let permissions = PdfPermissions::all().with_copy(false).with_modify(false);
        let encryption = PdfEncryption::new("user", "owner").with_permissions(permissions);
        let output = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Secret"),
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert!(document.is_encrypted());
        let state = EncryptionState::decode(&document, "user").unwrap();
        assert_eq!(state.version(), 5);
        assert_eq!(state.revision(), 6);
        assert!(!state.permissions().contains(LopdfPermissions::COPYABLE));
        assert!(!state.permissions().contains(LopdfPermissions::MODIFIABLE));
        assert!(state.permissions().contains(LopdfPermissions::PRINTABLE));
        assert!(state.permissions().contains(LopdfPermissions::COPYABLE_FOR_ACCESSIBILITY));
        let decrypted = Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("user")).unwrap();
        assert!(decrypted.catalog().is_ok());
        let owner = Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("owner")).unwrap();
        assert!(owner.catalog().is_ok());
        assert!(Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("wrong")).is_err());

        let output = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Secret"),
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&PdfEncryption::new("user", "owner")),
        )
        .unwrap();
        assert!(Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("owner")).is_ok());
    }

    #[test]
    fn inspects_security_metadata_and_signs_encrypted_pdfs() {
        let plain = inspect_pdf_security(&minimal_pdf(), None).unwrap();
        assert!(!plain.encrypted);
        assert_eq!(plain.permissions, PdfPermissions::all());
        assert_eq!(plain.permission_names(), "all");
        assert!(inspect_pdf_security(&minimal_pdf(), Some("ignored")).unwrap().permissions == PdfPermissions::all());

        let permissions = PdfPermissions::none().with_print(true).with_copy(false);
        let encryption = PdfEncryption::new("user", "owner").with_permissions(permissions);
        let output = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Secret"),
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap();

        let error = inspect_pdf_security(&output, None).unwrap_err();
        assert!(error.to_string().contains("require a password"), "{error}");
        let error = inspect_pdf_security(&output, Some("wrong")).unwrap_err();
        assert!(error.to_string().contains("invalid"), "{error}");
        let info = inspect_pdf_security(&output, Some("user")).unwrap();
        assert!(info.encrypted);
        assert_eq!(info.version, 5);
        assert_eq!(info.revision, 6);
        assert!(info.key_length.is_some());
        assert!(info.encrypt_metadata);
        assert!(info.permissions.print);
        assert!(!info.permissions.copy);
        assert_eq!(info.permission_names(), "print");
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.contains("\"encrypted\":true"));
        assert_eq!(permissions_text(PdfPermissions::none()), "none");
        assert_eq!(permissions_text(PdfPermissions::all()), "all");
        assert_eq!(inspect_pdf_security(&output, Some("owner")).unwrap().permissions, info.permissions);

        let key = crate::generate_hmac_key(32).unwrap();
        let signed = crate::sign_pdf(&output, &key, crate::SignatureAlg::HmacSha256, None, None).unwrap();
        let verified = crate::verify_pdf(&signed, crate::KeyMaterial::Single(&key), crate::SignatureAlg::HmacSha256);
        assert!(verified.valid, "{}", verified.reason);
        let decrypted = Document::load_mem_with_options(&signed, lopdf::LoadOptions::with_password("user")).unwrap();
        assert!(decrypted.catalog().is_ok());
    }

    #[test]
    fn encryption_is_rejected_for_pdfa() {
        let encryption = PdfEncryption::new("user", "owner");
        let error = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Archive"),
            false,
            false,
            Some(PdfAConformance::A3b),
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap_err();
        assert!(error.to_string().contains("PDF/A"), "{error}");
    }

    #[tokio::test]
    async fn pdf_ua_rejects_encryption() {
        let encryption = PdfEncryption::new("user", "owner");
        let error = render_html_to_pdf_with_metadata_attachments_and_toc(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            true,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("encrypted"), "{error}");
    }

    #[tokio::test]
    async fn pdf_ua2_rejects_pdfa2_and_encryption() {
        let error = render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            false,
            true,
            Some(PdfAConformance::A2b),
            &[],
            &BTreeMap::new(),
            None,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("PDF 2.0"), "{error}");

        let encryption = PdfEncryption::new("user", "owner");
        let error = render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            false,
            true,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("encrypted"), "{error}");
    }

    #[tokio::test]
    async fn pdf_ua_rejects_the_weasyprint_backend() {
        let options = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf_with_metadata("<html></html>", &options, &PdfMetadata::new().with_title("T"), true)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("Chromium"), "{error}");
    }

    #[tokio::test]
    async fn pdfa_rejects_the_weasyprint_backend() {
        let options = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf_with_metadata_and_pdf_a(
            "<html></html>",
            &options,
            &PdfMetadata::new().with_title("T"),
            false,
            Some(PdfAConformance::A2b),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("Chromium"), "{error}");
    }

    #[test]
    fn pdf_post_processing_preserves_existing_catalog_dictionaries() {
        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        let mark_info_id = document.add_object(dictionary! {
            "Marked" => false,
            "Suspects" => true,
        });
        let catalog = document.catalog_mut().unwrap();
        catalog.set("MarkInfo", Object::Reference(mark_info_id));
        catalog.set(
            "ViewerPreferences",
            Object::Dictionary(dictionary! {
                "HideToolbar" => true,
            }),
        );
        let mut source = Vec::new();
        document.save_to(&mut source).unwrap();

        let output = apply_pdf_metadata(source, &PdfMetadata::new().with_title("T"), true, true, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let catalog = document.catalog().unwrap();
        let mark_info = catalog.get(b"MarkInfo").unwrap().as_dict().unwrap();
        assert!(mark_info.get(b"Marked").unwrap().as_bool().unwrap());
        assert!(mark_info.get(b"Suspects").unwrap().as_bool().unwrap());
        let viewer = catalog.get(b"ViewerPreferences").unwrap().as_dict().unwrap();
        assert!(viewer.get(b"DisplayDocTitle").unwrap().as_bool().unwrap());
        assert!(viewer.get(b"HideToolbar").unwrap().as_bool().unwrap());
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdf_ua_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/UA validation").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/UA validation</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata(html, &PdfOptions::default(), &metadata, true)).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("report.pdf");
        std::fs::write(&path, &pdf).unwrap();
        let output = std::process::Command::new(binary)
            .arg("--flavour")
            .arg("ua1")
            .arg("--format")
            .arg("text")
            .arg(&path)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "veraPDF rejected the PDF:\n{stdout}\n{stderr}");
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdf_ua2_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/UA-2 validation").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/UA-2 validation</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        for (pdf_a, flavours) in [(None, vec!["ua2"]), (Some(PdfAConformance::A4e), vec!["ua2", "4e"])] {
            let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
                html,
                &PdfOptions::default(),
                &metadata,
                false,
                true,
                pdf_a,
                &[],
                &BTreeMap::new(),
                None,
            ))
            .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("report.pdf");
            std::fs::write(&path, &pdf).unwrap();
            for flavour in flavours {
                let output = std::process::Command::new(&binary)
                    .arg("--flavour")
                    .arg(flavour)
                    .arg("--format")
                    .arg("text")
                    .arg(&path)
                    .output()
                    .unwrap();
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(output.status.success(), "veraPDF rejected {flavour} output:\n{stdout}\n{stderr}");
            }
        }
    }

    fn ua2_complex_payloads() -> Vec<(&'static str, serde_json::Value)> {
        let board: serde_json::Value = serde_json::from_str(include_str!("../../../demo/board_pack.json")).unwrap();
        let mut rtl = board.clone();
        rtl["meta"]["direction"] = serde_json::json!("rtl");
        rtl["meta"]["locale"] = serde_json::json!("he-IL");

        let rows: Vec<serde_json::Value> = (0..300)
            .map(|index| {
                let status = ["paid", "open", "review"][index % 3];
                serde_json::json!({
                    "order": index,
                    "customer": format!("Customer {}", index % 37),
                    "amount": ((index * 37) % 1000) as f64 + 0.5,
                    "status": status,
                })
            })
            .collect();
        let long = serde_json::json!({
            "meta": {"title": "Long Ledger", "locale": "en-US", "currency": "USD"},
            "layout": {
                "order": {"label": "Order", "format_mask": "int", "alignment": "right"},
                "customer": {"label": "Customer", "format_mask": "str"},
                "amount": {"label": "Amount", "format_mask": "currency", "alignment": "right", "aggregate": "sum"},
                "status": {"label": "Status", "format_mask": "str"}
            },
            "data": rows
        });

        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        let media = serde_json::json!({
            "meta": {"title": "Media Pack", "locale": "en-US", "logo": png, "watermark": "DRAFT"},
            "sections": [
                {"type": "toc", "title": "Contents"},
                {"type": "image", "title": "Logo", "src": png, "alt": "ACME logo", "caption": "Logo", "width": 120},
                {"type": "table", "title": "Figures", "layout": {
                    "name": {"label": "Name", "format_mask": "str"},
                    "value": {"label": "Value", "format_mask": "float", "alignment": "right"}
                }, "data": [{"name": "A", "value": 1.5}, {"name": "B", "value": 2.5}]}
            ]
        });
        let notes = serde_json::json!({
            "meta": {"title": "Notes", "locale": "en-US"},
            "layout": {
                "item": {"label": "Item", "format_mask": "str", "footnote": "Shared note"},
                "value": {"label": "Value", "format_mask": "float", "alignment": "right",
                          "cell_rules": [{"lt": 0, "color": "#C00000", "bold": true}]}
            },
            "data": [{"item": "A", "value": -1.0}, {"item": "B", "value": 2.0}]
        });

        vec![("board", board), ("rtl", rtl), ("long", long), ("media", media), ("notes", notes)]
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdf_ua2_complex_corpus() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        for (name, payload) in ua2_complex_payloads() {
            let report = crate::Report::from_value(crate::Value::from_json(payload)).unwrap();
            let profile = PdfProfile::new().with_pdf_ua2(true);
            let pdf = report
                .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
                .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join(format!("{name}.pdf"));
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(&binary)
                .args(["--flavour", "ua2", "--format", "text"])
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success(),
                "veraPDF rejected the {name} corpus document:\n{stdout}\n{stderr}"
            );
        }
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdfa_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            eprintln!(
                "Docker alternative: docker run --rm -v \"$PWD/target:/data\" verapdf/cli --flavour 2b --format text /data/report.pdf"
            );
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/A validation").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/A validation</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        for (level, flavour) in [
            (PdfAConformance::A1a, "1a"),
            (PdfAConformance::A1b, "1b"),
            (PdfAConformance::A2b, "2b"),
            (PdfAConformance::A2u, "2u"),
            (PdfAConformance::A3b, "3b"),
            (PdfAConformance::A3u, "3u"),
            (PdfAConformance::A4, "4"),
            (PdfAConformance::A4e, "4e"),
            (PdfAConformance::A4f, "4f"),
        ] {
            let attachments = if matches!(level, PdfAConformance::A3b | PdfAConformance::A4f) {
                vec![PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())]
            } else {
                Vec::new()
            };
            let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata_and_attachments(
                html,
                &PdfOptions::default(),
                &metadata,
                false,
                Some(level),
                &attachments,
            ))
            .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("report.pdf");
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(&binary)
                .arg("--flavour")
                .arg(flavour)
                .arg("--format")
                .arg("text")
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "veraPDF rejected PDF/A-{flavour}:\n{stdout}\n{stderr}");
        }
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdfa_level_a_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let report = crate::Report::from_json(serde_json::json!({
            "meta": {"title": "PDF/A level A", "locale": "en-US"},
            "layout": {
                "name": {"label": "Name", "format_mask": "str"},
                "total": {"label": "Total", "format_mask": "currency", "alignment": "right", "aggregate": "sum"}
            },
            "data": [{"name": "Pen", "total": 10.0}, {"name": "Pencil", "total": 2.5}]
        }))
        .unwrap();
        for (level, flavour) in [(PdfAConformance::A2a, "2a"), (PdfAConformance::A3a, "3a")] {
            let profile = PdfProfile::new().with_pdf_a(level);
            let pdf = report
                .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
                .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("report.pdf");
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(&binary)
                .arg("--flavour")
                .arg(flavour)
                .arg("--format")
                .arg("text")
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "veraPDF rejected PDF/A-{flavour}:\n{stdout}\n{stderr}");
        }
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_combined_pdfa_ua_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/A + PDF/UA").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/A + PDF/UA</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec());
        let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata_and_attachments(
            html,
            &PdfOptions::default(),
            &metadata,
            true,
            Some(PdfAConformance::A3b),
            &[attachment],
        ))
        .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("report.pdf");
        std::fs::write(&path, &pdf).unwrap();
        for flavour in ["3b", "ua1"] {
            let output = std::process::Command::new(&binary)
                .arg("--flavour")
                .arg(flavour)
                .arg("--format")
                .arg("text")
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "veraPDF rejected {flavour}:\n{stdout}\n{stderr}");
        }
    }

    #[test]
    fn debug_artifact_size_limits() {
        let directory = tempfile::tempdir().unwrap();
        let oversized = vec![0u8; DEBUG_MAX_BYTES as usize + 1];
        assert!(write_debug_png(directory.path(), &oversized).is_err());
        assert!(write_debug_trace(directory.path(), &oversized).is_err());
    }

    #[cfg(feature = "weasyprint-cli")]
    #[test]
    fn temp_workspace_creates_and_removes() {
        let workspace = TempWorkspace::new().unwrap();
        let path = workspace.path().to_path_buf();
        assert!(path.exists());
        drop(workspace);
        assert!(!path.exists());
    }

    #[test]
    fn debug_dir_validation_and_size_limit() {
        let options = PdfOptions {
            debug_dir: Some(std::path::PathBuf::new()),
            ..PdfOptions::default()
        };
        assert!(options.validate().is_err());

        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("not-a-directory");
        std::fs::write(&file, b"x").unwrap();
        assert!(write_debug_html(&file, "<html></html>").is_err());

        let oversized = "x".repeat(DEBUG_MAX_BYTES as usize + 1);
        assert!(write_debug_html(directory.path(), &oversized).is_err());

        write_debug_html(directory.path(), "<html>ok</html>").unwrap();
        assert!(directory.path().join("report.html").exists());
    }

    #[test]
    fn debug_cleanup_removes_only_known_artifacts() {
        let directory = tempfile::tempdir().unwrap();
        for name in ["report.html", "report.png", "trace.json"] {
            std::fs::write(directory.path().join(name), b"x").unwrap();
        }
        std::fs::write(directory.path().join("keep.txt"), b"keep").unwrap();
        cleanup_debug_artifacts(directory.path());
        for name in ["report.html", "report.png", "trace.json"] {
            assert!(!directory.path().join(name).exists(), "{name} was not removed");
        }
        assert!(directory.path().join("keep.txt").exists());
    }

    #[test]
    fn shutdown_without_pool_is_noop() {
        shutdown_pdf_pool();
        let stats = pdf_pool_stats();
        assert_eq!(stats.workers, 0);
        assert_eq!(stats.active_workers, 0);
        assert_eq!(stats.in_flight, 0);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_reuses_the_browser() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions::default();
        render_html_to_pdf("<html><body><p>first</p></body></html>", &options)
            .await
            .unwrap();
        let launches = BROWSER_LAUNCHES.load(Ordering::SeqCst);
        assert!(launches >= 1);
        render_html_to_pdf("<html><body><p>second</p></body></html>", &options)
            .await
            .unwrap();
        assert_eq!(BROWSER_LAUNCHES.load(Ordering::SeqCst), launches);
        let stats = pdf_pool_stats();
        assert!(stats.workers >= 1, "{stats:?}");
        assert!(stats.renders >= 2, "{stats:?}");
        assert_eq!(stats.in_flight, 0, "{stats:?}");
        shutdown_pdf_pool();
        assert_eq!(pdf_pool_stats().workers, 0);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_handles_concurrent_renders() {
        let _cleanup = PoolCleanup;
        let options = PdfOptions::default();
        let (first, second) = tokio::join!(
            render_html_to_pdf("<html><body><p>A</p></body></html>", &options),
            render_html_to_pdf("<html><body><p>B</p></body></html>", &options)
        );
        assert!(first.unwrap().starts_with(b"%PDF-"));
        assert!(second.unwrap().starts_with(b"%PDF-"));
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn generate_many_uses_the_pool() {
        let _cleanup = PoolCleanup;
        let payloads = vec![
            Value::from_json(serde_json::json!({"meta": {"title": "One"}, "data": [{"a": 1}]})),
            Value::from_json(serde_json::json!({"meta": {"title": "Two"}, "data": [{"a": 2}]})),
        ];
        let pdfs = crate::api::generate_many(&payloads, 2, None).unwrap();
        assert_eq!(pdfs.len(), 2);
        assert!(pdfs.iter().all(|pdf| pdf.starts_with(b"%PDF-")));
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_closes_idle_browsers() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let _idle = EnvGuard::set("ISIS_REPORT_PDF_IDLE_SECS", "1");
        let options = PdfOptions::default();
        render_html_to_pdf("<html><body><p>idle</p></body></html>", &options).await.unwrap();
        let launches = pdf_pool_stats().browser_launches;
        tokio::time::sleep(Duration::from_millis(1600)).await;
        let stats = pdf_pool_stats();
        assert!(stats.idle_closes >= 1, "{stats:?}");
        assert_eq!(stats.in_flight, 0);
        render_html_to_pdf("<html><body><p>after idle</p></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf_pool_stats().browser_launches > launches, "{:?}", pdf_pool_stats());
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn pool_handles_a_batch_under_concurrency() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let before = pdf_pool_stats();
        let payloads: Vec<Value> = (0..12)
            .map(|index| {
                Value::from_json(serde_json::json!({
                    "meta": {"title": format!("Batch {index}"), "locale": "en-US"},
                    "layout": {"name": {"label": "Name", "format_mask": "str"}},
                    "data": [{"name": format!("Item {index}")}]
                }))
            })
            .collect();
        let pdfs = crate::api::generate_many(&payloads, 4, None).unwrap();
        assert_eq!(pdfs.len(), 12);
        assert!(pdfs.iter().all(|pdf| pdf.starts_with(b"%PDF-")));
        let stats = pdf_pool_stats();
        assert_eq!(stats.renders - before.renders, 12, "{stats:?}");
        assert_eq!(stats.in_flight, 0, "{stats:?}");
        assert!(stats.browser_launches - before.browser_launches <= stats.workers, "{stats:?}");
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn pool_respects_the_configured_worker_limit() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let _workers = EnvGuard::set("ISIS_REPORT_PDF_WORKERS", "1");
        let before = pdf_pool_stats();
        let payloads: Vec<Value> = (0..2)
            .map(|index| {
                Value::from_json(serde_json::json!({
                    "meta": {"title": format!("Limited {index}")},
                    "data": [{"a": index}]
                }))
            })
            .collect();
        let pdfs = crate::api::generate_many(&payloads, 2, None).unwrap();
        assert_eq!(pdfs.len(), 2);
        assert!(pdfs.iter().all(|pdf| pdf.starts_with(b"%PDF-")));
        let stats = pdf_pool_stats();
        assert_eq!(stats.workers, 1, "{stats:?}");
        assert_eq!(stats.renders - before.renders, 2, "{stats:?}");
        assert!(stats.browser_launches - before.browser_launches <= 1, "{stats:?}");
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_isolates_page_options() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let html = "<html><body><p>format</p></body></html>";
        let a4 = PdfOptions::default();
        let letter = PdfOptions {
            format: PageFormat::Letter,
            ..PdfOptions::default()
        };
        let landscape = PdfOptions {
            landscape: true,
            ..PdfOptions::default()
        };
        let (a4, letter, landscape) = tokio::join!(
            render_html_to_pdf(html, &a4),
            render_html_to_pdf(html, &letter),
            render_html_to_pdf(html, &landscape)
        );
        let (a4_w, a4_h) = page_size(&a4.unwrap());
        let (letter_w, letter_h) = page_size(&letter.unwrap());
        let (landscape_w, landscape_h) = page_size(&landscape.unwrap());
        assert!((a4_w - 595.0).abs() < 3.0 && (a4_h - 842.0).abs() < 3.0, "{a4_w}x{a4_h}");
        assert!(
            (letter_w - 612.0).abs() < 3.0 && (letter_h - 792.0).abs() < 3.0,
            "{letter_w}x{letter_h}"
        );
        assert!(
            (landscape_w - 842.0).abs() < 3.0 && (landscape_h - 595.0).abs() < 3.0,
            "{landscape_w}x{landscape_h}"
        );
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_recovers_after_a_timeout() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let timeout = PdfOptions {
            timeout_ms: Some(1),
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf("<html><body><p>timeout</p></body></html>", &timeout)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        let launches = pdf_pool_stats().browser_launches;
        let pdf = render_html_to_pdf("<html><body><p>after timeout</p></body></html>", &PdfOptions::default())
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let stats = pdf_pool_stats();
        assert!(stats.browser_launches <= launches + 1, "{stats:?}");
        assert_eq!(stats.in_flight, 0, "{stats:?}");
    }

    #[tokio::test]
    async fn profile_directories_are_removed() {
        let path = create_profile_dir().unwrap();
        std::fs::write(path.join("artifact"), b"x").unwrap();
        remove_profile(path.clone()).await;
        assert!(!path.exists());
        assert!(!profile_dirs_for_current_process().contains(&path));
    }

    #[test]
    fn outbound_policy_is_fail_closed() {
        let hosts = validate_allowed_hosts(&["Example.COM.".to_string()]).unwrap();
        assert_eq!(hosts, vec!["example.com".to_string()]);
        assert!(is_host_allowed("https://example.com/a.png", Some(&hosts)));
        assert!(!is_host_allowed("https://evil.example.com/a.png", Some(&hosts)));
        assert!(!is_host_allowed("http://example.com/a.png", None));
        assert!(is_host_allowed("data:image/png;base64,AA==", None));
        assert!(is_host_allowed("mailto:user@example.com", None));
        assert!(!is_host_allowed("not a url", None));
        assert!(validate_allowed_hosts(&["https://example.com".to_string()]).is_err());
        assert!(validate_allowed_hosts(&["*.example.com".to_string()]).is_err());
    }

    #[cfg(feature = "weasyprint-cli")]
    #[tokio::test]
    async fn weasyprint_rejections_are_fail_closed() {
        let base = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            display_header_footer: false,
            ..PdfOptions::default()
        };
        let cases: Vec<(PdfOptions, &str, &str)> = vec![
            (base.clone(), "<html dir=\"rtl\"></html>", "right-to-left"),
            (
                PdfOptions {
                    allowed_hosts: Some(vec!["example.com".to_string()]),
                    ..base.clone()
                },
                "<html></html>",
                "allowed_hosts",
            ),
            (
                PdfOptions {
                    debug_dir: Some(std::env::temp_dir()),
                    ..base.clone()
                },
                "<html></html>",
                "debug_dir",
            ),
            (
                PdfOptions {
                    page_ranges: Some("1-2".to_string()),
                    ..base.clone()
                },
                "<html></html>",
                "page_ranges",
            ),
            (
                PdfOptions {
                    header_template: Some("header".to_string()),
                    ..base.clone()
                },
                "<html></html>",
                "header_template",
            ),
            (
                PdfOptions {
                    display_header_footer: true,
                    ..base.clone()
                },
                "<html></html>",
                "Playwright header/footer",
            ),
            (base.clone(), "<img src=\"https://example.com/x.png\">", "external resources"),
        ];
        for (options, html, expected) in cases {
            let error = render_weasyprint(html, &options).await.unwrap_err();
            assert!(error.to_string().contains(expected), "{expected}: {error}");
        }
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn cross_platform_smoke() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions {
            format: PageFormat::Letter,
            ..PdfOptions::default()
        };
        let pdf = render_html_to_pdf("<!doctype html><html><body><h1>Cross-platform PDF</h1></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() > 1000);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn renders_a_real_pdf() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions::default();
        let pdf = render_html_to_pdf("<!doctype html><html><body><h1>Hello PDF</h1></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() > 1000);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pdf_page_format_is_applied() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions {
            format: PageFormat::Letter,
            ..PdfOptions::default()
        };
        let pdf = render_html_to_pdf("<html><body><p>Letter</p></body></html>", &options)
            .await
            .unwrap();
        let document = lopdf::Document::load_mem(&pdf).unwrap();
        let pages = document.get_pages();
        assert_eq!(pages.len(), 1);
        let page_id = *pages.values().next().unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let media_box = page.get(b"MediaBox").unwrap().as_array().unwrap();
        let width = media_box[2].as_float().unwrap();
        let height = media_box[3].as_float().unwrap();
        assert!((width - 612.0).abs() < 2.0, "width={width}");
        assert!((height - 792.0).abs() < 2.0, "height={height}");
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn debug_dir_writes_html_png_and_trace() {
        let _cleanup = PoolCleanup;
        let directory = tempfile::tempdir().unwrap();
        let options = PdfOptions {
            debug_dir: Some(directory.path().to_path_buf()),
            ..PdfOptions::default()
        };
        let pdf = render_html_to_pdf("<html><body><p>debug artifact</p></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let html = std::fs::read_to_string(directory.path().join("report.html")).unwrap();
        assert!(html.contains("debug artifact"));
        let png = std::fs::read(directory.path().join("report.png")).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        let trace = std::fs::read_to_string(directory.path().join("trace.json")).unwrap();
        assert!(trace.trim_start().starts_with('['));
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn debug_dir_is_cleaned_after_render_failure() {
        let _cleanup = PoolCleanup;
        let directory = tempfile::tempdir().unwrap();
        let options = PdfOptions {
            debug_dir: Some(directory.path().to_path_buf()),
            timeout_ms: Some(1),
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf("<html><body><p>failure</p></body></html>", &options)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        for name in ["report.html", "report.png", "trace.json"] {
            assert!(!directory.path().join(name).exists(), "{name} was not cleaned up");
        }
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn network_allowlist_blocks_and_allows() {
        let _cleanup = PoolCleanup;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn start_server(hits: Arc<AtomicUsize>) -> (u16, std::thread::JoinHandle<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            listener.set_nonblocking(true).unwrap();
            let handle = std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(4);
                while std::time::Instant::now() < deadline {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            hits.fetch_add(1, Ordering::SeqCst);
                            let mut buffer = [0u8; 1024];
                            let _ = stream.read(&mut buffer);
                            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => break,
                    }
                }
            });
            (port, handle)
        }

        let blocked_hits = Arc::new(AtomicUsize::new(0));
        let (port, server) = start_server(Arc::clone(&blocked_hits));
        let html = format!("<!doctype html><html><body><img src=\"http://127.0.0.1:{port}/x.png\"></body></html>");
        render_html_to_pdf(&html, &PdfOptions::default()).await.unwrap();
        server.join().unwrap();
        assert_eq!(blocked_hits.load(Ordering::SeqCst), 0);

        let allowed_hits = Arc::new(AtomicUsize::new(0));
        let (port, server) = start_server(Arc::clone(&allowed_hits));
        let html = format!("<!doctype html><html><body><img src=\"http://127.0.0.1:{port}/x.png\"></body></html>");
        let options = PdfOptions {
            allowed_hosts: Some(vec!["127.0.0.1".to_string()]),
            ..PdfOptions::default()
        };
        render_html_to_pdf(&html, &options).await.unwrap();
        server.join().unwrap();
        assert!(allowed_hits.load(Ordering::SeqCst) > 0);
    }
}
