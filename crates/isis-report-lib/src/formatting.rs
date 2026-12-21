//! Locale-aware value formatting, conditional rules, footnotes and colors.
//!
//! The masks and rule semantics follow the Python reference: `str`, `int`,
//! `float`, `date`, `percent`, `currency`, `bool` and `sparkline`, with the
//! default locale `pt-BR`. CLDR data comes from ICU4X; the Latin numbering
//! system is forced because Babel (the Python reference) renders Latin digits
//! even for `ar-EG`/`he-IL`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};

use chrono::{Datelike, NaiveDate};
use icu::datetime::fieldsets;
use icu::datetime::input::Date as IcuDate;
use icu::datetime::DateTimeFormatter;
use icu::decimal::input::Decimal;
use icu::decimal::DecimalFormatter;
use icu::locale::Locale;
use indexmap::IndexMap;
use writeable::Writeable;

use crate::charts;
use crate::error::{Error, Result};
use crate::pyops;
use crate::value::Value;

/// Conditional formatting operators accepted in `cell_rules`.
pub const CONDITION_OPS: [&str; 12] = [
    "equals",
    "not_equals",
    "in",
    "not_in",
    "gt",
    "gte",
    "lt",
    "lte",
    "between",
    "contains",
    "is_null",
    "not_null",
];
/// Style keys accepted in `cell_rules`.
pub const STYLE_KEYS: [&str; 4] = ["color", "background", "bold", "italic"];
/// Automatic footnote marks, in order.
pub const FOOTNOTE_MARKS: [&str; 6] = ["*", "†", "‡", "§", "‖", "¶"];
/// Sparkline blocks from empty to full.
pub const SPARK_BLOCKS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

const KNOWN_LANGUAGES: &str = "aa ab ae af ak am an ar as av ay az ba be bg bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz ee el en eo es et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik io is it iu ja jv ka kg ki kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv mg mh mi mk ml mn mr ms mt my na nb nd ne ng nl nn no nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd se sg si sk sl sm sn so sq sr ss st su sv sw ta te tg th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu fil haw yue";

static DECIMAL_CACHE: LazyLock<Mutex<HashMap<String, Arc<DecimalFormatter>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static LOCALE_CACHE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// A normalized locale (BCP-47 with `_` converted to `-`).
pub fn normalize_locale(locale: &str) -> Result<String> {
    if let Ok(cache) = LOCALE_CACHE.lock() {
        if let Some(normalized) = cache.get(locale) {
            return Ok(normalized.clone());
        }
    }
    let normalized = locale.replace('_', "-");
    let language = normalized.split('-').next().unwrap_or_default().to_ascii_lowercase();
    if !KNOWN_LANGUAGES.split_whitespace().any(|known| known == language) {
        return Err(Error::option_field("locale", format!("Unknown locale: {locale:?}")));
    }
    Locale::try_from_str(&normalized).map_err(|_| Error::option_field("locale", format!("Unknown locale: {locale:?}")))?;
    if let Ok(mut cache) = LOCALE_CACHE.lock() {
        cache.insert(locale.to_string(), normalized.clone());
    }
    Ok(normalized)
}

fn icu_locale(normalized: &str) -> Result<Locale> {
    let tag = if normalized.contains("-u-") {
        normalized.to_string()
    } else {
        format!("{normalized}-u-nu-latn")
    };
    Locale::try_from_str(&tag).map_err(|_| Error::option_field("locale", format!("Unknown locale: {normalized:?}")))
}

fn decimal_formatter(normalized: &str) -> Result<Arc<DecimalFormatter>> {
    if let Some(formatter) = DECIMAL_CACHE
        .lock()
        .map_err(|_| Error::option_field("locale", "Locale formatter cache is poisoned"))?
        .get(normalized)
        .cloned()
    {
        return Ok(formatter);
    }
    let locale = icu_locale(normalized)?;
    let formatter = DecimalFormatter::try_new(locale.into(), Default::default())
        .map_err(|_| Error::option_field("locale", format!("Unknown locale: {normalized:?}")))?;
    let formatter = Arc::new(formatter);
    DECIMAL_CACHE
        .lock()
        .map_err(|_| Error::option_field("locale", "Locale formatter cache is poisoned"))?
        .insert(normalized.to_string(), formatter.clone());
    Ok(formatter)
}

fn locale_separators(normalized: &str) -> (&'static str, &'static str) {
    let language = normalized.split('-').next().unwrap_or("en");
    if normalized == "pt-PT" {
        ("\u{a0}", ",")
    } else if matches!(
        language,
        "pt" | "de" | "fr" | "es" | "it" | "nl" | "ru" | "pl" | "cs" | "hu" | "ro" | "tr"
    ) {
        (".", ",")
    } else {
        (",", ".")
    }
}

fn manual_number(value: f64, decimals: usize, normalized: &str) -> String {
    let rendered = format!("{value:.decimals$}");
    let (sign, rendered) = match rendered.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", rendered.as_str()),
    };
    let (integer, fraction) = rendered.split_once('.').unwrap_or((rendered, ""));
    let (group, decimal) = locale_separators(normalized);
    let mut grouped = String::new();
    for (index, ch) in integer.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            grouped.insert(0, group.chars().next().unwrap_or(','));
        }
        grouped.insert(0, ch);
    }
    if fraction.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}{decimal}{fraction}")
    }
}

/// Format a number with `decimals` fraction digits in the locale.
#[allow(dead_code)] // convenience entry point kept for tests and internal callers
pub fn format_number(value: f64, decimals: usize, locale: &str) -> Result<String> {
    let normalized = normalize_locale(locale)?;
    format_number_normalized(value, decimals, &normalized)
}

fn format_number_normalized(value: f64, decimals: usize, normalized: &str) -> Result<String> {
    if !value.is_finite() {
        return Ok(pyops::py_float_str(value));
    }
    let formatter = decimal_formatter(normalized)?;
    let scale = 10f64.powi(decimals as i32);
    let scaled = (value * scale).round_ties_even();
    if scaled < i64::MIN as f64 || scaled > i64::MAX as f64 {
        return Ok(manual_number(value, decimals, normalized));
    }
    let mut decimal = Decimal::from(scaled as i64);
    decimal.multiply_pow10(-(decimals as i16));
    let rendered = formatter.format(&decimal).write_to_string().to_string();
    Ok(apply_babel_four_digit_grouping(rendered, normalized))
}

/// Babel groups 4-digit numbers in `pt-PT`/`es-ES`; CLDR's
/// `minimumGroupingDigits=2` makes ICU4X wait until 5 digits. Keep the ICU
/// digits/separators and add the missing group separator for those locales.
fn apply_babel_four_digit_grouping(rendered: String, normalized: &str) -> String {
    let separator = match normalized {
        "pt-PT" => "\u{a0}",
        "es-ES" | "it-IT" => ".",
        "pl-PL" => "\u{a0}",
        "de-AT" => {
            // CLDR groups de-AT with a no-break space; Babel uses a dot.
            return rendered.replace('\u{a0}', ".");
        }
        _ => return rendered,
    };
    let (sign, rest) = match rendered.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", rendered.as_str()),
    };
    let integer_end = rest.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(rest.len());
    let integer = &rest[..integer_end];
    if integer.len() != 4 {
        return rendered;
    }
    format!("{sign}{}{separator}{}{}", &integer[..1], &integer[1..], &rest[integer_end..])
}

fn locale_parts(normalized: &str) -> Result<(String, String)> {
    let locale = icu_locale(normalized)?;
    let language = locale.id.language.to_string();
    let region = locale.id.region.map(|region| region.to_string()).unwrap_or_default();
    Ok((language, region))
}

/// The locale territory's primary currency code (`USD` fallback).
pub fn default_currency(locale: &str) -> Result<String> {
    let normalized = normalize_locale(locale)?;
    let (_, region) = locale_parts(&normalized)?;
    Ok(match region.as_str() {
        "BR" => "BRL",
        "US" => "USD",
        "GB" => "GBP",
        "JP" => "JPY",
        "CN" => "CNY",
        "IN" => "INR",
        "RU" => "RUB",
        "EG" => "EGP",
        "IL" => "ILS",
        "CA" => "CAD",
        "AU" => "AUD",
        "CH" => "CHF",
        "MX" => "MXN",
        "AR" => "ARS",
        "CL" => "CLP",
        "CO" => "COP",
        "KR" => "KRW",
        "SA" => "SAR",
        "AE" => "AED",
        "TR" => "TRY",
        "ZA" => "ZAR",
        "SE" => "SEK",
        "NO" => "NOK",
        "DK" => "DKK",
        "PL" => "PLN",
        "CZ" => "CZK",
        "HU" => "HUF",
        "RO" => "RON",
        "NZ" => "NZD",
        "SG" => "SGD",
        "HK" => "HKD",
        "TW" => "TWD",
        "UA" => "UAH",
        "IR" => "IRR",
        "TH" => "THB",
        "ID" => "IDR",
        "MY" => "MYR",
        "PH" => "PHP",
        "VN" => "VND",
        "NG" => "NGN",
        "KE" => "KES",
        "PT" | "DE" | "FR" | "ES" | "IT" | "NL" | "IE" | "AT" | "BE" | "FI" | "GR" => "EUR",
        _ => "USD",
    }
    .to_string())
}

fn currency_decimals(code: &str) -> usize {
    match code {
        "JPY" | "KRW" | "CLP" | "VND" | "ISK" | "UGX" | "XOF" | "XAF" | "IRR" => 0,
        "KWD" | "BHD" | "OMR" | "JOD" | "TND" | "IQD" | "LYD" => 3,
        _ => 2,
    }
}

fn currency_symbol(code: &str, language: &str, region: &str) -> String {
    let code = code.to_ascii_uppercase();
    if matches!((language, region), ("en", "US") | ("pt", "BR")) {
        let symbol = match code.as_str() {
            "USD" if language == "pt" => "US$",
            "USD" => "$",
            "EUR" => "€",
            "BRL" => "R$",
            "GBP" => "£",
            "JPY" if language == "pt" => "JP¥",
            "JPY" => "¥",
            "CNY" => "CN¥",
            "INR" => "₹",
            "CAD" => "CA$",
            "AUD" if language == "pt" => "AU$",
            "AUD" => "A$",
            "CHF" => "CHF",
            "MXN" => "MX$",
            "KRW" => "₩",
            "ILS" => "₪",
            "NZD" => "NZ$",
            "HKD" => "HK$",
            "TWD" => "NT$",
            "THB" if language == "pt" => "฿",
            "THB" => "THB",
            "PHP" if language == "pt" => "PHP",
            "PHP" => "₱",
            "VND" => "₫",
            // Babel renders these currencies as ISO codes in en-US and pt-BR.
            "RUB" | "EGP" | "SAR" | "AED" | "ARS" | "CLP" | "COP" | "TRY" | "ZAR" | "SEK" | "NOK" | "DKK" | "PLN" | "CZK" | "HUF"
            | "RON" | "SGD" | "IDR" | "MYR" | "NGN" | "KES" => code.as_str(),
            other => other,
        };
        return symbol.to_string();
    }
    match (language, region, code.as_str()) {
        // Babel uses the locale's own symbol for these currencies.
        ("zh", "TW", "TWD") | ("fr", "CA", "CAD") | ("es", "MX", "MXN") => "$".to_string(),
        ("uk", "UA", "UAH") => "\u{20b4}".to_string(),
        ("fa", "IR", "IRR") => "\u{631}\u{6cc}\u{627}\u{644}".to_string(),
        ("pt", "BR", "USD") => "US$".to_string(),
        ("pt", "BR", "EUR") => "€".to_string(),
        ("en", _, "BRL") => "R$".to_string(),
        ("en", _, "EUR") => "€".to_string(),
        ("ja", _, "USD") => "$".to_string(),
        ("ja", _, "EUR") => "€".to_string(),
        (_, _, "USD") => "$".to_string(),
        (_, _, "EUR") => "€".to_string(),
        (_, _, "BRL") => "R$".to_string(),
        (_, _, "GBP") => "£".to_string(),
        (_, _, "JPY") => "￥".to_string(),
        (_, _, "CNY") => "¥".to_string(),
        (_, _, "INR") => "₹".to_string(),
        (_, _, "RUB") => "₽".to_string(),
        (_, _, "EGP") => "ج.م.".to_string(),
        (_, _, "ILS") => "₪".to_string(),
        (_, _, "CAD") => "CA$".to_string(),
        (_, _, "AUD") => "A$".to_string(),
        (_, _, "CHF") => "CHF".to_string(),
        (_, _, "MXN") => "MX$".to_string(),
        (_, _, "ARS") => "AR$".to_string(),
        (_, _, "CLP") => "CLP".to_string(),
        (_, _, "COP") => "COL$".to_string(),
        (_, _, "KRW") => "₩".to_string(),
        (_, _, "SAR") => "ر.س.".to_string(),
        (_, _, "AED") => "د.إ.".to_string(),
        (_, _, "TRY") => "₺".to_string(),
        (_, _, "ZAR") => "R".to_string(),
        (_, _, "SEK") | (_, _, "NOK") | (_, _, "DKK") => "kr".to_string(),
        (_, _, "PLN") => "zł".to_string(),
        (_, _, "CZK") => "Kč".to_string(),
        (_, _, "HUF") => "Ft".to_string(),
        (_, _, "RON") => "lei".to_string(),
        (_, _, "NZD") => "NZ$".to_string(),
        (_, _, "SGD") => "S$".to_string(),
        (_, _, "HKD") => "HK$".to_string(),
        (_, _, "TWD") => "NT$".to_string(),
        (_, _, "THB") => "฿".to_string(),
        (_, _, "IDR") => "Rp".to_string(),
        (_, _, "MYR") => "RM".to_string(),
        (_, _, "PHP") => "₱".to_string(),
        (_, _, "VND") => "₫".to_string(),
        (_, _, "NGN") => "₦".to_string(),
        (_, _, "KES") => "KSh".to_string(),
        (_, _, other) => other.to_string(),
    }
}

/// Currency symbol used inside native spreadsheet number formats.
///
/// Babel (the Python reference) exposes the locale's currency symbol, which for
/// Arabic currencies carries a trailing right-to-left mark.
#[cfg(feature = "xlsx")]
pub(crate) fn xlsx_currency_symbol(code: &str, locale: &str) -> String {
    let normalized = match normalize_locale(locale) {
        Ok(value) => value,
        Err(_) => return "$".to_string(),
    };
    let (language, region) = match locale_parts(&normalized) {
        Ok(value) => value,
        Err(_) => return "$".to_string(),
    };
    let code = if code.is_empty() {
        default_currency(&normalized).unwrap_or_else(|_| "USD".to_string())
    } else {
        code.to_ascii_uppercase()
    };
    let mut symbol = currency_symbol(&code, &language, &region);
    if language == "ar" && matches!(code.as_str(), "EGP" | "SAR" | "AED") {
        symbol.push('\u{200f}');
    }
    symbol
}

/// Format a monetary value using the locale's placement conventions.
#[allow(dead_code)] // convenience entry point kept for tests and internal callers
pub fn format_currency(value: f64, code: &str, locale: &str) -> Result<String> {
    let normalized = normalize_locale(locale)?;
    format_currency_normalized(value, code, &normalized)
}

