//! Report metadata shared by the library and the PDF crate.

use indexmap::IndexMap;

use crate::limits::{parse_limits, Limits};
use crate::pyops;
use crate::value::Value;

/// Report metadata (normalized, insertion order preserved).
#[derive(Debug, Clone, Default)]
pub struct Meta {
    object: IndexMap<String, Value>,
}

impl Meta {
    /// Create empty metadata.
    pub fn new() -> Self {
        Self::default()
    }

    /// Wrap an existing metadata map.
    pub fn from_object(object: IndexMap<String, Value>) -> Self {
        Self { object }
    }

    /// Borrow the underlying map.
    pub fn as_object(&self) -> &IndexMap<String, Value> {
        &self.object
    }

    /// Clone into a [`Value::Object`].
    pub fn to_value(&self) -> Value {
        Value::Object(self.object.clone())
    }

    /// Look up a metadata key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.object.get(key)
    }

    /// Insert or replace a metadata key.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<Value>) {
        self.object.insert(key.into(), value.into());
    }

    /// Chainable [`set`](Self::set) for any metadata key.
    pub fn with_meta(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.set(key, value);
        self
    }

    /// Chainable title setter.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.set("title", title.into());
        self
    }

    /// Chainable subtitle setter (payload key `sub_title`).
    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.set("sub_title", subtitle.into());
        self
    }

    /// Chainable company setter.
    pub fn with_company(mut self, company: impl Into<String>) -> Self {
        self.set("company", company.into());
        self
    }

    /// Chainable author setter.
    pub fn with_author(mut self, author: impl Into<String>) -> Self {
        self.set("author", author.into());
        self
    }

    /// Chainable subject setter.
    pub fn with_subject(mut self, subject: impl Into<String>) -> Self {
        self.set("subject", subject.into());
        self
    }

    /// Chainable keywords setter.
    pub fn with_keywords(mut self, keywords: impl Into<String>) -> Self {
        self.set("keywords", keywords.into());
        self
    }

    /// Chainable locale setter.
    pub fn with_locale(mut self, locale: impl Into<String>) -> Self {
        self.set("locale", locale.into());
        self
    }

    /// Chainable currency setter.
    pub fn with_currency(mut self, currency: impl Into<String>) -> Self {
        self.set("currency", currency.into());
        self
    }

    /// Chainable text direction setter (`ltr` or `rtl`).
    pub fn with_direction(mut self, direction: impl Into<String>) -> Self {
        self.set("direction", direction.into());
        self
    }

    /// Chainable accent color setter.
    pub fn with_accent_color(mut self, accent_color: impl Into<String>) -> Self {
        self.set("accent_color", accent_color.into());
        self
    }

    /// Chainable source note setter.
    pub fn with_source_note(mut self, source_note: impl Into<String>) -> Self {
        self.set("source_note", source_note.into());
        self
    }

    /// Report title.
    pub fn title(&self) -> Option<&str> {
        self.get("title").and_then(Value::as_str)
    }

    /// Report subtitle (`sub_title`).
    pub fn sub_title(&self) -> Option<&str> {
        self.get("sub_title").and_then(Value::as_str)
    }

    /// Company shown in the header.
    pub fn company(&self) -> Option<&str> {
        self.get("company").and_then(Value::as_str)
    }

    /// Document author.
    pub fn author(&self) -> Option<&str> {
        self.get("author").and_then(Value::as_str)
    }

    /// Document subject.
    pub fn subject(&self) -> Option<&str> {
        self.get("subject").and_then(Value::as_str)
    }

    /// Document keywords.
    pub fn keywords(&self) -> Option<&str> {
        self.get("keywords").and_then(Value::as_str)
    }

    /// Rendering mode.
    pub fn mode(&self) -> Option<&str> {
        self.get("mode").and_then(Value::as_str)
    }

    /// BCP-47 locale (`pt-BR` when absent).
    pub fn locale(&self) -> String {
        self.get("locale").and_then(Value::as_str).unwrap_or("pt-BR").to_string()
    }

    /// Text direction (`ltr` when absent).
    pub fn direction(&self) -> &str {
        self.get("direction").and_then(Value::as_str).unwrap_or("ltr")
    }

    /// Default currency code.
    pub fn currency(&self) -> Option<&str> {
        self.get("currency").and_then(Value::as_str)
    }

    /// Header accent color.
    pub fn accent_color(&self) -> Option<&str> {
        self.get("accent_color").and_then(Value::as_str)
    }

    /// Logo path or data URI.
    pub fn logo(&self) -> Option<&str> {
        self.get("logo").and_then(Value::as_str)
    }

    /// Watermark value when present and non-null.
    pub fn watermark(&self) -> Option<&Value> {
        self.get("watermark").filter(|value| !value.is_null())
    }

    /// Page settings object.
    pub fn page(&self) -> Option<&IndexMap<String, Value>> {
        self.get("page").and_then(Value::as_object)
    }

    /// Printable `printed_at` text.
    pub fn printed_at_text(&self) -> Option<String> {
        self.get("printed_at").filter(|value| !value.is_null()).map(pyops::py_str)
    }

    /// Summary block side (`left`/`right`).
    pub fn summary_side(&self) -> Option<&str> {
        self.get("summary_side").and_then(Value::as_str)
    }

    /// Source note shown in the footer.
    pub fn source_note(&self) -> Option<&str> {
        self.get("source_note").and_then(Value::as_str)
    }

    /// Text shown for empty tables.
    pub fn empty_text(&self) -> Option<&Value> {
        self.get("empty_text")
    }

    /// Payload quotas, when valid.
    pub fn limits(&self) -> Option<Limits> {
        self.get("limits")
            .filter(|value| !value.is_null())
            .and_then(|value| parse_limits(value).ok())
    }
}
