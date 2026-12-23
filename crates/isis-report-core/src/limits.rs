//! Operator/payload quota caps shared by the library and the PDF crate.

use indexmap::IndexMap;

use crate::value::Value;

/// Default operator quota: 1,000,000 records.
pub const DEFAULT_MAX_ROWS: usize = 1_000_000;
/// Default operator quota: 64 MiB.
pub const DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024;

/// Operator/payload quota caps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// Maximum number of data rows, when set.
    pub max_rows: Option<usize>,
    /// Maximum serialized payload size in bytes, when set.
    pub max_bytes: Option<usize>,
}

/// Default operator quotas (1,000,000 rows and 64 MiB).
pub const DEFAULT_LIMITS: Limits = Limits {
    max_rows: Some(DEFAULT_MAX_ROWS),
    max_bytes: Some(DEFAULT_MAX_BYTES),
};

impl Limits {
    /// Built-in safe defaults.
    pub fn defaults() -> Self {
        Self {
            max_rows: Some(DEFAULT_MAX_ROWS),
            max_bytes: Some(DEFAULT_MAX_BYTES),
        }
    }

    /// Disable both caps.
    pub fn none() -> Self {
        Self::default()
    }

    /// Set the maximum number of data rows.
    pub fn with_max_rows(mut self, max_rows: usize) -> Self {
        self.max_rows = Some(max_rows);
        self
    }

    /// Set the maximum serialized payload size in bytes.
    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = Some(max_bytes);
        self
    }

    /// Return `true` when both caps are disabled.
    pub fn is_empty(&self) -> bool {
        self.max_rows.is_none() && self.max_bytes.is_none()
    }

    /// Payload caps may only tighten the operator caps (or add one when the
    /// operator disabled that dimension).
    pub fn tightened_with(self, other: Limits) -> Self {
        Self {
            max_rows: merge_limit(self.max_rows, other.max_rows),
            max_bytes: merge_limit(self.max_bytes, other.max_bytes),
        }
    }

    /// Build from explicit caps.
    pub fn new(max_rows: Option<usize>, max_bytes: Option<usize>) -> Self {
        Self { max_rows, max_bytes }
    }

    /// Encode as the payload `limits` object.
    pub fn to_value(self) -> Value {
        let mut object = IndexMap::new();
        if let Some(value) = self.max_rows {
            object.insert("max_rows".to_string(), Value::UInt(value as u64));
        }
        if let Some(value) = self.max_bytes {
            object.insert("max_bytes".to_string(), Value::UInt(value as u64));
        }
        Value::Object(object)
    }
}

fn merge_limit(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

const LIMIT_KEYS: [&str; 2] = ["max_rows", "max_bytes"];

/// Why a `limits` object was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitsError {
    /// The value is not an object.
    NotAnObject,
    /// The object has a key other than `max_rows`/`max_bytes`.
    UnknownKey,
    /// A cap is not a positive integer.
    InvalidCap {
        /// Offending key (`max_rows` or `max_bytes`).
        key: String,
    },
}

impl LimitsError {
    /// Payload field the error refers to.
    pub fn field(&self) -> String {
        match self {
            Self::NotAnObject | Self::UnknownKey => "meta.limits".to_string(),
            Self::InvalidCap { key } => format!("meta.limits.{key}"),
        }
    }

    /// Human-readable message with the exact wording of the library error.
    pub fn message(&self) -> String {
        match self {
            Self::NotAnObject => "Invalid meta.limits (must be an object)".to_string(),
            Self::UnknownKey => "Unknown meta.limits key (expected max_rows|max_bytes)".to_string(),
            Self::InvalidCap { key } => format!("Invalid meta.limits.{key} (must be a positive integer)"),
        }
    }
}

impl std::fmt::Display for LimitsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for LimitsError {}

/// Validate and normalize a limits object.
pub fn parse_limits(value: &Value) -> Result<Limits, LimitsError> {
    let Some(object) = value.as_object() else {
        return Err(LimitsError::NotAnObject);
    };
    for key in object.keys() {
        if !LIMIT_KEYS.contains(&key.as_str()) {
            return Err(LimitsError::UnknownKey);
        }
    }
    let mut limits = Limits::none();
    for key in LIMIT_KEYS {
        let Some(value) = object.get(key) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let number = match value {
            Value::Int(value) if *value >= 1 => *value as usize,
            Value::UInt(value) if *value >= 1 => usize::try_from(*value).map_err(|_| LimitsError::InvalidCap { key: key.to_string() })?,
            _ => return Err(LimitsError::InvalidCap { key: key.to_string() }),
        };
        match key {
            "max_rows" => limits.max_rows = Some(number),
            "max_bytes" => limits.max_bytes = Some(number),
            _ => {}
        }
    }
    Ok(limits)
}

impl std::fmt::Display for Limits {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Limits {{ max_rows: {:?}, max_bytes: {:?} }}",
            self.max_rows, self.max_bytes
        )
    }
}