fn format_currency_normalized(value: f64, code: &str, normalized: &str) -> Result<String> {
    let (language, region) = locale_parts(normalized)?;
    let code = if code.is_empty() {
        default_currency(normalized)?
    } else {
        code.to_ascii_uppercase()
    };
    let symbol = currency_symbol(&code, &language, &region);
    let decimals = currency_decimals(&code);
    let number = format_number_normalized(value, decimals, normalized)?;
    let (sign, magnitude) = match number.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", number.as_str()),
    };
    if language == "ar" && region == "EG" {
        return Ok(format!("\u{200f}{number}\u{a0}{symbol}\u{200f}"));
    }
    if language == "he" && region == "IL" {
        return Ok(format!("\u{200f}{number}\u{a0}\u{200f}{symbol}"));
    }
    // Babel placement for locales outside the original matrix.
    match (language.as_str(), region.as_str()) {
        ("nl", "NL") | ("de", "AT") => return Ok(format!("{sign}{symbol}\u{a0}{magnitude}")),
        ("fr", "CA") | ("uk", "UA") | ("vi", "VN") => return Ok(format!("{sign}{magnitude}\u{a0}{symbol}")),
        ("fa", "IR") => return Ok(format!("\u{200e}{symbol}\u{a0}{magnitude}")),
        ("ar", "SA") => return Ok(format!("\u{200f}{number}\u{a0}{symbol}\u{200f}")),
        _ => {}
    }
    let suffix = matches!(
        region.as_str(),
        "DE" | "FR" | "ES" | "IT" | "NL" | "PT" | "RU" | "SE" | "NO" | "DK" | "PL" | "CZ" | "HU" | "RO" | "GR" | "IE" | "AT" | "BE" | "FI"
    );
    let space = if suffix || matches!(region.as_str(), "BR" | "EG" | "IL") {
        "\u{a0}"
    } else {
        ""
    };
    if suffix {
        Ok(format!("{sign}{magnitude}{space}{symbol}"))
    } else {
        Ok(format!("{sign}{symbol}{space}{magnitude}"))
    }
}

/// Format a percentage (fraction input, e.g. `0.091` -> `9,10%`).
#[allow(dead_code)] // convenience entry point kept for tests and internal callers
pub fn format_percent(value: f64, locale: &str) -> Result<String> {
    let normalized = normalize_locale(locale)?;
    format_percent_normalized(value, &normalized)
}

fn format_percent_normalized(value: f64, normalized: &str) -> Result<String> {
    let number = format_number_normalized(value * 100.0, 2, normalized)?;
    Ok(format!("{number}%"))
}

/// Built-in format mask names that custom masks cannot override.
const BUILTIN_MASKS: [&str; 8] = ["str", "int", "float", "percent", "currency", "bool", "date", "sparkline"];

type CustomMask = Arc<dyn Fn(&Value, Option<&Value>) -> String + Send + Sync>;

static CUSTOM_MASKS: OnceLock<RwLock<HashMap<String, CustomMask>>> = OnceLock::new();
static CUSTOM_MASK_COUNT: AtomicUsize = AtomicUsize::new(0);

fn custom_masks() -> &'static RwLock<HashMap<String, CustomMask>> {
    CUSTOM_MASKS.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Register a custom `format_mask` (built-in names cannot be overridden).
///
/// The formatter receives the raw value and the layout field definition and
/// returns the display text. Registering an existing custom name replaces it.
pub fn register_mask<F>(name: &str, formatter: F) -> Result<()>
where
    F: Fn(&Value, Option<&Value>) -> String + Send + Sync + 'static,
{
    let clean = name.trim();
    if clean.is_empty() {
        return Err(Error::option_field(
            "mask",
            format!(
                "Invalid mask name (must be a non-empty string): {}",
                pyops::py_repr(&Value::String(name.to_string()))
            ),
        ));
    }
    if BUILTIN_MASKS.contains(&clean) {
        return Err(Error::option_field("mask", format!("Cannot override the built-in mask {clean:?}")));
    }
    let mut registry = custom_masks()
        .write()
        .map_err(|_| Error::option_field("mask", "Custom mask registry is poisoned"))?;
    registry.insert(clean.to_string(), Arc::new(formatter));
    CUSTOM_MASK_COUNT.fetch_add(1, Ordering::Release);
    Ok(())
}

/// Names of the custom masks currently registered (sorted).
pub fn available_masks() -> Vec<String> {
    let mut names: Vec<String> = custom_masks()
        .read()
        .map(|registry| registry.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

fn registered_mask(name: &str) -> Option<CustomMask> {
    if CUSTOM_MASK_COUNT.load(Ordering::Acquire) == 0 {
        return None;
    }
    custom_masks().read().ok().and_then(|registry| registry.get(name).cloned())
}

/// Locale for date formatting: Babel always uses the Gregorian calendar,
/// while CLDR defaults to the Buddhist (th-TH) or Persian (fa-IR) calendar.
fn gregorian_locale(normalized: &str) -> Result<Locale> {
    let tag = if normalized.contains("-u-") {
        format!("{normalized}-ca-gregory-nu-latn")
    } else {
        format!("{normalized}-u-ca-gregory-nu-latn")
    };
    Locale::try_from_str(&tag).map_err(|_| Error::option_field("locale", format!("Unknown locale: {normalized:?}")))
}

/// Format a date with the locale's medium style.
#[allow(dead_code)] // convenience entry point kept for tests and internal callers
pub fn format_date(date: NaiveDate, locale: &str) -> Result<String> {
    let normalized = normalize_locale(locale)?;
    format_date_normalized(date, &normalized)
}

fn format_date_normalized(date: NaiveDate, normalized: &str) -> Result<String> {
    if normalized == "ko-KR" {
        return Ok(format!("{}. {}. {}.", date.year(), date.month(), date.day()));
    }
    let icu_locale = gregorian_locale(normalized)?;
    let field_set = fieldsets::YMD::medium();
    let formatter = DateTimeFormatter::try_new(icu_locale.into(), field_set)
        .map_err(|_| Error::option_field("locale", format!("Unknown locale: {normalized:?}")))?;
    let date = IcuDate::try_new_iso(date.year(), date.month() as u8, date.day() as u8)
        .map_err(|_| Error::option_field("locale", "Invalid date"))?;
    let rendered = formatter.format(&date).write_to_string().to_string();
    if normalized == "en-IN" {
        // Babel prints the day without a leading zero.
        if let Some(rest) = rendered.strip_prefix('0') {
            return Ok(rest.to_string());
        }
    }
    Ok(rendered)
}

/// Format a datetime using its date part (Babel's `format_date` behavior).
#[allow(dead_code)] // convenience entry point kept for tests and internal callers
pub fn format_datetime(value: &chrono::DateTime<chrono::FixedOffset>, locale: &str) -> Result<String> {
    format_date(value.date_naive(), locale)
}

/// Fully normalized footnote.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Footnote {
    /// Explicit or automatic mark.
    pub mark: Option<String>,
    /// Footnote text.
    pub text: String,
}

impl Footnote {
    /// Create a footnote without an explicit mark.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            mark: None,
            text: text.into(),
        }
    }

    /// Set an explicit footnote mark.
    pub fn with_mark(mut self, mark: impl Into<String>) -> Self {
        self.mark = Some(mark.into());
        self
    }

    /// Encode as a `mark`/`text` object.
    pub fn to_value(&self) -> Value {
        let mut object = IndexMap::new();
        object.insert("mark".to_string(), self.mark.clone().map(Value::String).unwrap_or(Value::Null));
        object.insert("text".to_string(), Value::String(self.text.clone()));
        Value::Object(object)
    }
}

/// Normalize a string or `{mark, text}` footnote definition.
pub fn normalize_footnote(spec: &Value, where_: &str) -> Result<Footnote> {
    match spec {
        Value::String(text) => {
            if text.is_empty() {
                return Err(Error::option_field(where_, format!("Invalid empty footnote for {where_}")));
            }
            Ok(Footnote {
                mark: None,
                text: text.clone(),
            })
        }
        Value::Object(object) => {
            let unknown: Vec<&String> = object.keys().filter(|key| !matches!(key.as_str(), "mark" | "text")).collect();
            if !unknown.is_empty() {
                return Err(Error::option_field(
                    where_,
                    format!("Invalid footnote keys {unknown:?} for {where_}"),
                ));
            }
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .ok_or_else(|| Error::option_field(where_, format!("Invalid footnote text for {where_}")))?;
            let mark = match object.get("mark") {
                None | Some(Value::Null) => None,
                Some(Value::String(mark)) if !mark.is_empty() => Some(mark.clone()),
                Some(_) => return Err(Error::option_field(where_, format!("Invalid footnote mark for {where_}"))),
            };
            Ok(Footnote {
                mark,
                text: text.to_string(),
            })
        }
        _ => Err(Error::option_field(
            where_,
            format!("Invalid footnote for {where_} (need text or {{mark, text}})"),
        )),
    }
}

/// Assign a footnote mark to a single normalized field/item object.
pub fn assign_footnote_mark(value: &mut Value, state: &mut FootnoteState) -> Result<()> {
    let mut item = std::mem::replace(value, Value::Null);
    assign_footnote_marks(std::slice::from_mut(&mut item), state)?;
    *value = item;
    Ok(())
}

/// Footnote numbering state shared across a report/section.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct FootnoteState {
    /// Marks already used.
    pub used: HashSet<String>,
    /// Text-to-mark assignments for shared notes.
    pub by_text: HashMap<String, String>,
    /// Next automatic mark index.
    pub auto: usize,
}

/// Fill auto marks (`*†‡§‖¶` then numbers) in a normalized field list.
pub fn assign_footnote_marks(fields: &mut [Value], state: &mut FootnoteState) -> Result<()> {
    for field in fields {
        let Some(object) = field.as_object_mut() else {
            continue;
        };
        let Some(note) = object.get_mut("footnote").and_then(Value::as_object_mut) else {
            continue;
        };
        let text = note.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
        if text.is_empty() {
            continue;
        }
        let explicit = note.get("mark").and_then(Value::as_str).map(str::to_string);
        let mark = if let Some(mark) = state.by_text.get(&text) {
            if explicit.as_ref().is_some_and(|explicit| explicit != mark) {
                return Err(Error::option_field("footnote", "Conflicting footnote marks for the same note"));
            }
            mark.clone()
        } else {
            let mark = match explicit {
                Some(mark) => {
                    if state.used.contains(&mark) {
                        return Err(Error::option_field("footnote", "Duplicate footnote mark for different notes"));
                    }
                    mark
                }
                None => loop {
                    let index = state.auto;
                    let candidate = if index < FOOTNOTE_MARKS.len() {
                        FOOTNOTE_MARKS[index].to_string()
                    } else {
                        (index - FOOTNOTE_MARKS.len() + 1).to_string()
                    };
                    state.auto += 1;
                    if !state.used.contains(&candidate) {
                        break candidate;
                    }
                },
            };
            state.by_text.insert(text, mark.clone());
            mark
        };
        state.used.insert(mark.clone());
        note.insert("mark".to_string(), Value::String(mark));
    }
    Ok(())
}

/// Validated `color_scale` gradient endpoints.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ColorScale {
    /// Minimum endpoint color.
    pub min: String,
    /// Maximum endpoint color.
    pub max: String,
}

impl ColorScale {
    /// Create a validated color scale from its endpoints.
    pub fn new(min: impl Into<String>, max: impl Into<String>) -> Self {
        Self {
            min: min.into(),
            max: max.into(),
        }
    }

    /// Encode as a `min`/`max` object.
    pub fn to_value(&self) -> Value {
        let mut object = IndexMap::new();
        object.insert("min".to_string(), Value::String(self.min.clone()));
        object.insert("max".to_string(), Value::String(self.max.clone()));
        Value::Object(object)
    }
}

fn parse_hex_color(spec: &Value, where_: &str) -> Result<(u8, u8, u8)> {
    let Some(text) = spec.as_str() else {
        return Err(Error::option_field(
            where_,
            format!("Invalid color for {where_} (need #rrggbb): {spec:?}"),
        ));
    };
    let Some(hex) = text.strip_prefix('#') else {
        return Err(Error::option_field(
            where_,
            format!("Invalid color for {where_} (need #rrggbb): {spec:?}"),
        ));
    };
    let hex = if hex.len() == 3 {
        hex.chars().flat_map(|ch| [ch, ch]).collect::<String>()
    } else {
        hex.to_string()
    };
    if hex.len() != 6 {
        return Err(Error::option_field(
            where_,
            format!("Invalid color for {where_} (need #rrggbb): {spec:?}"),
        ));
    }
    let parse = |value: &str| u8::from_str_radix(value, 16).ok();
    let red = parse(&hex[0..2]);
    let green = parse(&hex[2..4]);
    let blue = parse(&hex[4..6]);
    match (red, green, blue) {
        (Some(red), Some(green), Some(blue)) => Ok((red, green, blue)),
        _ => Err(Error::option_field(
            where_,
            format!("Invalid color for {where_} (need #rrggbb): {spec:?}"),
        )),
    }
}

/// Normalize and validate a `color_scale` definition.
pub fn normalize_color_scale(spec: &Value, where_: &str) -> Result<ColorScale> {
    let Some(object) = spec.as_object() else {
        return Err(Error::option_field(
            where_,
            format!("Invalid color_scale for {where_} (need {{min, max}} colors): {spec:?}"),
        ));
    };
    let unknown = object.keys().any(|key| !matches!(key.as_str(), "min" | "max"));
    if unknown || !object.contains_key("min") || !object.contains_key("max") {
        return Err(Error::option_field(
            where_,
            format!("Invalid color_scale for {where_} (need {{min, max}} colors): {spec:?}"),
        ));
    }
    parse_hex_color(object.get("min").unwrap_or(&Value::Null), where_)?;
    parse_hex_color(object.get("max").unwrap_or(&Value::Null), where_)?;
    Ok(ColorScale {
        min: object.get("min").and_then(Value::as_str).unwrap_or("#000000").to_string(),
        max: object.get("max").and_then(Value::as_str).unwrap_or("#FFFFFF").to_string(),
    })
}

/// Interpolate a `#rrggbb` fill between min/max colors (clamped).
pub fn color_scale_fill(value: f64, low: f64, high: f64, min_color: &str, max_color: &str) -> String {
    let low_rgb = parse_hex_color(&Value::String(min_color.to_string()), "color_scale").unwrap_or((0, 0, 0));
    let high_rgb = parse_hex_color(&Value::String(max_color.to_string()), "color_scale").unwrap_or((255, 255, 255));
    let t = if high == low {
        0.5
    } else {
        ((value - low) / (high - low)).clamp(0.0, 1.0)
    };
    let mix = |low: u8, high: u8| (low as f64 + (high as f64 - low as f64) * t).round_ties_even().clamp(0.0, 255.0) as u8;
    format!(
        "#{:02X}{:02X}{:02X}",
        mix(low_rgb.0, high_rgb.0),
        mix(low_rgb.1, high_rgb.1),
        mix(low_rgb.2, high_rgb.2)
    )
}

/// Unicode block-art nanoplot (text-safe fallback for CSV/XLSX).
pub fn sparkline_text(value: &Value) -> String {
    let numbers = charts::spark_numbers(value);
    if numbers.is_empty() {
        return String::new();
    }
    let lo = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if (hi - lo) == 0.0 { 1.0 } else { hi - lo };
    numbers
        .iter()
        .map(|value| {
            let index = 1 + ((value - lo) / span * 7.0).floor() as usize;
            SPARK_BLOCKS[index.min(SPARK_BLOCKS.len() - 1)]
        })
        .collect()
}

fn rule_repr(rule: &IndexMap<String, Value>) -> String {
    pyops::py_str(&Value::Object(rule.clone()))
}

/// Match a value against every comparison operator in the rule (AND).
pub fn match_rule(value: &Value, rule: &IndexMap<String, Value>) -> Result<bool> {
    let mut matched = false;
    for op in CONDITION_OPS {
        let Some(expected) = rule.get(op) else {
            continue;
        };
        matched = true;
        let ok = match op {
            "equals" => pyops::py_eq(value, expected),
            "not_equals" => !pyops::py_eq(value, expected),
            "in" => pyops::py_membership(value, expected).unwrap_or(false),
            "not_in" => !pyops::py_membership(value, expected).unwrap_or(false),
            "is_null" => value.is_null(),
            "not_null" => !value.is_null(),
            "between" => {
                let Some(pair) = expected.as_array() else {
                    return Err(Error::option_field(
                        "cell_rules",
                        format!("'between' needs a [lo, hi] pair: {}", rule_repr(rule)),
                    ));
                };
                if pair.len() != 2 {
                    return Err(Error::option_field(
                        "cell_rules",
                        format!("'between' needs a [lo, hi] pair: {}", rule_repr(rule)),
                    ));
                }
                match (pyops::py_cmp(&pair[0], value), pyops::py_cmp(value, &pair[1])) {
                    (Some(low), Some(high)) => low != std::cmp::Ordering::Greater && high != std::cmp::Ordering::Greater,
                    _ => false,
                }
            }
            "contains" => {
                let Some(needle) = expected.as_str() else {
                    return Err(Error::option_field(
                        "cell_rules",
                        format!("'contains' needs a string needle: {}", rule_repr(rule)),
                    ));
                };
                !value.is_null() && pyops::py_str(value).contains(needle)
            }
            "gt" | "gte" | "lt" | "lte" => match pyops::py_cmp(value, expected) {
                Some(ordering) => match op {
                    "gt" => ordering == std::cmp::Ordering::Greater,
                    "gte" => ordering != std::cmp::Ordering::Less,
                    "lt" => ordering == std::cmp::Ordering::Less,
                    _ => ordering != std::cmp::Ordering::Greater,
                },
                None => false,
            },
            _ => false,
        };
        if !ok {
            return Ok(false);
        }
    }
    if !matched {
        return Err(Error::option_field(
            "cell_rules",
            format!("Rule has no known operator: {}", rule_repr(rule)),
        ));
    }
    Ok(true)
}

/// First matching `cell_rules` entry as a style.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct CellStyle {
    /// Foreground color.
    pub color: Option<String>,
    /// Background color.
    pub background: Option<String>,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
}

/// Resolve the first matching `cell_rules` entry for a field.
pub fn cell_style_dict(value: &Value, field_def: &Value) -> Result<CellStyle> {
    let Some(field) = field_def.as_object() else {
        return Ok(CellStyle::default());
    };
    let Some(rules) = field.get("cell_rules").and_then(Value::as_array) else {
        return Ok(CellStyle::default());
    };
    for rule in rules {
        let Some(rule) = rule.as_object() else {
            return Err(Error::option_field(
                "cell_rules",
                format!("Invalid cell rule (must be an object): {rule:?}"),
            ));
        };
        let unknown: Vec<&String> = rule
            .keys()
            .filter(|key| !CONDITION_OPS.contains(&key.as_str()) && !STYLE_KEYS.contains(&key.as_str()))
            .collect();
        if !unknown.is_empty() {
            return Err(Error::option_field(
                "cell_rules",
                format!("Invalid cell rule keys {unknown:?}: {}", rule_repr(rule)),
            ));
        }
        let has_condition = CONDITION_OPS.iter().any(|op| rule.contains_key(*op));
        if !has_condition || match_rule(value, rule)? {
            return Ok(CellStyle {
                color: rule.get("color").and_then(Value::as_str).map(str::to_string),
                background: rule.get("background").and_then(Value::as_str).map(str::to_string),
                bold: rule.get("bold").is_some_and(Value::truthy),
                italic: rule.get("italic").is_some_and(Value::truthy),
            });
        }
    }
    Ok(CellStyle::default())
}

/// Gradient fill for `color_scale` fields with a `color_domain`.
pub fn scale_fill(value: &Value, field_def: &Value) -> Option<String> {
    let field = field_def.as_object()?;
    let scale = field.get("color_scale")?.as_object()?;
    let domain = field.get("color_domain")?.as_array()?;
    if domain.len() != 2 || matches!(value, Value::Bool(_)) {
        return None;
    }
    let number = pyops::py_float(value).ok()?;
    let low = pyops::py_float(&domain[0]).ok()?;
    let high = pyops::py_float(&domain[1]).ok()?;
    let min = scale.get("min")?.as_str()?;
    let max = scale.get("max")?.as_str()?;
    Some(color_scale_fill(number, low, high, min, max))
}

/// First matching `cell_rules` entry as inline CSS.
pub fn cell_style(value: &Value, field_def: &Value) -> Result<String> {
    let style = cell_style_dict(value, field_def)?;
    let mut parts = Vec::new();
    if let Some(color) = style.color {
        parts.push(format!("color:{color}"));
    }
    if let Some(background) = style.background.or_else(|| scale_fill(value, field_def)) {
        parts.push(format!("background:{background}"));
    }
    if style.bold {
        parts.push("font-weight:bold".to_string());
    }
    if style.italic {
        parts.push("font-style:italic".to_string());
    }
    Ok(parts.join(";"))
}

/// Decide column visibility (`visible` / `visible_when` with any/all scope).
pub fn field_visible(field_def: &Value, rows: &[Value]) -> Result<bool> {
    let Some(field) = field_def.as_object() else {
        return Ok(true);
    };
    if field.get("visible").and_then(Value::as_bool) == Some(false) {
        return Ok(false);
    }
    let Some(condition) = field.get("visible_when").filter(|value| value.truthy()) else {
        return Ok(true);
    };
    let condition_value = condition.clone();
    let Some(condition) = condition.as_object() else {
        return Err(Error::option_field(
            "visible_when",
            format!("Invalid visible_when condition: {}", pyops::py_str(condition)),
        ));
    };
    let Some(field_name) = condition.get("field").and_then(Value::as_str) else {
        return Err(Error::option_field(
            "visible_when",
            format!("Invalid visible_when condition: {}", pyops::py_str(&condition_value)),
        ));
    };
    let scope = condition.get("scope").and_then(Value::as_str).unwrap_or("any");
    if !matches!(scope, "any" | "all") {
        return Err(Error::option_field(
            "visible_when",
            format!("Invalid visible_when scope: {scope:?}"),
        ));
    }
    let mut matches = Vec::new();
    for row in rows {
        if row.is_object() {
            matches.push(match_rule(row.get(field_name).unwrap_or(&Value::Null), condition)?);
        }
    }
    Ok(if scope == "any" {
        matches.iter().any(|matched| *matched)
    } else {
        matches.iter().all(|matched| *matched)
    })
}

/// Mapped display text via `substitutions`/`missing_text`, else `None`.
pub fn field_text(value: &Value, field: Option<&Value>) -> Result<Option<String>> {
    let Some(field) = field.and_then(Value::as_object) else {
        return Ok(None);
    };
    if let Some(substitutions) = field.get("substitutions") {
        let Some(substitutions) = substitutions.as_object() else {
            return Err(Error::option_field(
                "substitutions",
                format!("Invalid substitutions (must be an object): {substitutions:?}"),
            ));
        };
        if let Value::String(key) = value {
            if let Some(mapped) = substitutions.get(key) {
                return Ok(Some(pyops::py_str(mapped)));
            }
        }
        if !value.is_null() {
            let key = pyops::py_str(value);
            if let Some(mapped) = substitutions.get(&key) {
                return Ok(Some(pyops::py_str(mapped)));
            }
        }
    }
    if value.is_null() {
        if let Some(missing) = field.get("missing_text") {
            return Ok(Some(if missing.is_null() { String::new() } else { pyops::py_str(missing) }));
        }
    }
    Ok(None)
}

/// Render a Java-style literal number (`#,##0.00`) or date (`MM/yy`) pattern.
///
/// This is a documented subset of `DecimalFormat`/`SimpleDateFormat`: the
/// pattern's own `.` and `,` are the decimal and grouping symbols, and date
/// month names are English.
fn format_literal_pattern(
    value: &Value,
    pattern: &str,
    rounding: Option<rust_decimal::RoundingStrategy>,
    normalized_locale: &str,
) -> Option<String> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return None;
    }
    if pattern.contains(['#', '0']) {
        return format_number_pattern(value, pattern, rounding, normalized_locale);
    }
    if ["yyyy", "yy", "MM", "dd", "HH", "mm", "ss"]
        .iter()
        .any(|token| pattern.contains(token))
    {
        return format_date_pattern(value, pattern);
    }
    None
}

fn format_number_pattern(
    value: &Value,
    pattern: &str,
    rounding: Option<rust_decimal::RoundingStrategy>,
    normalized_locale: &str,
) -> Option<String> {
    let number = match value {
        Value::Int(number) => rust_decimal::Decimal::from(*number),
        Value::UInt(number) => rust_decimal::Decimal::from(*number),
        Value::Decimal(number) => *number,
        Value::Float(number) => number.to_string().parse().ok()?,
        _ => return None,
    };
    let (positive, negative) = match pattern.split_once(';') {
        Some((positive, negative)) => (positive, Some(negative)),
        None => (pattern, None),
    };
    let formatted = layout_number(number.abs(), positive, rounding, normalized_locale)?;
    if number.is_sign_negative() && !number.is_zero() {
        return Some(match negative {
            Some(pattern) => layout_number(number.abs(), pattern, rounding, normalized_locale)?,
            None => format!("-{formatted}"),
        });
    }
    Some(formatted)
}

fn layout_number(
    number: rust_decimal::Decimal,
    pattern: &str,
    rounding: Option<rust_decimal::RoundingStrategy>,
    normalized_locale: &str,
) -> Option<String> {
    use rust_decimal::RoundingStrategy;
    let mut prefix = String::new();
    let mut suffix = String::new();
    let mut integer_min = 0usize;
    let mut integer_max = 0usize;
    let mut fraction_min = 0usize;
    let mut fraction_max = 0usize;
    let mut group = 0usize;
    let mut has_group = false;
    let mut digits_since_group = 0usize;
    let mut started = false;
    let mut after_point = false;
    for ch in pattern.chars() {
        match ch {
            '#' | '0' => {
                started = true;
                if after_point {
                    fraction_max += 1;
                    if ch == '0' {
                        fraction_min += 1;
                    }
                } else {
                    integer_max += 1;
                    digits_since_group += 1;
                    if ch == '0' {
                        integer_min += 1;
                    }
                }
            }
            '.' if started => after_point = true,
            ',' if started => {
                has_group = true;
                digits_since_group = 0;
            }
            other if !started => prefix.push(other),
            other => suffix.push(other),
        }
    }
    if integer_max == 0 && fraction_max == 0 {
        return None;
    }
    if has_group {
        group = digits_since_group;
    }
    let percent = prefix.contains('%') || suffix.contains('%');
    let scaled = if percent {
        number * rust_decimal::Decimal::from(100)
    } else {
        number
    };
    let rounded = scaled.round_dp_with_strategy(fraction_max as u32, rounding.unwrap_or(RoundingStrategy::MidpointNearestEven));
    let text = format!("{rounded:.fraction_max$}");
    let (integer, mut fraction) = match text.split_once('.') {
        Some((integer, fraction)) => (integer.to_string(), fraction.to_string()),
        None => (text, String::new()),
    };
    let (group_symbol, decimal_symbol) = locale_separators(normalized_locale);
    let integer = format!("{}{}", "0".repeat(integer_min.saturating_sub(integer.len())), integer);
    let grouped = if group == 0 {
        integer
    } else {
        let chars: Vec<char> = integer.chars().collect();
        let mut grouped = String::new();
        for (index, ch) in chars.iter().enumerate() {
            if index > 0 && (chars.len() - index).is_multiple_of(group) {
                grouped.push_str(group_symbol);
            }
            grouped.push(*ch);
        }
        grouped
    };
    while fraction.len() > fraction_min && fraction.ends_with('0') {
        fraction.pop();
    }
    let fraction = if fraction.is_empty() {
        String::new()
    } else {
        format!("{decimal_symbol}{fraction}")
    };
    Some(format!("{prefix}{grouped}{fraction}{suffix}"))
}

fn format_date_pattern(value: &Value, pattern: &str) -> Option<String> {
    let naive = match value {
        Value::Date(date) => date.and_hms_opt(0, 0, 0)?,
        Value::DateTime(datetime) => datetime.naive_local(),
        _ => return None,
    };
    let chars: Vec<char> = pattern.chars().collect();
    let mut chrono_pattern = String::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        let mut length = 1;
        while index + length < chars.len() && chars[index + length] == ch {
            length += 1;
        }
        let token: String = chars[index..index + length].iter().collect();
        let mapped = match token.as_str() {
            "yyyy" => Some("%Y"),
            "yy" => Some("%y"),
            "MMMM" => Some("%B"),
            "MMM" => Some("%b"),
            "MM" => Some("%m"),
            "M" => Some("%-m"),
            "dd" => Some("%d"),
            "d" => Some("%-d"),
            "HH" => Some("%H"),
            "H" => Some("%-H"),
            "hh" => Some("%I"),
            "h" => Some("%-I"),
            "mm" => Some("%M"),
            "ss" => Some("%S"),
            "a" => Some("%p"),
            _ => None,
        };
        match mapped {
            Some(mapped) => chrono_pattern.push_str(mapped),
            None => {
                for ch in token.chars() {
                    if ch == '%' {
                        chrono_pattern.push('%');
                    }
                    chrono_pattern.push(ch);
                }
            }
        }
        index += length;
    }
    Some(naive.format(&chrono_pattern).to_string())
}

const ROUNDING_MODES: [&str; 7] = ["ceiling", "down", "floor", "half_down", "half_even", "half_up", "up"];

fn parse_rounding(field: Option<&Value>) -> Result<Option<&'static str>> {
    let Some(value) = field
        .and_then(Value::as_object)
        .and_then(|object| object.get("rounding"))
        .filter(|value| !value.is_null())
    else {
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(Error::option_field(
            "rounding",
            format!(
                "Unknown rounding mode: {} (expected one of {ROUNDING_MODES:?})",
                pyops::py_repr(value)
            ),
        ));
    };
    match text {
        "ceiling" => Ok(Some("ceiling")),
        "down" => Ok(Some("down")),
        "floor" => Ok(Some("floor")),
        "half_down" => Ok(Some("half_down")),
        "half_even" => Ok(Some("half_even")),
        "half_up" => Ok(Some("half_up")),
        "up" => Ok(Some("up")),
        other => Err(Error::option_field(
            "rounding",
            format!("Unknown rounding mode: {other:?} (expected one of {ROUNDING_MODES:?})"),
        )),
    }
}

fn rounding_strategy(mode: &str) -> rust_decimal::RoundingStrategy {
    use rust_decimal::RoundingStrategy;
    match mode {
        "half_up" => RoundingStrategy::MidpointAwayFromZero,
        "half_down" => RoundingStrategy::MidpointTowardZero,
        "up" => RoundingStrategy::AwayFromZero,
        "down" => RoundingStrategy::ToZero,
        "ceiling" => RoundingStrategy::ToPositiveInfinity,
        "floor" => RoundingStrategy::ToNegativeInfinity,
        _ => RoundingStrategy::MidpointNearestEven,
    }
}

fn decimal_from_float(value: f64) -> Option<rust_decimal::Decimal> {
    pyops::py_float_str(value).parse::<rust_decimal::Decimal>().ok()
}

fn round_decimal(decimal: rust_decimal::Decimal, decimals: u32, mode: &str) -> rust_decimal::Decimal {
    // Babel quantizes the absolute value and reapplies the sign (so ceiling
    // and floor behave like away-from-zero/toward-zero for negative numbers).
    let negative = decimal.is_sign_negative();
    let rounded = decimal.abs().round_dp_with_strategy(decimals, rounding_strategy(mode));
    if negative {
        -rounded
    } else {
        rounded
    }
}

fn round_f64(value: f64, decimals: u32, mode: &str) -> f64 {
    let Some(decimal) = decimal_from_float(value) else {
        return value;
    };
    round_decimal(decimal, decimals, mode).to_string().parse::<f64>().unwrap_or(value)
}

fn round_scaled_f64(value: f64, factor: f64, decimals: u32, mode: &str) -> f64 {
    let Some(decimal) = decimal_from_float(value) else {
        return value * factor;
    };
    let Some(factor_decimal) = decimal_from_float(factor) else {
        return value * factor;
    };
    round_decimal(decimal * factor_decimal, decimals, mode)
        .to_string()
        .parse::<f64>()
        .unwrap_or(value * factor)
}

/// Format a value according to the mask and locale.
pub fn format_value(value: &Value, format_mask: &str, locale: &str, currency: Option<&str>, field: Option<&Value>) -> Result<String> {
    if let Some(mapped) = field_text(value, field)? {
        return Ok(mapped);
    }
    if value.is_null() {
        return Ok(String::new());
    }
    if format_mask == "sparkline" {
        let options = field.and_then(Value::as_object);
        let kind = options
            .and_then(|options| options.get("spark_kind"))
            .and_then(Value::as_str)
            .unwrap_or("line");
        let color = options
            .and_then(|options| options.get("spark_color"))
            .and_then(Value::as_str)
            .unwrap_or("#0A2F46");
        return charts::sparkline(value, kind, 96, 28, color);
    }
    let normalized = normalize_locale(locale)?;
    let rounding = parse_rounding(field)?;
    let strategy = rounding.map(rounding_strategy);
    match format_mask {
        "str" => Ok(pyops::py_str(value)),
        "int" => match pyops::py_int(value) {
            Ok(value) => format_number_normalized(value as f64, 0, &normalized),
            Err(_) => Ok(pyops::py_str(value)),
        },
        "float" => match pyops::py_float(value) {
            Ok(mut value) => {
                if let Some(mode) = rounding {
                    value = round_f64(value, 2, mode);
                }
                format_number_normalized(value, 2, &normalized)
            }
            Err(_) => Ok(pyops::py_str(value)),
        },
        "percent" => match pyops::py_float(value) {
            Ok(value) => match rounding {
                Some(mode) => Ok(format!(
                    "{}%",
                    format_number_normalized(round_scaled_f64(value, 100.0, 2, mode), 2, &normalized)?
                )),
                None => format_percent_normalized(value, &normalized),
            },
            Err(_) => Ok(pyops::py_str(value)),
        },
        "currency" => match pyops::py_float(value) {
            Ok(mut value) => {
                let code = match currency.filter(|code| !code.is_empty()) {
                    Some(code) => code.to_string(),
                    None => default_currency(&normalized)?,
                };
                if let Some(mode) = rounding {
                    let decimals = currency_decimals(&code.to_ascii_uppercase());
                    value = round_f64(value, decimals as u32, mode);
                }
                format_currency_normalized(value, &code, &normalized)
            }
            Err(_) => Ok(pyops::py_str(value)),
        },
        "bool" => {
            let truthy = match value {
                Value::String(text) => matches!(
                    text.trim().to_lowercase().as_str(),
                    "true" | "yes" | "y" | "1" | "sim" | "ja" | "oui" | "sí" | "si"
                ),
                other => other.truthy(),
            };
            Ok(if truthy {
                localized_label(locale, "yes")
            } else {
                localized_label(locale, "no")
            }
            .to_string())
        }
        "date" => match value {
            Value::Date(date) => format_date_normalized(*date, &normalized),
            Value::DateTime(datetime) => format_date_normalized(datetime.date_naive(), &normalized),
            other => Ok(pyops::py_str(other)),
        },
        _ => {
            if let Some(formatter) = registered_mask(format_mask) {
                return Ok(formatter(value, field));
            }
            match format_literal_pattern(value, format_mask, strategy, &normalized) {
                Some(text) => Ok(text),
                None => Ok(pyops::py_str(value)),
            }
        }
    }
}

/// A formatter bound to a payload's locale and currency.
///
/// Mirrors the Python reference's `formatter_for(meta)` helper and its
/// `markdown=True` binding: when the field definition sets `markdown: true`,
/// [`format`](Self::format) renders the safe Markdown subset for HTML cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatter {
    locale: String,
    currency: Option<String>,
}

impl Formatter {
    /// Create a formatter for `locale` with no currency override.
    pub fn new(locale: impl Into<String>) -> Self {
        Self {
            locale: locale.into(),
            currency: None,
        }
    }

    /// Set the currency override (ISO code such as `USD` or `EUR`).
    pub fn with_currency(mut self, currency: impl Into<String>) -> Self {
        self.currency = Some(currency.into());
        self
    }

    /// The bound locale.
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// The bound currency override, when present.
    pub fn currency(&self) -> Option<&str> {
        self.currency.as_deref()
    }

    /// Format a value using the bound locale/currency.
    pub fn format(&self, value: &Value, format_mask: &str, field: Option<&Value>) -> Result<String> {
        let text = format_value(value, format_mask, &self.locale, self.currency.as_deref(), field)?;
        let markdown = field.and_then(|field| field.get("markdown")).and_then(Value::as_bool) == Some(true);
        Ok(if markdown { markdown_html(&text) } else { text })
    }
}

/// Build a [`Formatter`] bound to a payload's `meta.locale` and
/// `meta.currency`, mirroring the Python reference's `formatter_for(meta)`.
pub fn formatter_for(meta: &Value) -> Formatter {
    let locale = meta.get("locale").and_then(Value::as_str).unwrap_or("pt-BR");
    let formatter = Formatter::new(locale);
    match meta.get("currency").and_then(Value::as_str) {
        Some(currency) => formatter.with_currency(currency),
        None => formatter,
    }
}

/// Normalize a raw field definition with defaults (label=name, alignment=left).
pub fn format_field(name: &str, field_def: &IndexMap<String, Value>) -> Result<Value> {
    let mut out = IndexMap::new();
    out.insert("name".to_string(), Value::String(name.to_string()));
    out.insert(
        "label".to_string(),
        field_def.get("label").cloned().unwrap_or_else(|| Value::String(name.to_string())),
    );
    out.insert(
        "format_mask".to_string(),
        Value::String(field_def.get("format_mask").map(pyops::py_str).unwrap_or_else(|| "str".to_string())),
    );
    out.insert(
        "alignment".to_string(),
        Value::String(field_def.get("alignment").map(pyops::py_str).unwrap_or_else(|| "left".to_string())),
    );
    if let Some(value) = field_def.get("aggregate") {
        let Some(aggregate) = value.as_str().filter(|aggregate| crate::layout::AGGREGATIONS.contains(aggregate)) else {
            return Err(Error::option_field(
                name,
                format!(
                    "Invalid aggregate for field {name:?} (expected one of {:?}): {}",
                    crate::layout::AGGREGATIONS,
                    pyops::py_repr(value)
                ),
            ));
        };
        out.insert("aggregate".to_string(), Value::String(aggregate.to_string()));
    }
    if field_def.get("cell_rules").is_some_and(|value| value.truthy()) {
        out.insert(
            "cell_rules".to_string(),
            field_def.get("cell_rules").cloned().unwrap_or(Value::Null),
        );
    }
    if let Some(value) = field_def.get("missing_text") {
        out.insert("missing_text".to_string(), value.clone());
    }
    if let Some(value) = field_def.get("substitutions") {
        out.insert("substitutions".to_string(), value.clone());
    }
    if let Some(value) = field_def.get("footnote") {
        let footnote = normalize_footnote(value, &format!("field {name:?}"))?;
        out.insert("footnote".to_string(), footnote.to_value());
    }
    if let Some(value) = field_def.get("footnote_mark") {
        out.insert("footnote_mark".to_string(), value.clone());
    }
    if let Some(value) = field_def.get("color_scale") {
        let scale = normalize_color_scale(value, &format!("field {name:?}"))?;
        out.insert("color_scale".to_string(), scale.to_value());
    }
    if let Some(value) = field_def.get("data_bar") {
        let Some(flag) = value.as_bool() else {
            return Err(Error::option_field(
                name,
                format!("Invalid data_bar for field {name:?} (must be true/false): {value:?}"),
            ));
        };
        out.insert("data_bar".to_string(), Value::Bool(flag));
    }
    if let Some(value) = field_def.get("width") {
        let width = normalize_column_width(value, &format!("field {name:?} width"))
            .map_err(|error| Error::option_field(name, error.to_string()))?;
        out.insert("width".to_string(), Value::String(width));
    }
    if let Some(value) = field_def.get("validation") {
        let validation = normalize_validation(value, &format!("field {name:?} validation"))
            .map_err(|error| Error::option_field(name, error.to_string()))?;
        out.insert("validation".to_string(), validation);
    }
    if let Some(value) = field_def.get("spanner") {
        let Some(spanner) = value.as_str().map(str::trim).filter(|spanner| !spanner.is_empty()) else {
            return Err(Error::option_field(
                name,
                format!(
                    "Invalid spanner for field {name:?} (must be a non-empty string): {}",
                    pyops::py_repr(value)
                ),
            ));
        };
        out.insert("spanner".to_string(), Value::String(spanner.to_string()));
    }
    for key in ["tooltip", "tooltip_field"] {
        if let Some(value) = field_def.get(key) {
            let Some(tooltip) = value.as_str().map(str::trim).filter(|tooltip| !tooltip.is_empty()) else {
                return Err(Error::option_field(
                    name,
                    format!(
                        "Invalid {key} for field {name:?} (must be a non-empty string): {}",
                        pyops::py_repr(value)
                    ),
                ));
            };
            out.insert(key.to_string(), Value::String(tooltip.to_string()));
        }
    }
    if let Some(value) = field_def.get("spark_native") {
        let Some(flag) = value.as_bool() else {
            return Err(Error::option_field(
                name,
                format!("Invalid spark_native for field {name:?} (must be true/false): {value:?}"),
            ));
        };
        out.insert("spark_native".to_string(), Value::Bool(flag));
    }
    for key in ["markdown", "hide_if_missing", "decimal"] {
        if let Some(value) = field_def.get(key) {
            let Some(flag) = value.as_bool() else {
                return Err(Error::option_field(
                    name,
                    format!("Invalid {key} for field {name:?} (must be true/false): {}", pyops::py_repr(value)),
                ));
            };
            out.insert(key.to_string(), Value::Bool(flag));
        }
    }
    if let Some(value) = field_def.get("rounding") {
        let Some(mode) = value.as_str().filter(|mode| ROUNDING_MODES.contains(mode)) else {
            return Err(Error::option_field(
                name,
                format!(
                    "Invalid rounding for field {name:?} (expected one of {ROUNDING_MODES:?}): {}",
                    pyops::py_repr(value)
                ),
            ));
        };
        out.insert("rounding".to_string(), Value::String(mode.to_string()));
    }
    Ok(Value::Object(out))
}

static MARKDOWN_BOLD: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?s)\*\*(.+?)\*\*").expect("valid markdown bold regex"));
static MARKDOWN_ITALIC: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?s)\*(.+?)\*").expect("valid markdown italic regex"));
static MARKDOWN_CODE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?s)`(.+?)`").expect("valid markdown code regex"));

/// Render the safe Markdown subset (`**bold**`, `*italic*`, `` `code` ``) for
/// HTML cells: the text is HTML-escaped before the fixed tag substitutions.
pub(crate) fn markdown_html(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;");
    let bold = MARKDOWN_BOLD.replace_all(&escaped, "<strong>$1</strong>");
    let italic = MARKDOWN_ITALIC.replace_all(&bold, "<em>$1</em>");
    let code = MARKDOWN_CODE.replace_all(&italic, "<code>$1</code>");
    code.into_owned()
}

/// Validate row-level style rules (`[{field, operator(s), style}]`).
pub fn normalize_row_rules(spec: Option<&Value>, context: &str) -> Result<Vec<Value>> {
    let Some(spec) = spec.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let Some(rules) = spec.as_array() else {
        return Err(Error::option_field(
            context,
            format!("Invalid {context} (must be a list): {spec:?}"),
        ));
    };
    let mut out = Vec::with_capacity(rules.len());
    for rule in rules {
        let Some(object) = rule.as_object() else {
            return Err(Error::option_field(
                context,
                format!("Invalid {context} entry (must be an object): {rule:?}"),
            ));
        };
        if let Some(unknown) = object
            .keys()
            .find(|key| !CONDITION_OPS.contains(&key.as_str()) && !STYLE_KEYS.contains(&key.as_str()) && key.as_str() != "field")
        {
            return Err(Error::option_field(context, format!("Invalid {context} key {unknown:?}: {rule:?}")));
        }
        let Some(field) = object
            .get("field")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|field| !field.is_empty())
        else {
            return Err(Error::option_field(context, format!("Invalid {context} field: {rule:?}")));
        };
        if !CONDITION_OPS.iter().any(|op| object.contains_key(*op)) {
            return Err(Error::option_field(
                context,
                format!("Invalid {context} entry (needs a comparison operator): {rule:?}"),
            ));
        }
        let mut normalized = IndexMap::new();
        normalized.insert("field".to_string(), Value::String(field.to_string()));
        for op in CONDITION_OPS {
            if let Some(value) = object.get(op) {
                normalized.insert(op.to_string(), value.clone());
            }
        }
        for key in STYLE_KEYS {
            let Some(value) = object.get(key) else {
                continue;
            };
            if key == "color" || key == "background" {
                let (red, green, blue) = parse_hex_color(value, &format!("{context}.{key}"))?;
                normalized.insert(key.to_string(), Value::String(format!("#{red:02x}{green:02x}{blue:02x}")));
            } else {
                normalized.insert(key.to_string(), value.clone());
            }
        }
        if !STYLE_KEYS.iter().any(|key| normalized.contains_key(*key)) {
            return Err(Error::option_field(
                context,
                format!("Invalid {context} entry (needs a style key): {rule:?}"),
            ));
        }
        out.push(Value::Object(normalized));
    }
    Ok(out)
}

/// Style of the first matching row rule (`{}` when none match).
pub fn match_row_rule(row: &Value, rules: &[Value]) -> IndexMap<String, Value> {
    for rule in rules {
        let Some(object) = rule.as_object() else {
            continue;
        };
        let Some(field) = object.get("field").and_then(Value::as_str) else {
            continue;
        };
        let mut condition = IndexMap::new();
        for op in CONDITION_OPS {
            if let Some(value) = object.get(op) {
                condition.insert(op.to_string(), value.clone());
            }
        }
        let value = row.get(field).cloned().unwrap_or(Value::Null);
        if match_rule(&value, &condition).unwrap_or(false) {
            return STYLE_KEYS
                .iter()
                .filter_map(|key| object.get(*key).map(|value| (key.to_string(), value.clone())))
                .collect();
        }
    }
    IndexMap::new()
}

/// Inline CSS for the first matching row rule (`""` when none match).
pub fn row_style(row: &Value, rules: &[Value]) -> String {
    let style = match_row_rule(row, rules);
    let mut parts = Vec::new();
    if let Some(color) = style.get("color").and_then(Value::as_str) {
        parts.push(format!("color:{color}"));
    }
    if let Some(background) = style.get("background").and_then(Value::as_str) {
        parts.push(format!("background:{background}"));
    }
    if style.get("bold").is_some_and(Value::truthy) {
        parts.push("font-weight:bold".to_string());
    }
    if style.get("italic").is_some_and(Value::truthy) {
        parts.push("font-style:italic".to_string());
    }
    parts.join(";")
}

/// Validate a field `validation` spec (list of values or numeric range).
///
/// Returns the normalized object used by the XLSX exporter:
/// `{type: "list", values: [...]}` or `{type: "number", min?, max?}`.
pub fn normalize_validation(spec: &Value, context: &str) -> Result<Value> {
    let Some(object) = spec.as_object() else {
        return Err(Error::option_field(context, format!("Invalid {context} (must be an object)")));
    };
    let allowed = ["type", "values", "min", "max"];
    if let Some(unknown) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(Error::option_field(
            context,
            format!("Invalid {context} key {unknown:?} (expected type|values|min|max)"),
        ));
    }
    let mut out = IndexMap::new();
    match object.get("type").and_then(Value::as_str) {
        Some("list") => {
            let values = object.get("values").and_then(Value::as_array);
            let Some(values) = values.filter(|values| !values.is_empty()) else {
                return Err(Error::option_field(
                    context,
                    format!("Invalid {context}.values (must be a non-empty list)"),
                ));
            };
            let mut cleaned = Vec::with_capacity(values.len());
            for value in values {
                if matches!(value, Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_)) {
                    return Err(Error::option_field(
                        context,
                        format!("Invalid {context}.values item: {}", pyops::py_repr(value)),
                    ));
                }
                let text = pyops::py_str(value);
                if text.contains(',') || text.contains('"') {
                    return Err(Error::option_field(
                        context,
                        format!("Invalid {context}.values item (no commas or quotes): {}", pyops::py_repr(value)),
                    ));
                }
                cleaned.push(Value::String(text));
            }
            out.insert("type".to_string(), Value::String("list".to_string()));
            out.insert("values".to_string(), Value::Array(cleaned));
        }
        Some("number") => {
            let low = object.get("min");
            let high = object.get("max");
            let mut bound = |label: &str, value: Option<&Value>| -> Result<()> {
                let Some(value) = value else {
                    return Ok(());
                };
                if matches!(value, Value::Bool(_)) || pyops::py_float(value).is_err() {
                    return Err(Error::option_field(
                        context,
                        format!("Invalid {context}.{label} (must be a number): {}", pyops::py_repr(value)),
                    ));
                }
                out.insert(label.to_string(), value.clone());
                Ok(())
            };
            bound("min", low)?;
            bound("max", high)?;
            if let (Some(low), Some(high)) = (low, high) {
                if pyops::py_float(low).unwrap_or_default() > pyops::py_float(high).unwrap_or_default() {
                    return Err(Error::option_field(context, format!("Invalid {context} (min must not exceed max)")));
                }
            }
            let mut with_type = IndexMap::new();
            with_type.insert("type".to_string(), Value::String("number".to_string()));
            with_type.extend(out);
            out = with_type;
        }
        other => {
            return Err(Error::option_field(
                context,
                format!(
                    "Invalid {context}.type {} (expected list|number)",
                    other.map(|kind| format!("{kind:?}")).unwrap_or_else(|| "null".to_string())
                ),
            ))
        }
    }
    Ok(Value::Object(out))
}

const LABELS_EN: [(&str, &str); 7] = [
    ("yes", "Yes"),
    ("no", "No"),
    ("item", "Item"),
    ("value", "Value"),
    ("table", "Table"),
    ("ref", "Ref"),
    ("note", "Note"),
];
const LABELS_PT: [(&str, &str); 7] = [
    ("yes", "Sim"),
    ("no", "Não"),
    ("item", "Item"),
    ("value", "Valor"),
    ("table", "Tabela"),
    ("ref", "Ref."),
    ("note", "Nota"),
];
const LABELS_ES: [(&str, &str); 7] = [
    ("yes", "Sí"),
    ("no", "No"),
    ("item", "Elemento"),
    ("value", "Valor"),
    ("table", "Tabla"),
    ("ref", "Ref."),
    ("note", "Nota"),
];
const LABELS_FR: [(&str, &str); 7] = [
    ("yes", "Oui"),
    ("no", "Non"),
    ("item", "Élément"),
    ("value", "Valeur"),
    ("table", "Tableau"),
    ("ref", "Réf."),
    ("note", "Note"),
];
const LABELS_DE: [(&str, &str); 7] = [
    ("yes", "Ja"),
    ("no", "Nein"),
    ("item", "Eintrag"),
    ("value", "Wert"),
    ("table", "Tabelle"),
    ("ref", "Ref."),
    ("note", "Hinweis"),
];
const LABELS_IT: [(&str, &str); 7] = [
    ("yes", "Sì"),
    ("no", "No"),
    ("item", "Voce"),
    ("value", "Valore"),
    ("table", "Tabella"),
    ("ref", "Rif."),
    ("note", "Nota"),
];
const LABELS_NL: [(&str, &str); 7] = [
    ("yes", "Ja"),
    ("no", "Nee"),
    ("item", "Item"),
    ("value", "Waarde"),
    ("table", "Tabel"),
    ("ref", "Ref."),
    ("note", "Opmerking"),
];

/// Human-facing built-in label for the locale (English fallback).
///
/// Used for display values (the `bool` mask, summary/notes headers). Sheet
/// names, CSV markers and CLI messages stay in English as stable identifiers.
pub fn localized_label(locale: &str, key: &str) -> &'static str {
    let language = locale.replace('_', "-").split('-').next().unwrap_or_default().to_lowercase();
    let labels = match language.as_str() {
        "pt" => &LABELS_PT,
        "es" => &LABELS_ES,
        "fr" => &LABELS_FR,
        "de" => &LABELS_DE,
        "it" => &LABELS_IT,
        "nl" => &LABELS_NL,
        _ => &LABELS_EN,
    };
    labels
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, label)| *label)
        .unwrap_or_else(|| {
            LABELS_EN
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, label)| *label)
                .unwrap_or("")
        })
}

/// Validate a column width: a positive number (percentage) or a CSS length.
///
/// `context` names the field in the error, for example `field "total" width`.
pub fn normalize_column_width(spec: &Value, context: &str) -> Result<String> {
    let invalid = || {
        Error::option_field(
            context,
            format!(
                "Invalid {context} (must be a positive number or CSS length): {}",
                pyops::py_repr(spec)
            ),
        )
    };
    match spec {
        Value::Bool(_) => Err(invalid()),
        Value::Int(number) => width_percentage(*number as f64, context),
        Value::UInt(number) => width_percentage(*number as f64, context),
        Value::Float(number) => width_percentage(*number, context),
        Value::Decimal(number) => match number.to_string().parse::<f64>() {
            Ok(number) => width_percentage(number, context),
            Err(_) => Err(invalid()),
        },
        Value::String(text) => {
            let text = text.trim();
            let Some(number) = css_width_number(text) else {
                return Err(invalid());
            };
            if number <= 0.0 {
                return Err(Error::option_field(
                    context,
                    format!("Invalid {context} (must be positive): {}", pyops::py_repr(spec)),
                ));
            }
            Ok(text.to_string())
        }
        _ => Err(invalid()),
    }
}

fn width_percentage(number: f64, context: &str) -> Result<String> {
    if !(number > 0.0 && number <= 100.0) {
        return Err(Error::option_field(
            context,
            format!("Invalid {context} (percentage must be between 0 and 100): {number}"),
        ));
    }
    Ok(format!("{}%", py_g(number)))
}

/// The number of a CSS width (`12ch`, `25%`, `2.5in`), or `None`.
fn css_width_number(text: &str) -> Option<f64> {
    for unit in ["rem", "ch", "px", "em", "pt", "in", "cm", "mm", "%"] {
        if let Some(number) = text.strip_suffix(unit) {
            if !number.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            if !number.chars().all(|c| c.is_ascii_digit() || c == '.') || number.matches('.').count() > 1 {
                return None;
            }
            return number.parse().ok();
        }
    }
    None
}

/// Six significant digits without trailing zeros, like Python's `%g`.
fn py_g(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let exponent = value.abs().log10().floor() as i32;
    if !(-4..6).contains(&exponent) {
        return format!("{value:e}");
    }
    let decimals = (5 - exponent).max(0) as usize;
    format!("{value:.decimals$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

const TABLE_PART_LOCATIONS: [&str; 4] = ["header", "title", "subtitle", "summary"];
const PART_STYLE_KEYS: [&str; 4] = ["color", "background", "bold", "italic"];

/// Validate and normalize location-based styles (``meta.style``).
///
/// Colors accept ``#rgb`` or ``#rrggbb`` and are normalized to lowercase
/// ``#rrggbb``; boolean flags must be booleans. Null locations are dropped.
pub(crate) fn normalize_part_styles(style: Option<&Value>) -> Result<Value> {
    let Some(style) = style.filter(|style| !style.is_null()) else {
        return Ok(Value::Object(IndexMap::new()));
    };
    let Some(object) = style.as_object() else {
        return Err(Error::option_field(
            "meta.style",
            format!("Invalid meta.style (must be an object): {style:?}"),
        ));
    };
    for location in object.keys() {
        if !TABLE_PART_LOCATIONS.contains(&location.as_str()) {
            return Err(Error::option_field(
                "meta.style",
                format!("Invalid meta.style locations {location:?} (expected {TABLE_PART_LOCATIONS:?})"),
            ));
        }
    }
    let mut out = IndexMap::new();
    for (location, spec) in object {
        if spec.is_null() {
            continue;
        }
        let Some(spec_object) = spec.as_object() else {
            return Err(Error::option_field(
                format!("meta.style.{location}"),
                format!("Invalid meta.style.{location} (must be an object): {spec:?}"),
            ));
        };
        for key in spec_object.keys() {
            if !PART_STYLE_KEYS.contains(&key.as_str()) {
                return Err(Error::option_field(
                    format!("meta.style.{location}"),
                    format!("Invalid meta.style.{location} key {key:?} (expected {PART_STYLE_KEYS:?})"),
                ));
            }
        }
        let mut normalized = IndexMap::new();
        for (key, value) in spec_object {
            if key == "color" || key == "background" {
                if value.is_null() {
                    continue;
                }
                let (red, green, blue) = parse_hex_color(value, &format!("meta.style.{location}.{key}"))?;
                normalized.insert(key.clone(), Value::String(format!("#{red:02x}{green:02x}{blue:02x}")));
            } else {
                let Some(flag) = value.as_bool() else {
                    return Err(Error::option_field(
                        format!("meta.style.{location}.{key}"),
                        format!("Invalid meta.style.{location}.{key} (must be a boolean): {value:?}"),
                    ));
                };
                normalized.insert(key.clone(), Value::Bool(flag));
            }
        }
        out.insert(location.clone(), Value::Object(normalized));
    }
    Ok(Value::Object(out))
}

/// Inline CSS for one document location ("" when unset).
///
/// `styles` is the payload's `meta.style` object: each location maps to
/// `{color, background, bold, italic}`.
pub fn part_style(styles: Option<&Value>, location: &str) -> String {
    let Some(spec) = styles.and_then(|styles| styles.get(location)) else {
        return String::new();
    };
    let mut parts = Vec::new();
    if let Some(color) = spec.get("color").and_then(Value::as_str) {
        parts.push(format!("color:{color}"));
    }
    if let Some(background) = spec.get("background").and_then(Value::as_str) {
        parts.push(format!("background:{background}"));
    }
    if spec.get("bold").and_then(Value::as_bool).unwrap_or(false) {
        parts.push("font-weight:bold".to_string());
    }
    if spec.get("italic").and_then(Value::as_bool).unwrap_or(false) {
        parts.push("font-style:italic".to_string());
    }
    parts.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[test]
    fn part_style_builds_inline_css() {
        let styles = value(json!({"header": {"color": "#123", "bold": true}, "title": {"italic": true}}));
        assert_eq!(part_style(Some(&styles), "header"), "color:#123;font-weight:bold");
        assert_eq!(part_style(Some(&styles), "title"), "font-style:italic");
        assert_eq!(part_style(Some(&styles), "summary"), "");
        assert_eq!(part_style(None, "header"), "");
    }

    #[test]
    fn normalize_part_styles_validates_and_normalizes() {
        let normalized = normalize_part_styles(Some(&value(json!({
            "header": {"color": "#ABC", "background": "#123456", "bold": true, "italic": false},
            "title": null,
            "summary": {"background": "#fff"}
        }))))
        .unwrap();
        assert_eq!(
            normalized,
            value(json!({
                "header": {"color": "#aabbcc", "background": "#123456", "bold": true, "italic": false},
                "summary": {"background": "#ffffff"}
            }))
        );
        assert_eq!(normalize_part_styles(None).unwrap(), value(json!({})));
        assert_eq!(
            normalize_part_styles(Some(&value(json!({"header": null})))).unwrap(),
            value(json!({}))
        );
        assert!(normalize_part_styles(Some(&value(json!("bad")))).is_err());
        assert!(normalize_part_styles(Some(&value(json!({"body": {}})))).is_err());
        assert!(normalize_part_styles(Some(&value(json!({"header": {"shadow": true}})))).is_err());
        assert!(normalize_part_styles(Some(&value(json!({"header": {"color": "red"}})))).is_err());
        assert!(normalize_part_styles(Some(&value(json!({"title": {"bold": "yes"}})))).is_err());
    }

    #[test]
    fn column_widths_normalize_numbers_and_css_lengths() {
        assert_eq!(normalize_column_width(&value(json!(25)), "width").unwrap(), "25%");
        assert_eq!(normalize_column_width(&value(json!(12.5)), "width").unwrap(), "12.5%");
        assert_eq!(normalize_column_width(&value(json!(33.3333333)), "width").unwrap(), "33.3333%");
        assert_eq!(normalize_column_width(&value(json!("12ch")), "width").unwrap(), "12ch");
        assert_eq!(normalize_column_width(&value(json!(" 2.5in ")), "width").unwrap(), "2.5in");
        assert!(normalize_column_width(&value(json!(0)), "width").is_err());
        assert!(normalize_column_width(&value(json!(101)), "width").is_err());
        assert!(normalize_column_width(&value(json!(true)), "width").is_err());
        assert!(normalize_column_width(&value(json!("0ch")), "width").is_err());
        assert!(normalize_column_width(&value(json!("12")), "width").is_err());
        assert!(normalize_column_width(&value(json!("wide")), "width").is_err());
    }

    #[test]
    fn rounding_modes_match_the_reference() {
        let render = |value: f64, mask: &str, mode: &str| {
            let field = Value::from_json(json!({"rounding": mode}));
            format_value(&Value::Float(value), mask, "pt-BR", None, Some(&field)).unwrap()
        };
        assert_eq!(render(2.665, "float", "half_up"), "2,67");
        assert_eq!(render(2.665, "float", "half_even"), "2,66");
        assert_eq!(render(2.665, "float", "half_down"), "2,66");
        assert_eq!(render(2.665, "float", "up"), "2,67");
        assert_eq!(render(2.665, "float", "down"), "2,66");
        assert_eq!(render(2.665, "float", "ceiling"), "2,67");
        assert_eq!(render(2.665, "float", "floor"), "2,66");
        assert_eq!(render(-2.665, "float", "ceiling"), "-2,67");
        assert_eq!(render(-2.665, "float", "floor"), "-2,66");
        assert_eq!(render(2.675, "float", "half_up"), "2,68");
        assert_eq!(render(2.675, "float", "half_down"), "2,67");
        assert_eq!(render(0.02665, "percent", "half_up"), "2,67%");
        assert_eq!(render(0.02665, "percent", "down"), "2,66%");
        assert_eq!(render(2.665, "#,##0.00", "half_up"), "2,67");
        assert_eq!(render(2.665, "#,##0.00", "half_even"), "2,66");
        assert_eq!(render(2.665, "currency", "half_up"), "R$\u{a0}2,67");
        assert_eq!(render(2.665, "int", "half_up"), "2");
        let invalid = Value::from_json(json!({"rounding": "nearest"}));
        assert!(format_value(&Value::Float(1.0), "float", "pt-BR", None, Some(&invalid))
            .unwrap_err()
            .to_string()
            .contains("rounding"));
    }

    #[test]
    fn custom_masks_format_values_and_validate() {
        register_mask("stars-test-mask", |value, _field| format!("***{}***", pyops::py_str(value))).unwrap();
        assert!(available_masks().contains(&"stars-test-mask".to_string()));
        assert_eq!(
            format_value(&Value::Int(7), "stars-test-mask", "en-US", None, None).unwrap(),
            "***7***"
        );
        register_mask("field-mask-test", |value, field| {
            let label = field.and_then(|field| field.get("label")).and_then(Value::as_str).unwrap_or("");
            format!("{}:{label}", pyops::py_str(value))
        })
        .unwrap();
        let field = Value::from_json(json!({"label": "V"}));
        assert_eq!(
            format_value(&Value::String("x".into()), "field-mask-test", "en-US", None, Some(&field)).unwrap(),
            "x:V"
        );
        register_mask("stars-test-mask", |_value, _field| "overwritten".to_string()).unwrap();
        assert_eq!(
            format_value(&Value::Int(7), "stars-test-mask", "en-US", None, None).unwrap(),
            "overwritten"
        );
        assert!(register_mask("", |_value, _field| String::new()).is_err());
        assert!(register_mask("   ", |_value, _field| String::new()).is_err());
        assert!(register_mask("int", |_value, _field| String::new())
            .unwrap_err()
            .to_string()
            .contains("built-in"));
        assert!(!available_masks().contains(&"int".to_string()));
    }

    #[test]
    fn formatter_for_binds_locale_currency_and_markdown() {
        let meta = Value::Object(IndexMap::from([
            ("locale".to_string(), Value::String("en-US".to_string())),
            ("currency".to_string(), Value::String("EUR".to_string())),
        ]));
        let formatter = formatter_for(&meta);
        assert_eq!(formatter.locale(), "en-US");
        assert_eq!(formatter.currency(), Some("EUR"));
        assert_eq!(formatter.format(&Value::Float(1234.5), "float", None).unwrap(), "1,234.50");
        assert_eq!(
            formatter.format(&Value::Float(1234.5), "currency", None).unwrap(),
            format_value(&Value::Float(1234.5), "currency", "en-US", Some("EUR"), None).unwrap()
        );

        let field = Value::Object(IndexMap::from([("markdown".to_string(), Value::Bool(true))]));
        assert_eq!(
            formatter
                .format(&Value::String("**bold** *it* `code`".to_string()), "str", Some(&field))
                .unwrap(),
            "<strong>bold</strong> <em>it</em> <code>code</code>"
        );
        assert_eq!(
            formatter
                .format(&Value::String("<script>**x**</script>".to_string()), "str", Some(&field))
                .unwrap(),
            "&lt;script&gt;<strong>x</strong>&lt;/script&gt;"
        );
        assert_eq!(
            formatter.format(&Value::String("**bold**".to_string()), "str", None).unwrap(),
            "**bold**"
        );
        let default = formatter_for(&Value::Object(IndexMap::new()));
        assert_eq!(default.locale(), "pt-BR");
        assert_eq!(default.currency(), None);
    }

    #[test]
    fn root_formatting_helpers_are_re_exported() {
        let rule = IndexMap::from([("gt".to_string(), Value::Int(3))]);
        assert!(crate::match_rule(&Value::Int(5), &rule).unwrap());
        assert_eq!(
            crate::sparkline_text(&Value::from_json(json!([1, 2, 3, 4, 5, 6, 7, 8]))),
            SPARK_BLOCKS[1..].concat()
        );
        let meta = Value::from_json(json!({"locale": "pt-BR"}));
        assert_eq!(crate::formatter_for(&meta), crate::Formatter::new("pt-BR"));
    }

    #[test]
    fn markdown_html_escapes_before_tag_substitutions() {
        assert_eq!(
            markdown_html("**bold** *it* `code`"),
            "<strong>bold</strong> <em>it</em> <code>code</code>"
        );
        assert_eq!(
            markdown_html("<script>**x**</script>"),
            "&lt;script&gt;<strong>x</strong>&lt;/script&gt;"
        );
        assert_eq!(markdown_html("a & b \"quoted\" `x`"), "a &amp; b &#34;quoted&#34; <code>x</code>");
        assert_eq!(markdown_html("line **one\ntwo**"), "line <strong>one\ntwo</strong>");
    }

    #[test]
    fn format_field_keeps_markdown_and_hide_if_missing() {
        let mut definition = IndexMap::new();
        definition.insert("markdown".to_string(), Value::Bool(true));
        definition.insert("hide_if_missing".to_string(), Value::Bool(false));
        let field = format_field("v", &definition).unwrap();
        assert_eq!(field.get("markdown").and_then(Value::as_bool), Some(true));
        assert_eq!(field.get("hide_if_missing").and_then(Value::as_bool), Some(false));
        definition.insert("markdown".to_string(), Value::from_json(json!("yes")));
        assert!(format_field("v", &definition).unwrap_err().to_string().contains("markdown"));
        definition.insert("markdown".to_string(), Value::Bool(true));
        definition.insert("hide_if_missing".to_string(), Value::from_json(json!(1)));
        assert!(format_field("v", &definition).unwrap_err().to_string().contains("hide_if_missing"));
        definition.insert("hide_if_missing".to_string(), Value::Bool(false));
        definition.insert("rounding".to_string(), Value::String("half_up".to_string()));
        definition.insert("decimal".to_string(), Value::Bool(true));
        let field = format_field("v", &definition).unwrap();
        assert_eq!(field.get("rounding").and_then(Value::as_str), Some("half_up"));
        assert_eq!(field.get("decimal").and_then(Value::as_bool), Some(true));
        definition.insert("rounding".to_string(), Value::String("nearest".to_string()));
        assert!(format_field("v", &definition).unwrap_err().to_string().contains("rounding"));
        definition.insert("rounding".to_string(), Value::String("half_up".to_string()));
        definition.insert("decimal".to_string(), Value::String("yes".to_string()));
        assert!(format_field("v", &definition).unwrap_err().to_string().contains("decimal"));
    }

    #[test]
    fn format_field_keeps_column_width() {
        let mut definition = IndexMap::new();
        definition.insert("width".to_string(), Value::from_json(json!(30)));
        let field = format_field("total", &definition).unwrap();
        assert_eq!(field.get("width").and_then(Value::as_str), Some("30%"));
        definition.insert("width".to_string(), Value::from_json(json!("bad")));
        assert!(format_field("total", &definition).is_err());
    }

    #[test]
    fn validation_specs_are_normalized() {
        let spec = value(json!({"type": "list", "values": ["a", 1]}));
        assert_eq!(
            normalize_validation(&spec, "v").unwrap().to_json(),
            json!({"type": "list", "values": ["a", "1"]})
        );
        let spec = value(json!({"type": "number", "min": 1, "max": 10}));
        assert_eq!(
            normalize_validation(&spec, "v").unwrap().to_json(),
            json!({"type": "number", "min": 1, "max": 10})
        );
        assert!(normalize_validation(&value(json!({"type": "list", "values": []})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "list", "values": ["a,b"]})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "list", "values": [null]})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "number", "min": 5, "max": 1})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "number", "min": true})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "other"})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "list", "values": ["a"], "extra": 1})), "v").is_err());
    }

    #[test]
    fn literal_number_and_date_patterns() {
        let render = |v: Value, mask: &str| format_value(&v, mask, "en-US", None, None).unwrap();
        assert_eq!(render(value(json!(1234.5)), "#,##0.00"), "1,234.50");
        assert_eq!(render(value(json!(0.125)), "0.0%"), "12.5%");
        assert_eq!(render(Value::Decimal(rust_decimal::Decimal::new(2345, 3)), "0.00"), "2.34");
        assert_eq!(render(Value::Decimal(rust_decimal::Decimal::new(2355, 3)), "0.00"), "2.36");
        assert_eq!(render(value(json!(-12.5)), "#,##0.00;(#,##0.00)"), "(12.50)");
        assert_eq!(render(value(json!(2.5)), "###0.##"), "2.5");
        let date = Value::Date(chrono::NaiveDate::from_ymd_opt(2026, 12, 17).unwrap());
        assert_eq!(render(date.clone(), "MM/yy"), "12/26");
        assert_eq!(render(date, "dd/MM/yyyy"), "17/12/2026");
    }

    #[test]
    fn footnote_constructors_set_fields() {
        let footnote = Footnote::new("Source").with_mark("*");
        assert_eq!(footnote.mark.as_deref(), Some("*"));
        assert_eq!(footnote.text, "Source");
        assert_eq!(footnote.to_value().get("mark"), Some(&Value::String("*".to_string())));
    }

    #[test]
    fn huge_numbers_and_non_finite() {
        let en = format_number(1e300, 2, "en-US").unwrap();
        assert!(en.contains(','));
        assert!(en.contains('.'));
        let pt = format_number(-1e300, 0, "pt-BR").unwrap();
        assert!(pt.starts_with('-'));
        assert!(pt.contains('.'));
        let ptpt = format_number(1e300, 0, "pt-PT").unwrap();
        assert!(ptpt.contains('\u{a0}'));
        assert_eq!(format_number(f64::NAN, 2, "en-US").unwrap(), "nan");
        assert_eq!(format_number(f64::INFINITY, 2, "en-US").unwrap(), "inf");
        assert_eq!(format_number(f64::NEG_INFINITY, 2, "en-US").unwrap(), "-inf");
    }

    #[test]
    fn rare_currency_codes_have_symbols() {
        let codes = [
            "USD", "EUR", "GBP", "JPY", "CNY", "INR", "RUB", "EGP", "ILS", "CAD", "AUD", "CHF", "MXN", "ARS", "CLP", "COP", "KRW", "SAR",
            "AED", "TRY", "ZAR", "SEK", "NOK", "DKK", "PLN", "CZK", "HUF", "RON", "NZD", "SGD", "HKD", "TWD", "THB", "IDR", "MYR", "PHP",
            "VND", "NGN", "KES", "BRL", "XYZ",
        ];
        for code in codes {
            for locale in ["en-US", "pt-BR", "de-DE", "ja-JP", "ar-EG", "he-IL", "en-GB"] {
                let rendered = format_currency(1234.5, code, locale).unwrap();
                assert!(!rendered.is_empty(), "{code} {locale}");
            }
        }
        assert_eq!(default_currency("en").unwrap(), "USD");
        assert!(format_currency(1.0, "", "en").unwrap().contains('1'));
        #[cfg(feature = "xlsx")]
        {
            assert_eq!(xlsx_currency_symbol("", "xx-YY"), "$");
            assert_eq!(xlsx_currency_symbol("XYZ", "en-US"), "XYZ");
        }
    }

    #[test]
    fn footnote_conflicts_and_numeric_marks() {
        let mut fields = vec![
            value(json!({"name": "a", "footnote": {"mark": "*", "text": "One"}})),
            value(json!({"name": "b", "footnote": {"mark": "*", "text": "Two"}})),
        ];
        let mut state = FootnoteState::default();
        assert!(assign_footnote_marks(&mut fields, &mut state).is_err());

        let mut fields = vec![
            value(json!({"name": "a", "footnote": {"mark": "*", "text": "One"}})),
            value(json!({"name": "b", "footnote": {"mark": "†", "text": "One"}})),
        ];
        let mut state = FootnoteState::default();
        assert!(assign_footnote_marks(&mut fields, &mut state).is_err());

        let mut fields: Vec<Value> = (0..8)
            .map(|index| value(json!({"name": index.to_string(), "footnote": {"text": format!("Note {index}")}})))
            .collect();
        let mut state = FootnoteState::default();
        assign_footnote_marks(&mut fields, &mut state).unwrap();
        let marks: Vec<&str> = fields
            .iter()
            .filter_map(|field| field.get("footnote").and_then(|note| note.get("mark")).and_then(Value::as_str))
            .collect();
        assert_eq!(marks[6], "1");
        assert_eq!(marks[7], "2");
        assert_eq!(
            normalize_footnote(&value(json!({"mark": null, "text": "Note"})), "f").unwrap().mark,
            None
        );
    }

    #[test]
    fn cell_rule_errors_and_datetime() {
        let bad_rules = [
            json!({"cell_rules": ["x"]}),
            json!({"cell_rules": [{"between": [1]}]}),
            json!({"cell_rules": [{"contains": 1}]}),
            json!({"cell_rules": [{"unknown": 1}]}),
            json!({"cell_rules": [{"lt": 0, "bogus": 1}]}),
        ];
        for rule in bad_rules {
            assert!(cell_style_dict(&Value::Int(0), &value(rule)).is_err());
        }

        let datetime = chrono::DateTime::parse_from_rfc3339("2024-01-02T03:04:05+00:00").unwrap();
        let rendered = format_value(&Value::DateTime(datetime), "date", "en-US", None, None).unwrap();
        assert!(rendered.contains("2024"));

        let field = format_field(
            "amount",
            &value(json!({"footnote_mark": "*", "data_bar": true})).as_object().unwrap().clone(),
        )
        .unwrap();
        assert_eq!(field.get("footnote_mark"), Some(&Value::String("*".to_string())));
    }

    #[test]
    fn none_and_int_and_float() {
        assert_eq!(format_value(&Value::Null, "str", "pt-BR", None, None).unwrap(), "");
        assert_eq!(format_value(&Value::Int(1234), "int", "pt-BR", None, None).unwrap(), "1.234");
        assert_eq!(
            format_value(&Value::Float(1234.5), "float", "pt-BR", None, None).unwrap(),
            "1.234,50"
        );
        assert_eq!(
            format_value(&Value::Float(1234.5), "float", "en-US", None, None).unwrap(),
            "1,234.50"
        );
    }

    #[test]
    fn percent_and_currency() {
        assert_eq!(format_value(&Value::Float(0.091), "percent", "pt-BR", None, None).unwrap(), "9,10%");
        assert_eq!(
            format_value(&Value::Float(1234.5), "currency", "pt-BR", None, None).unwrap(),
            "R$\u{a0}1.234,50"
        );
        assert_eq!(
            format_value(&Value::Float(1234.5), "currency", "en-US", None, None).unwrap(),
            "$1,234.50"
        );
        assert_eq!(
            format_value(&Value::Float(1234.5), "currency", "pt-BR", Some("EUR"), None).unwrap(),
            "€\u{a0}1.234,50"
        );
    }

    #[test]
    fn currency_symbols_follow_babel_for_en_us_and_pt_br() {
        let cases = [
            ("EGP", "en-US", "EGP1,234.50"),
            ("EGP", "pt-BR", "EGP\u{a0}1.234,50"),
            ("CNY", "en-US", "CN¥1,234.50"),
            ("AUD", "pt-BR", "AU$\u{a0}1.234,50"),
            ("JPY", "en-US", "¥1,234"),
            ("JPY", "pt-BR", "JP¥\u{a0}1.234"),
            ("RUB", "en-US", "RUB1,234.50"),
            ("PHP", "pt-BR", "PHP\u{a0}1.234,50"),
        ];
        for (code, locale, expected) in cases {
            assert_eq!(
                format_value(&Value::Float(1234.5), "currency", locale, Some(code), None).unwrap(),
                expected,
                "{code} {locale}"
            );
        }
    }

    #[cfg(feature = "xlsx")]
    #[test]
    fn xlsx_currency_symbol_matches_babel() {
        assert_eq!(xlsx_currency_symbol("EGP", "ar-EG"), "ج.م.\u{200f}");
        assert_eq!(xlsx_currency_symbol("SAR", "ar-EG"), "ر.س.\u{200f}");
        assert_eq!(xlsx_currency_symbol("ILS", "ar-EG"), "₪");
        assert_eq!(xlsx_currency_symbol("EGP", "en-US"), "EGP");
        assert_eq!(xlsx_currency_symbol("USD", "pt-BR"), "US$");
    }

    #[test]
    fn extended_locale_matrix_matches_babel() {
        let cases = [
            ("it-IT", "1.234,50", "1.234,50\u{a0}\u{20ac}", "9,10%"),
            ("nl-NL", "1.234,50", "\u{20ac}\u{a0}1.234,50", "9,10%"),
            ("pl-PL", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}z\u{142}", "9,10%"),
            ("tr-TR", "1.234,50", "\u{20ba}1.234,50", "9,10%"),
            ("ko-KR", "1,234.50", "\u{20a9}1,234", "9.10%"),
            ("zh-TW", "1,234.50", "$1,234.50", "9.10%"),
            ("fr-CA", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}$", "9,10%"),
            ("es-MX", "1,234.50", "$1,234.50", "9.10%"),
            ("de-AT", "1.234,50", "\u{20ac}\u{a0}1.234,50", "9,10%"),
            ("sv-SE", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}kr", "9,10%"),
            ("cs-CZ", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}K\u{10d}", "9,10%"),
            ("uk-UA", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}\u{20b4}", "9,10%"),
            ("th-TH", "1,234.50", "\u{e3f}1,234.50", "9.10%"),
            ("vi-VN", "1.234,50", "1.234\u{a0}\u{20ab}", "9,10%"),
            ("id-ID", "1.234,50", "Rp1.234,50", "9,10%"),
            ("en-IN", "1,234.50", "\u{20b9}1,234.50", "9.10%"),
            ("ar-SA", "1,234.50", "\u{200f}1,234.50\u{a0}\u{631}.\u{633}.\u{200f}", "9.10%"),
            ("fa-IR", "1,234.50", "\u{200e}\u{631}\u{6cc}\u{627}\u{644}\u{a0}1,234", "9.10%"),
            ("ja-JP", "1,234.50", "\u{ffe5}1,234", "9.10%"),
            ("pt-PT", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}\u{20ac}", "9,10%"),
        ];
        for (locale, number, currency, percent) in cases {
            assert_eq!(
                format_value(&Value::Float(1234.5), "float", locale, None, None).unwrap(),
                number,
                "float {locale}"
            );
            assert_eq!(
                format_value(&Value::Float(1234.5), "currency", locale, None, None).unwrap(),
                currency,
                "currency {locale}"
            );
            assert_eq!(
                format_value(&Value::Float(0.091), "percent", locale, None, None).unwrap(),
                percent,
                "percent {locale}"
            );
        }
    }

    #[test]
    fn extended_date_matrix_matches_babel() {
        use chrono::NaiveDate;

        let date = NaiveDate::from_ymd_opt(2024, 12, 1).unwrap();
        let cases = [
            ("it-IT", "1 dic 2024"),
            ("nl-NL", "1 dec 2024"),
            ("pl-PL", "1 gru 2024"),
            ("tr-TR", "1 Ara 2024"),
            ("ko-KR", "2024. 12. 1."),
            ("zh-TW", "2024\u{5e74}12\u{6708}1\u{65e5}"),
            ("fr-CA", "1 d\u{e9}c. 2024"),
            ("es-MX", "1 dic 2024"),
            ("de-AT", "01.12.2024"),
            ("sv-SE", "1 dec. 2024"),
            ("cs-CZ", "1. 12. 2024"),
            ("uk-UA", "1 \u{433}\u{440}\u{443}\u{434}. 2024\u{202f}\u{440}."),
            ("th-TH", "1 \u{e18}.\u{e04}. 2024"),
            ("vi-VN", "1 thg 12, 2024"),
            ("id-ID", "1 Des 2024"),
            ("en-IN", "1 Dec 2024"),
            ("ar-SA", "01\u{200f}/12\u{200f}/2024"),
            ("fa-IR", "1 \u{62f}\u{633}\u{627}\u{645}\u{628}\u{631} 2024"),
            ("ja-JP", "2024/12/01"),
            ("pt-PT", "01/12/2024"),
        ];
        let mut mismatches = Vec::new();
        for (locale, expected) in cases {
            let actual = format_date(date, locale).unwrap();
            if actual != expected {
                mismatches.push(format!("{locale}: expected {expected:?}, got {actual:?}"));
            }
        }
        assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
    }

    #[test]
    fn bool_and_date_and_invalid() {
        assert_eq!(format_value(&Value::Bool(true), "bool", "pt-BR", None, None).unwrap(), "Sim");
        assert_eq!(
            format_value(&Value::String("false".into()), "bool", "pt-BR", None, None).unwrap(),
            "Não"
        );
        assert_eq!(
            format_value(&Value::String("abc".into()), "int", "pt-BR", None, None).unwrap(),
            "abc"
        );
        assert_eq!(
            format_value(&Value::String("01/12/2024".into()), "date", "en-US", None, None).unwrap(),
            "01/12/2024"
        );
    }

    #[test]
    fn unknown_locale_fails_closed() {
        assert!(format_value(&Value::Int(1), "int", "xx-YY", None, None).is_err());
        assert!(format_value(&Value::Int(1), "int", "pt_BR", None, None).is_ok());
    }

    #[test]
    fn locale_matrix_matches_python() {
        use chrono::NaiveDate;

        let date = Value::Date(NaiveDate::from_ymd_opt(2024, 12, 1).unwrap());
        let cases = [
            ("pt-BR", "1.234,50", "R$\u{a0}1.234,50", "1 de dez. de 2024"),
            ("en-US", "1,234.50", "$1,234.50", "Dec 1, 2024"),
            ("de-DE", "1.234,50", "1.234,50\u{a0}€", "01.12.2024"),
            ("fr-FR", "1\u{202f}234,50", "1\u{202f}234,50\u{a0}€", "1 déc. 2024"),
            ("ja-JP", "1,234.50", "￥1,234", "2024/12/01"),
            (
                "ar-EG",
                "1,234.50",
                "\u{200f}1,234.50\u{a0}ج.م.\u{200f}",
                "01\u{200f}/12\u{200f}/2024",
            ),
            ("he-IL", "1,234.50", "\u{200f}1,234.50\u{a0}\u{200f}₪", "1 בדצמ׳ 2024"),
            ("ru-RU", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}₽", "1 дек. 2024\u{202f}г."),
            ("zh-CN", "1,234.50", "¥1,234.50", "2024年12月1日"),
            ("hi-IN", "1,234.50", "₹1,234.50", "1 दिस॰ 2024"),
            ("pt-PT", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}\u{20ac}", "01/12/2024"),
            ("es-ES", "1.234,50", "1.234,50\u{a0}\u{20ac}", "1 dic 2024"),
            ("en-GB", "1,234.50", "£1,234.50", "1 Dec 2024"),
        ];
        for (locale, number, currency, date_text) in cases {
            assert_eq!(
                format_value(&Value::Float(1234.5), "float", locale, None, None).unwrap(),
                number,
                "float {locale}"
            );
            assert_eq!(
                format_value(&Value::Float(1234.5), "currency", locale, None, None).unwrap(),
                currency,
                "currency {locale}"
            );
            assert_eq!(format_value(&date, "date", locale, None, None).unwrap(), date_text, "date {locale}");
        }

        for (locale, five_digit) in [("pt-PT", "12\u{a0}345,50"), ("es-ES", "12.345,50")] {
            assert_eq!(
                format_value(&Value::Float(12345.5), "float", locale, None, None).unwrap(),
                five_digit,
                "five digits {locale}"
            );
        }
        assert_eq!(format_value(&Value::Int(1234), "int", "pt-PT", None, None).unwrap(), "1\u{a0}234");
        assert_eq!(
            format_value(&Value::Float(-1234.5), "float", "es-ES", None, None).unwrap(),
            "-1.234,50"
        );
    }

    #[test]
    fn field_text_and_substitutions() {
        let field = value(json!({"missing_text": "n/a", "substitutions": {"A": "Active"}}));
        assert_eq!(field_text(&Value::Null, Some(&field)).unwrap(), Some("n/a".into()));
        assert_eq!(field_text(&Value::String("A".into()), Some(&field)).unwrap(), Some("Active".into()));
        let number_field = value(json!({"substitutions": {"1": "one"}}));
        assert_eq!(field_text(&Value::Int(1), Some(&number_field)).unwrap(), Some("one".into()));
    }

    #[test]
    fn match_rule_operators() {
        assert!(match_rule(&Value::Int(15), &value(json!({"gte": 10, "lt": 20})).as_object().unwrap().clone()).unwrap());
        assert!(!match_rule(&Value::Int(25), &value(json!({"gte": 10, "lt": 20})).as_object().unwrap().clone()).unwrap());
        assert!(match_rule(&Value::Int(10), &value(json!({"between": [10, 20]})).as_object().unwrap().clone()).unwrap());
        assert!(match_rule(
            &Value::String("cancelled by user".into()),
            &value(json!({"contains": "cancel"})).as_object().unwrap().clone()
        )
        .unwrap());
        assert!(match_rule(&Value::Null, &value(json!({"is_null": true})).as_object().unwrap().clone()).unwrap());
        assert!(match_rule(&Value::Int(1), &value(json!({"no_op_here": true})).as_object().unwrap().clone()).is_err());
    }

    #[test]
    fn cell_style_first_match_wins() {
        let field = value(json!({"cell_rules": [{"lt": 0, "color": "#C00000", "bold": true}, {"lt": 100, "italic": true}]}));
        let style = cell_style_dict(&Value::Int(-5), &field).unwrap();
        assert_eq!(style.color.as_deref(), Some("#C00000"));
        assert!(style.bold);
        assert_eq!(cell_style(&Value::Int(-5), &field).unwrap(), "color:#C00000;font-weight:bold");
        assert_eq!(cell_style(&Value::Int(50), &field).unwrap(), "font-style:italic");
    }

    #[test]
    fn footnote_marks_sequence_and_reuse() {
        let mut fields = vec![
            Value::from_json(json!({"footnote": {"mark": null, "text": "First"}})),
            Value::from_json(json!({"footnote": {"mark": null, "text": "Second"}})),
            Value::from_json(json!({"footnote": {"mark": null, "text": "First"}})),
            Value::from_json(json!({"footnote": {"mark": "‡", "text": "Pinned"}})),
        ];
        let mut state = FootnoteState::default();
        assign_footnote_marks(&mut fields, &mut state).unwrap();
        let marks: Vec<&str> = fields
            .iter()
            .map(|field| {
                field
                    .get("footnote")
                    .and_then(|note| note.get("mark"))
                    .and_then(Value::as_str)
                    .unwrap()
            })
            .collect();
        assert_eq!(marks, ["*", "†", "*", "‡"]);
    }

    #[test]
    fn color_scale_interpolation() {
        assert_eq!(color_scale_fill(0.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#000000");
        assert_eq!(color_scale_fill(10.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#FFFFFF");
        assert_eq!(color_scale_fill(5.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#808080");
        assert_eq!(color_scale_fill(99.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#FFFFFF");
    }

    #[test]
    fn sparkline_blocks() {
        assert_eq!(sparkline_text(&Value::from_json(json!([1, 2, 3, 4, 5, 6, 7, 8]))), "▁▂▃▄▅▆▇█");
        assert_eq!(sparkline_text(&Value::Null), "");
    }

    #[test]
    fn format_field_defaults_and_validation() {
        let field = format_field("s", &value(json!({"label": "S"})).as_object().unwrap().clone()).unwrap();
        assert_eq!(field.get("format_mask").and_then(Value::as_str), Some("str"));
        assert_eq!(field.get("alignment").and_then(Value::as_str), Some("left"));
        assert!(format_field("v", &value(json!({"label": "V", "data_bar": "yes"})).as_object().unwrap().clone()).is_err());
        for spec in [
            json!({"label": "V", "aggregate": "bogus"}),
            json!({"label": "V", "spark_native": "yes"}),
            json!({"label": "V", "spanner": "  "}),
            json!({"label": "V", "markdown": "yes"}),
            json!({"label": "V", "width": 0}),
            json!({"label": "V", "validation": {"type": "list", "values": []}}),
            json!({"label": "V", "footnote": {"text": "T", "mark": 5}}),
        ] {
            assert!(
                format_field("v", &value(spec).as_object().unwrap().clone()).is_err(),
                "accepted invalid field"
            );
        }
    }

    #[test]
    fn formatting_wrappers_patterns_and_footnote_edges() {
        assert_eq!(format_percent(0.091, "pt-BR").unwrap(), "9,10%");
        let date = chrono::NaiveDate::from_ymd_opt(2024, 12, 1).unwrap();
        assert_eq!(format_date(date, "en-US").unwrap(), "Dec 1, 2024");
        let datetime = chrono::DateTime::parse_from_rfc3339("2024-12-01T10:30:00+00:00").unwrap();
        assert_eq!(format_datetime(&datetime, "en-US").unwrap(), "Dec 1, 2024");

        assert!(normalize_footnote(&value(json!({"text": "T", "mark": 5})), "f").is_err());
        assert!(normalize_footnote(&value(json!(5)), "f").is_err());
        let mut fields = vec![
            Value::Int(1),
            value(json!({"footnote": {"text": ""}})),
            value(json!({"footnote": {"text": "First"}})),
            value(json!({"footnote": {"mark": "foo", "text": "Second"}})),
        ];
        let mut state = FootnoteState::default();
        assign_footnote_marks(&mut fields, &mut state).unwrap();
        assert_eq!(state.auto, 1);
        let note = Footnote::new("T").with_mark("*");
        assert_eq!(note.to_value().get("mark").and_then(Value::as_str), Some("*"));

        assert_eq!(color_scale_fill(5.0, 2.0, 2.0, "#000000", "#FFFFFF"), "#808080");
        assert_eq!(
            format_value(&Value::Date(date), "yyyy-MM-dd MMM d", "en-US", None, None).unwrap(),
            "2024-12-01 Dec 1"
        );
        assert_eq!(
            format_value(&Value::DateTime(datetime), "yyyy-MM-dd HH:mm %", "en-US", None, None).unwrap(),
            "2024-12-01 10:30 %"
        );
        let negative = format_value(&Value::Int(-1234), "#,##0.00;(#,##0.00)", "en-US", None, None).unwrap();
        assert!(negative.contains("1,234.00") && negative.starts_with('('), "{negative}");
        assert_eq!(format_value(&Value::Int(-5), "0.00", "en-US", None, None).unwrap(), "-5.00");
        assert_eq!(format_value(&Value::UInt(5), "0", "en-US", None, None).unwrap(), "5");
        assert_eq!(
            format_value(&Value::Decimal(rust_decimal::Decimal::new(125, 2)), "0.00", "en-US", None, None).unwrap(),
            "1.25"
        );
        assert!(format_value(&Value::Float(1.0), "float", "en-US", None, Some(&value(json!({"rounding": 5})))).is_err());
        assert!(format_value(
            &Value::Float(1.0),
            "float",
            "en-US",
            None,
            Some(&value(json!({"rounding": "nearest"})))
        )
        .is_err());
    }

    #[test]
    fn style_visibility_rule_and_match_errors() {
        let field = value(json!({"cell_rules": [{"gte": 0, "color": "#123456", "italic": true}]}));
        assert!(cell_style(&Value::Int(1), &field).unwrap().contains("font-style:italic"));
        let rules = normalize_row_rules(
            Some(&value(json!([{"field": "x", "gte": 1, "color": "#112233", "italic": true}]))),
            "row_rules",
        )
        .unwrap();
        let style = row_style(&value(json!({"x": 2})), &rules);
        assert!(style.contains("color:#112233") && style.contains("font-style:italic"), "{style}");
        assert!(field_visible(&value(json!({"visible_when": "bad"})), &[]).is_err());
        assert!(field_text(&Value::String("x".into()), Some(&value(json!({"substitutions": ["A"]})))).is_err());
        for spec in [
            json!({"field": "x"}),
            json!([{"field": "x", "gte": 1}]),
            json!([{"field": "", "gte": 1, "bold": true}]),
            json!([{"field": "x", "gte": 1, "bold": true, "extra": 1}]),
            json!(["bad"]),
        ] {
            assert!(normalize_row_rules(Some(&value(spec)), "row_rules").is_err());
        }
        assert!(match_rule(&Value::Int(5), &IndexMap::from([("between".to_string(), Value::Int(10))])).is_err());
        assert!(match_rule(
            &Value::String("a".into()),
            &IndexMap::from([("contains".to_string(), Value::Int(5))])
        )
        .is_err());
        assert!(match_rule(&Value::String("a".into()), &IndexMap::from([("gt".to_string(), Value::Int(5))])).is_ok());
    }

    #[test]
    fn width_validation_part_styles_and_non_finite_edges() {
        assert!(parse_hex_color(&value(json!(5)), "f").is_err());
        let scale = ColorScale::new("#000000", "#ffffff");
        assert_eq!(scale.to_value().get("min").and_then(Value::as_str), Some("#000000"));
        assert_eq!(localized_label("xx-YY", "bogus"), "");
        assert_eq!(normalize_column_width(&value(json!(50u64)), "w").unwrap(), "50%");
        assert_eq!(
            normalize_column_width(&Value::Decimal(rust_decimal::Decimal::new(50, 0)), "w").unwrap(),
            "50%"
        );
        assert!(normalize_column_width(&Value::Decimal(rust_decimal::Decimal::new(50, 1)), "w").is_ok());
        assert!(normalize_column_width(&value(json!(0.0000001)), "w").is_ok());
        assert!(normalize_column_width(&value(json!("0ch")), "w").is_err());
        assert_eq!(normalize_column_width(&value(json!("3ch")), "w").unwrap(), "3ch");
        assert!(normalize_part_styles(Some(&value(json!("bad")))).is_err());
        assert!(normalize_part_styles(Some(&value(json!({"header": 5})))).is_err());
        assert!(normalize_part_styles(Some(&value(json!({"header": {"color": 5}})))).is_err());
        assert!(normalize_part_styles(Some(&value(json!({"header": null}))))
            .unwrap()
            .as_object()
            .unwrap()
            .is_empty());

        assert!(normalize_validation(&value(json!("bad")), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "list", "values": ["a,b"]})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "list", "values": ["a"]})), "v").is_ok());
        assert!(normalize_validation(&value(json!({"type": "number", "min": true})), "v").is_err());
        assert!(normalize_validation(&value(json!({"type": "number", "min": 5, "max": 1})), "v").is_err());
        assert_eq!(
            normalize_validation(&value(json!({"type": "number", "min": 1})), "v")
                .unwrap()
                .get("type")
                .and_then(Value::as_str),
            Some("number")
        );
        assert_eq!(format_value(&Value::String("x".into()), "yyyy", "en-US", None, None).unwrap(), "x");
        assert_eq!(format_value(&Value::String("x".into()), "0.00", "en-US", None, None).unwrap(), "x");
        let nan = format_value(
            &Value::Float(f64::NAN),
            "float",
            "en-US",
            None,
            Some(&value(json!({"rounding": "half_up"}))),
        )
        .unwrap();
        assert!(nan.to_lowercase().contains("nan"), "{nan}");
        let infinite = format_value(
            &Value::Float(f64::INFINITY),
            "percent",
            "en-US",
            None,
            Some(&value(json!({"rounding": "half_up"}))),
        )
        .unwrap();
        assert!(infinite.contains('∞') || infinite.contains("inf"), "{infinite}");
        assert!(
            field_text(&Value::String("A".into()), Some(&value(json!({"substitutions": {"A": "Active"}}))))
                .unwrap()
                .is_some()
        );
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use chrono::{DateTime, NaiveDate};
    use serde_json::json;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[test]
    fn dates_and_datetimes_localize() {
        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let pt = format_date(date, "pt-BR").unwrap();
        let en = format_date(date, "en-US").unwrap();
        assert!(pt.contains("2024"), "{pt}");
        assert!(en.contains("2024"), "{en}");
        assert!(format_date(date, "xx-YY").is_err());

        let datetime = DateTime::parse_from_rfc3339("2024-01-02T03:04:05+00:00").unwrap();
        let formatted = format_datetime(&datetime, "en-US").unwrap();
        assert!(formatted.contains("2024"), "{formatted}");
        assert!(format_datetime(&datetime, "xx-YY").is_err());
    }

    #[test]
    fn footnote_validation_and_assignment() {
        assert_eq!(
            normalize_footnote(&value(json!("Note")), "f").unwrap(),
            Footnote {
                mark: None,
                text: "Note".into()
            }
        );
        assert_eq!(
            normalize_footnote(&value(json!({"mark": "†", "text": "Note"})), "f").unwrap(),
            Footnote {
                mark: Some("†".into()),
                text: "Note".into()
            }
        );
        assert!(normalize_footnote(&value(json!({"mark": "*"})), "f").is_err());
        assert!(normalize_footnote(&value(json!({"text": ""})), "f").is_err());
        assert!(normalize_footnote(&value(json!({"text": "x", "extra": 1})), "f").is_err());
        assert!(normalize_footnote(&value(json!(123)), "f").is_err());

        let mut fields = vec![
            value(json!({"name": "a", "footnote": {"text": "One"}})),
            value(json!({"name": "b", "footnote": {"text": "One"}})),
            value(json!({"name": "c", "footnote": {"text": "Two"}})),
            value(json!({"name": "d"})),
        ];
        let mut state = FootnoteState::default();
        assign_footnote_marks(&mut fields, &mut state).unwrap();
        let marks: Vec<&str> = fields
            .iter()
            .filter_map(|field| field.get("footnote").and_then(|note| note.get("mark")).and_then(Value::as_str))
            .collect();
        assert_eq!(marks.len(), 3);
        assert_eq!(marks[0], marks[1]);
        assert_ne!(marks[0], marks[2]);
    }

    #[test]
    fn visibility_rules() {
        let rows = [value(json!({"x": 1})), value(json!({}))];
        assert!(field_visible(&value(json!({"label": "A"})), &rows).unwrap());
        assert!(!field_visible(&value(json!({"visible": false})), &rows).unwrap());
        assert!(field_visible(&value(json!({"visible_when": {"field": "x", "equals": 1}})), &rows[..1]).unwrap());
        assert!(!field_visible(
            &value(json!({"visible_when": {"field": "x", "equals": 1}})),
            &[value(json!({"x": 2})), value(json!({}))]
        )
        .unwrap());
        assert!(field_visible(
            &value(json!({"visible_when": {"field": "x", "not_null": true, "scope": "all"}})),
            &rows[..1]
        )
        .unwrap());
        assert!(!field_visible(
            &value(json!({"visible_when": {"field": "x", "not_null": true, "scope": "all"}})),
            &rows
        )
        .unwrap());
        assert!(field_visible(&value(json!({"visible_when": {"equals": 1}})), &rows[..1]).is_err());
        assert!(field_visible(
            &value(json!({"visible_when": {"field": "x", "equals": 1, "scope": "many"}})),
            &rows[..1]
        )
        .is_err());
    }

    #[test]
    fn color_and_style_edges() {
        assert!(normalize_color_scale(&value(json!({"min": "#000000"})), "f").is_err());
        assert!(normalize_color_scale(&value(json!({"min": "#000000", "max": "#ffffff", "extra": 1})), "f").is_err());
        assert!(normalize_color_scale(&value(json!({"min": "#zzzzzz", "max": "#ffffff"})), "f").is_err());
        assert!(normalize_color_scale(&value(json!(5)), "f").is_err());
        assert_eq!(parse_hex_color(&value(json!("#abc")), "f").unwrap(), (170, 187, 204));
        assert!(parse_hex_color(&value(json!("red")), "f").is_err());
        assert!(parse_hex_color(&value(json!("#12")), "f").is_err());

        let field = value(json!({"cell_rules": [{"lt": 0, "color": "#C00000", "background": "#FFFF00", "bold": true, "italic": true}]}));
        let style = cell_style_dict(&Value::Int(-1), &field).unwrap();
        assert_eq!(style.color.as_deref(), Some("#C00000"));
        assert_eq!(style.background.as_deref(), Some("#FFFF00"));
        assert!(style.bold && style.italic);
        assert!(cell_style(&Value::Int(-1), &field).unwrap().contains("color:#C00000"));

        let no_rules = value(json!({"cell_rules": [{"gt": 0}]}));
        assert!(cell_style_dict(&Value::Int(-1), &no_rules).unwrap().color.is_none());
        assert!(cell_style_dict(&Value::Int(-1), &Value::Null).unwrap().color.is_none());
        assert!(
            !cell_style_dict(&Value::Int(-1), &value(json!({"cell_rules": [{"lt": "x"}]})))
                .unwrap()
                .bold
        );
    }

    #[test]
    fn format_edges_and_defaults() {
        assert_eq!(
            format_value(&Value::String("x".into()), "unknown", "pt-BR", None, None).unwrap(),
            "x"
        );
        assert_eq!(
            format_value(&Value::String("no".into()), "bool", "pt-BR", None, None).unwrap(),
            "Não"
        );
        assert_eq!(
            format_value(&Value::String("yes".into()), "bool", "pt-BR", None, None).unwrap(),
            "Sim"
        );
        assert_eq!(
            format_value(&Value::String("01/12/2024".into()), "date", "en-US", None, None).unwrap(),
            "01/12/2024"
        );
        assert_eq!(
            format_value(&Value::String("abc".into()), "float", "en-US", None, None).unwrap(),
            "abc"
        );
        assert_eq!(
            format_value(&Value::Int(3), "sparkline", "en-US", None, None)
                .unwrap()
                .matches("<circle")
                .count(),
            1
        );
        assert_eq!(format_currency(10.0, "JPY", "en-US").unwrap(), "¥10");
        assert!(format_currency(1.0, "USD", "xx-YY").is_err());
        assert_eq!(normalize_locale("pt_BR").unwrap(), "pt-BR");
        assert_eq!(default_currency("pt-BR").unwrap(), "BRL");
        assert_eq!(default_currency("en-US").unwrap(), "USD");
        assert!(default_currency("xx-YY").is_err());
    }
    #[test]
    fn format_field_keeps_spanners() {
        let mut definition = IndexMap::new();
        definition.insert("spanner".to_string(), Value::from_json(json!("  Totals  ")));
        let field = format_field("total", &definition).unwrap();
        assert_eq!(field.get("spanner").and_then(Value::as_str), Some("Totals"));
        definition.insert("spanner".to_string(), Value::from_json(json!("  ")));
        assert!(format_field("total", &definition).is_err());
    }
    #[test]
    fn localized_labels_follow_the_language() {
        assert_eq!(localized_label("en-US", "yes"), "Yes");
        assert_eq!(localized_label("pt-BR", "yes"), "Sim");
        assert_eq!(localized_label("pt-BR", "value"), "Valor");
        assert_eq!(localized_label("es-ES", "no"), "No");
        assert_eq!(localized_label("de-DE", "table"), "Tabelle");
        assert_eq!(localized_label("xx-YY", "note"), "Note");
        assert_eq!(localized_label("pt_BR", "item"), "Item");

        let render = |v: Value, mask: &str, locale: &str| format_value(&v, mask, locale, None, None).unwrap();
        assert_eq!(render(value(json!(true)), "bool", "pt-BR"), "Sim");
        assert_eq!(render(value(json!(false)), "bool", "en-US"), "No");
        assert_eq!(render(value(json!("oui")), "bool", "fr-FR"), "Oui");
    }
    #[test]
    fn row_rules_normalize_and_match() {
        let spec = value(json!([{"field": "total", "gte": 100, "background": "#ABCDEF", "bold": true}]));
        let rules = normalize_row_rules(Some(&spec), "row_rules").unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].get("background").and_then(Value::as_str), Some("#abcdef"));
        assert_eq!(
            row_style(&value(json!({"total": 150})), &rules),
            "background:#abcdef;font-weight:bold"
        );
        assert_eq!(row_style(&value(json!({"total": 5})), &rules), "");
        assert!(normalize_row_rules(None, "row_rules").unwrap().is_empty());
        assert!(normalize_row_rules(Some(&value(json!({"field": "x"}))), "row_rules").is_err());
        assert!(normalize_row_rules(Some(&value(json!([{"field": "x", "gte": 1}]))), "row_rules").is_err());
        assert!(normalize_row_rules(Some(&value(json!([{"field": "x", "gte": 1, "background": "red"}]))), "row_rules").is_err());
    }
    #[test]
    fn format_field_keeps_tooltips() {
        let mut definition = IndexMap::new();
        definition.insert("tooltip".to_string(), Value::from_json(json!(" see note ")));
        definition.insert("tooltip_field".to_string(), Value::from_json(json!("status")));
        let field = format_field("total", &definition).unwrap();
        assert_eq!(field.get("tooltip").and_then(Value::as_str), Some("see note"));
        assert_eq!(field.get("tooltip_field").and_then(Value::as_str), Some("status"));
        definition.insert("tooltip".to_string(), Value::from_json(json!("")));
        assert!(format_field("total", &definition).is_err());
    }
}
