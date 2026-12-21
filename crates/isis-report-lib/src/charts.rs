//! Dependency-free SVG charts and sparklines.
//!
//! Every interpolation is either numeric or escaped; the assembly helpers only
//! concatenate pre-built fragments. HTML rendering marks these strings safe,
//! so no report data can become markup.

use indexmap::IndexMap;

use crate::error::{Error, Result};
use crate::pyops;
use crate::value::Value;

/// Default chart palette.
pub const DEFAULT_COLORS: [&str; 6] = ["#0A2F46", "#1B7A3D", "#B8860B", "#8B3A3A", "#4A6FA5", "#6B4A8B"];

fn escape_text(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn escape_attr(value: &str) -> String {
    escape_text(value).replace('"', "&quot;")
}

/// Accessible name for a chart, matching the Python reference.
fn chart_label(kind: &str, labels: &[String]) -> String {
    escape_attr(&format!(
        "{kind} chart: {}",
        labels.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
    ))
}

fn format_g(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if !value.is_finite() {
        return pyops::py_float_str(value);
    }
    let abs = value.abs();
    if abs >= 1e6 || abs < 1e-4 {
        let raw = format!("{value:.5e}");
        let (mantissa, exponent) = raw.split_once('e').unwrap_or((&raw, "0"));
        let mantissa = trim_zeros(mantissa);
        let exponent: i32 = exponent.parse().unwrap_or(0);
        format!("{mantissa}e{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs())
    } else {
        let digits_before = if abs >= 1.0 { abs.log10().floor() as i32 + 1 } else { 1 };
        let decimals = (6 - digits_before).max(0) as usize;
        trim_zeros(&format!("{value:.decimals$}"))
    }
}

fn trim_zeros(value: &str) -> String {
    if value.contains('.') {
        value.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        value.to_string()
    }
}

fn check_series(labels: &[Value], values: &[Value]) -> Result<(Vec<String>, Vec<f64>)> {
    if labels.is_empty() || values.is_empty() {
        return Err(Error::option_field("labels", "Chart needs non-empty labels and values."));
    }
    if labels.len() != values.len() {
        return Err(Error::option_field(
            "labels",
            format!(
                "Chart labels ({}) and values ({}) must match in length.",
                labels.len(),
                values.len()
            ),
        ));
    }
    let mut numbers = Vec::with_capacity(values.len());
    for value in values {
        numbers.push(pyops::py_float(value).map_err(|_| Error::option_field("values", "Chart values must be numeric"))?);
    }
    let labels = labels.iter().map(pyops::py_str).collect();
    Ok((labels, numbers))
}

/// Bar chart as an inline SVG string.
pub fn bar_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str, orientation: &str) -> Result<String> {
    if !matches!(orientation, "vertical" | "horizontal") {
        return Err(Error::option_field(
            "values",
            format!("Unknown bar orientation: {orientation:?} (expected vertical|horizontal)"),
        ));
    }
    let color = escape_attr(color);
    if orientation == "horizontal" {
        return horizontal_bar_chart(labels, values, width, height, &color);
    }
    let (labels, numbers) = check_series(labels, values)?;
    let top = 22.0;
    let bottom = height as f64 - 30.0;
    let max = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if max > 0.0 { max } else { 1.0 };
    let n = numbers.len() as f64;
    let slot = width as f64 / n;
    let bar_w = (slot * 0.6).min(60.0);
    let label = chart_label("Bar", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    for (index, (label, value)) in labels.iter().zip(&numbers).enumerate() {
        let bar_h = ((value / span) * (bottom - top)).max(if *value != 0.0 { 2.0 } else { 0.0 });
        let x = slot * index as f64 + (slot - bar_w) / 2.0;
        let y = bottom - bar_h;
        parts.push(format!(
            r##"<rect x="{x:.1}" y="{y:.1}" width="{bar_w:.1}" height="{bar_h:.1}" fill="{color}"/>"##
        ));
        if *value != 0.0 {
            parts.push(format!(
                r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11">{}</text>"##,
                x + bar_w / 2.0,
                y - 4.0,
                format_g(*value)
            ));
        }
        parts.push(format!(
            r##"<text x="{:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
            slot * index as f64 + slot / 2.0,
            height - 8,
            escape_text(label)
        ));
    }
    parts.push(format!(
        r##"<line x1="0" y1="{bottom}" x2="{width}" y2="{bottom}" stroke="#999"/>"##
    ));
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Horizontal bar chart as an inline SVG string.
pub fn horizontal_bar_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str) -> Result<String> {
    let (labels, numbers) = check_series(labels, values)?;
    let left = 120.0;
    let right = 10.0;
    let row_h = 26.0;
    let gap = 10.0;
    let plot_w = width as f64 - left - right;
    let max = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if max > 0.0 { max } else { 1.0 };
    let plot_h = numbers.len() as f64 * (row_h + gap);
    let total_h = (height as f64).max(plot_h + 20.0);
    let label = chart_label("Bar", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{total_h}" viewBox="0 0 {width} {total_h}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    for (index, (label, value)) in labels.iter().zip(&numbers).enumerate() {
        let y = 10.0 + index as f64 * (row_h + gap);
        let bar_w = ((value / span) * plot_w).max(if *value != 0.0 { 2.0 } else { 0.0 });
        parts.push(format!(
            r##"<rect x="{left}" y="{y}" width="{bar_w:.1}" height="{row_h}" fill="{color}"/>"##
        ));
        if *value != 0.0 {
            parts.push(format!(
                r##"<text x="{:.1}" y="{}" font-size="11">{}</text>"##,
                left + bar_w + 4.0,
                y + 17.0,
                format_g(*value)
            ));
        }
        parts.push(format!(
            r##"<text x="{}" y="{}" text-anchor="end" font-size="11">{}</text>"##,
            left - 6.0,
            y + 17.0,
            escape_text(label)
        ));
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Line chart with dots as an inline SVG string.
pub fn line_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str) -> Result<String> {
    let color = escape_attr(color);
    let (labels, numbers) = check_series(labels, values)?;
    let top = 22.0;
    let bottom = height as f64 - 30.0;
    let left = 40.0;
    let right = width as f64 - 10.0;
    let lo = 0.0f64.min(numbers.iter().copied().fold(f64::INFINITY, f64::min));
    let hi = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if (hi - lo) == 0.0 { 1.0 } else { hi - lo };
    let n = numbers.len();
    let step = if n > 1 { (right - left) / (n - 1) as f64 } else { 0.0 };
    let x = |index: usize| left + step * index as f64;
    let y = |value: f64| bottom - (value - lo) / span * (bottom - top);
    let label = chart_label("Line", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    let points: Vec<String> = numbers
        .iter()
        .enumerate()
        .map(|(index, value)| format!("{:.1},{:.1}", x(index), y(*value)))
        .collect();
    parts.push(format!(
        r##"<polyline points="{}" fill="none" stroke="{color}" stroke-width="2"/>"##,
        points.join(" ")
    ));
    for (index, (label, value)) in labels.iter().zip(&numbers).enumerate() {
        parts.push(format!(
            r##"<circle cx="{:.1}" cy="{:.1}" r="3" fill="{color}"/>"##,
            x(index),
            y(*value)
        ));
        parts.push(format!(
            r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11">{}</text>"##,
            x(index),
            y(*value) - 8.0,
            format_g(*value)
        ));
        parts.push(format!(
            r##"<text x="{:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
            x(index),
            height - 8,
            escape_text(label)
        ));
    }
    parts.push(format!(
        r##"<line x1="{left}" y1="{bottom}" x2="{right}" y2="{bottom}" stroke="#999"/>"##
    ));
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

pub(crate) fn spark_numbers(value: &Value) -> Vec<f64> {
    let items: Vec<&Value> = match value {
        Value::Array(values) => values.iter().collect(),
        other => vec![other],
    };
    let mut numbers = Vec::new();
    for item in items {
        if item.is_null() || matches!(item, Value::Bool(_)) {
            continue;
        }
        if let Ok(number) = pyops::py_float(item) {
            numbers.push(number);
        }
    }
    numbers
}

/// Inline SVG nanoplot (`kind`: line or bar); `""` when there is no data.
pub fn sparkline(values: &Value, kind: &str, width: u32, height: u32, color: &str) -> Result<String> {
    if !matches!(kind, "line" | "bar") {
        return Err(Error::option_field(
            "kind",
            format!("Unknown sparkline kind: {kind:?} (expected line|bar)"),
        ));
    }
    let color = escape_attr(color);
    let numbers = spark_numbers(values);
    if numbers.is_empty() {
        return Ok(String::new());
    }
    let lo = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if (hi - lo) == 0.0 { 1.0 } else { hi - lo };
    let pad = 2.0;
    let n = numbers.len();
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="Sparkline">"##
    )];
    if kind == "line" {
        let step = if n > 1 { (width as f64 - 2.0 * pad) / (n - 1) as f64 } else { 0.0 };
        let point = |index: usize, value: f64| -> (f64, f64) {
            let x = if n == 1 { pad } else { pad + step * index as f64 };
            let y = height as f64 - pad - (value - lo) / span * (height as f64 - 2.0 * pad);
            (x, y)
        };
        if n == 1 {
            parts.push(format!(
                r##"<circle cx="{:.1}" cy="{:.1}" r="2.5" fill="{color}"/>"##,
                width as f64 / 2.0,
                height as f64 / 2.0
            ));
        } else {
            let points: Vec<String> = numbers
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let (x, y) = point(index, *value);
                    format!("{x:.1},{y:.1}")
                })
                .collect();
            parts.push(format!(
                r##"<polyline points="{}" fill="none" stroke="{color}" stroke-width="1.5"/>"##,
                points.join(" ")
            ));
            let (x, y) = point(n - 1, numbers[n - 1]);
            parts.push(format!(r##"<circle cx="{x:.1}" cy="{y:.1}" r="2" fill="{color}"/>"##));
        }
    } else {
        let slot = (width as f64 - 2.0 * pad) / n as f64;
        let bar_w = (slot * 0.7).max(1.0);
        for (index, value) in numbers.iter().enumerate() {
            let bar_h = (((value - lo) / span) * (height as f64 - 2.0 * pad)).max(if *value != lo || hi == lo { 1.0 } else { 0.0 });
            let left = pad + slot * index as f64 + (slot - bar_w) / 2.0;
            parts.push(format!(
                r##"<rect x="{left:.1}" y="{:.1}" width="{bar_w:.1}" height="{bar_h:.1}" fill="{color}"/>"##,
                height as f64 - pad - bar_h
            ));
        }
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Pie (or donut) chart with legend as an inline SVG string.
pub fn pie_chart(labels: &[Value], values: &[Value], width: u32, height: u32, colors: Option<&[String]>, donut: bool) -> Result<String> {
    let default_colors: Vec<String> = DEFAULT_COLORS.iter().map(|value| value.to_string()).collect();
    let colors: Vec<String> = colors
        .map(|colors| colors.iter().map(|color| escape_attr(color)).collect())
        .unwrap_or_else(|| default_colors.iter().map(|color| escape_attr(color)).collect());
    let (labels, numbers) = check_series(labels, values)?;
    let total: f64 = numbers.iter().sum();
    if total <= 0.0 {
        return Err(Error::option_field("values", "Pie chart needs a positive total."));
    }
    let cx = 150.0;
    let cy = (height / 2) as f64;
    let radius = 140.0f64.min((height / 2) as f64 - 10.0);
    let legend_x = 320.0;
    let label = chart_label("Pie", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    let mut angle = -90.0f64;
    for (index, (label, value)) in labels.iter().zip(&numbers).enumerate() {
        let frac = value / total;
        let sweep = frac * 360.0;
        let large = if sweep > 180.0 { 1 } else { 0 };
        let x1 = cx + radius * angle.to_radians().cos();
        let y1 = cy + radius * angle.to_radians().sin();
        let x2 = cx + radius * (angle + sweep).to_radians().cos();
        let y2 = cy + radius * (angle + sweep).to_radians().sin();
        let color = &colors[index % colors.len()];
        parts.push(format!(
            r##"<path d="M {cx},{cy} L {x1:.1},{y1:.1} A {radius},{radius} 0 {large},1 {x2:.1},{y2:.1} Z" fill="{color}"/>"##
        ));
        let ly = 30.0 + index as f64 * 24.0;
        parts.push(format!(
            r##"<rect x="{legend_x}" y="{:.1}" width="12" height="12" fill="{color}"/>"##,
            ly - 12.0
        ));
        parts.push(format!(
            r##"<text x="{}" y="{ly}" font-size="12">{} ({:.0}%)</text>"##,
            legend_x + 18.0,
            escape_text(label),
            frac * 100.0
        ));
        angle += sweep;
    }
    if donut {
        parts.push(format!(r##"<circle cx="{cx}" cy="{cy}" r="{}" fill="white"/>"##, radius / 2.0));
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Treemap chart as an inline SVG string.
///
/// Positive values fill nested rectangles laid out with the squarified
/// algorithm; each tile is coloured from `colors` (or the default palette)
/// and labelled with its category and value.
pub fn treemap_chart(labels: &[Value], values: &[Value], width: u32, height: u32, colors: Option<&[String]>) -> Result<String> {
    let (labels, numbers) = check_series(labels, values)?;
    let default_colors: Vec<String> = DEFAULT_COLORS.iter().map(|value| value.to_string()).collect();
    let colors: Vec<String> = colors
        .map(|colors| colors.iter().map(|color| escape_attr(color)).collect())
        .unwrap_or_else(|| default_colors.iter().map(|color| escape_attr(color)).collect());
    let mut tiles: Vec<(&str, f64)> = labels
        .iter()
        .zip(&numbers)
        .filter(|(_, value)| value.is_finite() && **value > 0.0)
        .map(|(label, value)| (label.as_str(), *value))
        .collect();
    let total: f64 = tiles.iter().map(|(_, value)| value).sum();
    if total <= 0.0 {
        return Err(Error::option_field("values", "Treemap chart needs a positive total."));
    }
    tiles.sort_by(|left, right| right.1.total_cmp(&left.1));
    let area = (width as f64 - 2.0).max(1.0) * (height as f64 - 2.0).max(1.0);
    let scale = area / total;
    let areas: Vec<f64> = tiles.iter().map(|(_, value)| value * scale).collect();
    let mut rects = Vec::with_capacity(tiles.len());
    squarify(&areas, 0, 1.0, 1.0, width as f64 - 2.0, height as f64 - 2.0, &mut rects);
    let label = chart_label("Treemap", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    for (index, ((name, value), rect)) in tiles.iter().zip(&rects).enumerate() {
        let (x, y, w, h) = rect;
        let color = &colors[index % colors.len()];
        let gap = 1.0;
        let rect_x = x + gap;
        let rect_y = y + gap;
        let rect_w = (w - 2.0 * gap).max(0.0);
        let rect_h = (h - 2.0 * gap).max(0.0);
        parts.push(format!(
            r##"<rect x="{rect_x:.1}" y="{rect_y:.1}" width="{rect_w:.1}" height="{rect_h:.1}" fill="{color}"><title>{}: {}</title></rect>"##,
            escape_text(name),
            format_g(*value)
        ));
        if rect_w >= 28.0 && rect_h >= 16.0 {
            let cx = x + w / 2.0;
            let cy = y + h / 2.0;
            parts.push(format!(
                r##"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" font-size="11" fill="#fff">{}</text>"##,
                cy - 2.0,
                escape_text(name)
            ));
        }
        if rect_w >= 28.0 && rect_h >= 30.0 {
            let cx = x + w / 2.0;
            let cy = y + h / 2.0;
            parts.push(format!(
                r##"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" font-size="10" fill="#fff">{}</text>"##,
                cy + 11.0,
                format_g(*value)
            ));
        }
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

fn worst_aspect(areas: &[f64], total: f64, side: f64) -> f64 {
    let max = areas.iter().copied().fold(0.0f64, f64::max);
    let min = areas.iter().copied().fold(f64::INFINITY, f64::min);
    let side2 = side * side;
    (side2 * max / (total * total)).max(total * total / (side2 * min))
}

#[allow(clippy::too_many_arguments)]
fn squarify(areas: &[f64], start: usize, x: f64, y: f64, w: f64, h: f64, out: &mut Vec<(f64, f64, f64, f64)>) {
    if start >= areas.len() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let short = w.min(h);
    let mut row = start..start;
    let mut row_index = start;
    let mut row_total = 0.0;
    while row_index < areas.len() {
        if row.is_empty() {
            row = row_index..row_index + 1;
            row_total = areas[row_index];
            row_index += 1;
            continue;
        }
        let current = worst_aspect(&areas[row.clone()], row_total, short);
        let next_total = row_total + areas[row_index];
        let mut candidate = areas[row.clone()].to_vec();
        candidate.push(areas[row_index]);
        if worst_aspect(&candidate, next_total, short) <= current {
            row.end = row_index + 1;
            row_total = next_total;
            row_index += 1;
        } else {
            break;
        }
    }
    if w >= h {
        let strip = row_total / h;
        let mut cursor = y;
        for area in &areas[row.clone()] {
            let tile_h = area / strip;
            out.push((x, cursor, strip, tile_h));
            cursor += tile_h;
        }
        squarify(areas, row.end, x + strip, y, w - strip, h, out);
    } else {
        let strip = row_total / w;
        let mut cursor = x;
        for area in &areas[row.clone()] {
            let tile_w = area / strip;
            out.push((cursor, y, tile_w, strip));
            cursor += tile_w;
        }
        squarify(areas, row.end, x, y + strip, w, h - strip, out);
    }
}

/// Funnel chart as an inline SVG string.
///
/// Stages are stacked top to bottom as centred trapezoids whose width is
/// proportional to the stage value, with each stage's label, value and share
/// of the total shown on the right.
pub fn funnel_chart(labels: &[Value], values: &[Value], width: u32, height: u32, colors: Option<&[String]>) -> Result<String> {
    let default_colors: Vec<String> = DEFAULT_COLORS.iter().map(|value| value.to_string()).collect();
    let colors: Vec<String> = colors
        .map(|colors| colors.iter().map(|color| escape_attr(color)).collect())
        .unwrap_or_else(|| default_colors.iter().map(|color| escape_attr(color)).collect());
    let (labels, numbers) = check_series(labels, values)?;
    if numbers.iter().any(|value| !value.is_finite() || *value < 0.0) {
        return Err(Error::option_field("values", "Funnel chart values must be non-negative."));
    }
    let total: f64 = numbers.iter().sum();
    let max = numbers.iter().copied().fold(0.0f64, f64::max);
    if total <= 0.0 || max <= 0.0 {
        return Err(Error::option_field("values", "Funnel chart needs a positive value."));
    }
    let label = chart_label("Funnel", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    let top = 10.0;
    let bottom = (height as f64 - 10.0).max(top + 1.0);
    let funnel_h = bottom - top;
    let label_space = (width as f64 * 0.34).clamp(90.0, 220.0);
    let funnel_left = 10.0;
    let funnel_width = (width as f64 - label_space - 20.0).max(40.0);
    let center = funnel_left + funnel_width / 2.0;
    let n = numbers.len();
    let gap = 4.0f64.min(funnel_h / n as f64 / 4.0);
    let stage_h = funnel_h / n as f64;
    let max_width = funnel_width * 0.9;
    let width_for = |value: f64| (value / max) * max_width;
    let text_x = funnel_left + funnel_width + 12.0;
    for index in 0..n {
        let y0 = top + index as f64 * stage_h;
        let y1 = y0 + stage_h - gap;
        let w_top = width_for(numbers[index]);
        let w_bottom = if index + 1 < n {
            width_for(numbers[index + 1])
        } else {
            w_top * 0.6
        };
        let color = &colors[index % colors.len()];
        parts.push(format!(
            r##"<polygon points="{:.1},{y0:.1} {:.1},{y0:.1} {:.1},{y1:.1} {:.1},{y1:.1}" fill="{color}"/>"##,
            center - w_top / 2.0,
            center + w_top / 2.0,
            center + w_bottom / 2.0,
            center - w_bottom / 2.0,
        ));
        let text_y = (y0 + y1) / 2.0 + 4.0;
        parts.push(format!(
            r##"<text x="{text_x:.1}" y="{text_y:.1}" font-size="12">{}</text>"##,
            escape_text(&labels[index])
        ));
        parts.push(format!(
            r##"<text x="{}" y="{text_y:.1}" text-anchor="end" font-size="12">{} ({:.0}%)</text>"##,
            (width as f64 - 8.0).max(text_x + 40.0),
            format_g(numbers[index]),
            numbers[index] / total * 100.0
        ));
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Bullet chart as an inline SVG string.
///
/// Each category is a horizontal row with three qualitative background bands
/// (60%, 85% and 100% of the scale), a measure bar proportional to its value
/// and a vertical target marker.
pub fn bullet_chart(
    labels: &[Value],
    values: &[Value],
    targets: &[Value],
    width: u32,
    height: u32,
    color: &str,
    target_color: &str,
) -> Result<String> {
    let color = escape_attr(color);
    let target_color = escape_attr(target_color);
    let (labels, numbers) = check_series(labels, values)?;
    if targets.len() != numbers.len() {
        return Err(Error::option_field(
            "targets",
            format!(
                "Bullet chart targets ({}) and values ({}) must match in length.",
                targets.len(),
                numbers.len()
            ),
        ));
    }
    let mut target_numbers = Vec::with_capacity(targets.len());
    for target in targets {
        let number = pyops::py_float(target).map_err(|_| Error::option_field("targets", "Bullet chart targets must be numeric"))?;
        if !number.is_finite() || number < 0.0 {
            return Err(Error::option_field("targets", "Bullet chart targets must be non-negative."));
        }
        target_numbers.push(number);
    }
    if numbers.iter().any(|value| !value.is_finite() || *value < 0.0) {
        return Err(Error::option_field("values", "Bullet chart values must be non-negative."));
    }
    let scale = numbers.iter().chain(&target_numbers).copied().fold(0.0f64, f64::max).max(1.0);
    let label = chart_label("Bullet", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    let n = numbers.len();
    let label_width = (width as f64 * 0.26).clamp(80.0, 160.0);
    let track_x = label_width;
    let track_w = (width as f64 - label_width - 10.0).max(40.0);
    let row_h = height as f64 / n as f64;
    let bands = [("#e8ecf0", 0.60f64), ("#d3dbe2", 0.85f64), ("#becad4", 1.0f64)];
    for index in 0..n {
        let row_y = row_h * index as f64;
        let bar_h = (row_h * 0.44).clamp(6.0, 26.0);
        let band_y = row_y + (row_h - bar_h) / 2.0;
        let mut band_start = 0.0f64;
        for (fill, fraction) in bands {
            let band_end = fraction * track_w;
            let band_w = (band_end - band_start).max(0.0);
            parts.push(format!(
                r##"<rect x="{:.1}" y="{band_y:.1}" width="{band_w:.1}" height="{bar_h:.1}" fill="{fill}"/>"##,
                track_x + band_start
            ));
            band_start = band_end;
        }
        let bar_w = (numbers[index] / scale * track_w).max(0.0);
        parts.push(format!(
            r##"<rect x="{track_x:.1}" y="{band_y:.1}" width="{bar_w:.1}" height="{bar_h:.1}" fill="{color}"><title>{}: {}</title></rect>"##,
            escape_text(&labels[index]),
            format_g(numbers[index])
        ));
        let target_x = track_x + (target_numbers[index] / scale) * track_w;
        parts.push(format!(
            r##"<line x1="{target_x:.1}" y1="{:.1}" x2="{target_x:.1}" y2="{:.1}" stroke="{target_color}" stroke-width="3"><title>Target: {}</title></line>"##,
            band_y - bar_h * 0.2,
            band_y + bar_h * 1.2,
            format_g(target_numbers[index])
        ));
        let text_y = row_y + row_h / 2.0 + 4.0;
        parts.push(format!(
            r##"<text x="4" y="{text_y:.1}" font-size="12">{}</text>"##,
            escape_text(&labels[index])
        ));
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Histogram chart as an inline SVG string.
///
/// `values` is a flat numeric series; `bins` defaults to `ceil(sqrt(n))`.
pub fn histogram_chart(values: &[Value], width: u32, height: u32, color: &str, bins: Option<u32>) -> Result<String> {
    let color = escape_attr(color);
    let mut numbers = Vec::with_capacity(values.len());
    for value in values {
        let number = pyops::py_float(value).map_err(|_| Error::option_field("values", "Histogram values must be numeric"))?;
        if !number.is_finite() {
            return Err(Error::option_field("values", "Histogram values must be finite."));
        }
        numbers.push(number);
    }
    if numbers.is_empty() {
        return Err(Error::option_field("values", "Histogram needs at least one value."));
    }
    let bin_count = match bins {
        Some(0) => return Err(Error::option_field("bins", "Histogram bins must be positive.")),
        Some(count) => count as usize,
        None => ((numbers.len() as f64).sqrt().ceil() as usize).max(1),
    };
    let mut min = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let mut max = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if (max - min).abs() < 1e-12 {
        min -= 0.5;
        max += 0.5;
    }
    let span = max - min;
    let bin_width = span / bin_count as f64;
    let mut counts = vec![0usize; bin_count];
    for number in &numbers {
        let index = (((number - min) / bin_width).floor() as isize).clamp(0, bin_count as isize - 1) as usize;
        counts[index] += 1;
    }
    let max_count = counts.iter().copied().max().unwrap_or(0);
    let label = escape_attr(&format!("Histogram chart: {} values, {bin_count} bins", numbers.len()));
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    let top = 24.0;
    let bottom = (height as f64 - 32.0).max(top + 1.0);
    let left = 42.0;
    let right = (width as f64 - 12.0).max(left + 1.0);
    let plot_width = right - left;
    let plot_height = bottom - top;
    let slot = plot_width / bin_count as f64;
    let bar_width = (slot * 0.9).max(1.0);
    parts.push(format!(
        r##"<line x1="{left}" y1="{top}" x2="{left}" y2="{bottom}" stroke="#999"/>"##
    ));
    parts.push(format!(
        r##"<line x1="{left}" y1="{bottom}" x2="{right}" y2="{bottom}" stroke="#999"/>"##
    ));
    for (index, count) in counts.iter().enumerate() {
        if *count == 0 {
            continue;
        }
        let lo = min + bin_width * index as f64;
        let hi = lo + bin_width;
        let bar_h = (*count as f64 / max_count as f64) * plot_height;
        let x = left + slot * index as f64 + (slot - bar_width) / 2.0;
        let y = bottom - bar_h;
        parts.push(format!(
            r##"<rect x="{x:.1}" y="{y:.1}" width="{bar_width:.1}" height="{bar_h:.1}" fill="{color}"><title>{} – {}: {count}</title></rect>"##,
            format_g(lo),
            format_g(hi)
        ));
    }
    parts.push(format!(
        r##"<text x="{:.1}" y="{}" font-size="10" fill="#555">{}</text>"##,
        left - 4.0,
        top + 4.0,
        max_count
    ));
    parts.push(format!(
        r##"<text x="{left:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
        height.saturating_sub(10),
        escape_text(&format_g(min))
    ));
    parts.push(format!(
        r##"<text x="{right:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
        height.saturating_sub(10),
        escape_text(&format_g(max))
    ));
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

fn quantile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.len() == 1 {
        return sorted[0];
    }
    let position = (sorted.len() - 1) as f64 * fraction;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    if lower == upper {
        sorted[lower]
    } else {
        sorted[lower] + (sorted[upper] - sorted[lower]) * (position - lower as f64)
    }
}

struct BoxStats {
    name: String,
    values: Vec<f64>,
    q1: f64,
    median: f64,
    q3: f64,
    low: f64,
    high: f64,
    outliers: Vec<f64>,
}

fn box_stats(name: String, values: Vec<f64>) -> Result<BoxStats> {
    if values.is_empty() {
        return Err(Error::option_field("values", "Box plot groups need at least one value."));
    }
    let mut sorted = values.clone();
    sorted.sort_by(f64::total_cmp);
    let q1 = quantile(&sorted, 0.25);
    let median = quantile(&sorted, 0.5);
    let q3 = quantile(&sorted, 0.75);
    let iqr = q3 - q1;
    let lower_fence = q1 - 1.5 * iqr;
    let upper_fence = q3 + 1.5 * iqr;
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut outliers = Vec::new();
    for value in &sorted {
        if *value < lower_fence || *value > upper_fence {
            outliers.push(*value);
        } else {
            low = low.min(*value);
            high = high.max(*value);
        }
    }
    if !low.is_finite() {
        low = sorted[0];
    }
    if !high.is_finite() {
        high = sorted[sorted.len() - 1];
    }
    Ok(BoxStats {
        name,
        values,
        q1,
        median,
        q3,
        low,
        high,
        outliers,
    })
}

/// Box plot (median, quartiles, whiskers and outliers) as an inline SVG string.
///
/// `values` may be a flat numeric series (one box) or a list of numeric lists
/// (one box per group, named by `labels`).
pub fn box_plot_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str, outlier_color: &str) -> Result<String> {
    let color = escape_attr(color);
    let outlier_color = escape_attr(outlier_color);
    let has_groups = values.iter().any(Value::is_array);
    if has_groups && values.iter().any(|value| !value.is_array()) {
        return Err(Error::option_field("values", "Box plot values must be all numbers or all groups."));
    }
    let mut groups: Vec<BoxStats> = Vec::new();
    if has_groups {
        if !labels.is_empty() && labels.len() != values.len() {
            return Err(Error::option_field(
                "labels",
                format!(
                    "Box plot labels ({}) and groups ({}) must match in length.",
                    labels.len(),
                    values.len()
                ),
            ));
        }
        for (index, value) in values.iter().enumerate() {
            let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
            let mut numbers = Vec::with_capacity(items.len());
            for item in items {
                let number = pyops::py_float(item).map_err(|_| Error::option_field("values", "Box plot values must be numeric"))?;
                if !number.is_finite() {
                    return Err(Error::option_field("values", "Box plot values must be finite."));
                }
                numbers.push(number);
            }
            let name = labels
                .get(index)
                .map(pyops::py_str)
                .unwrap_or_else(|| format!("Group {}", index + 1));
            groups.push(box_stats(name, numbers)?);
        }
    } else {
        let mut numbers = Vec::with_capacity(values.len());
        for item in values {
            let number = pyops::py_float(item).map_err(|_| Error::option_field("values", "Box plot values must be numeric"))?;
            if !number.is_finite() {
                return Err(Error::option_field("values", "Box plot values must be finite."));
            }
            numbers.push(number);
        }
        let name = labels.first().map(pyops::py_str).unwrap_or_else(|| "All".to_string());
        groups.push(box_stats(name, numbers)?);
    }
    let raw_min = groups
        .iter()
        .flat_map(|group| group.values.iter())
        .copied()
        .fold(f64::INFINITY, f64::min);
    let raw_max = groups
        .iter()
        .flat_map(|group| group.values.iter())
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let pad = if (raw_max - raw_min).abs() < 1e-12 {
        1.0
    } else {
        (raw_max - raw_min) * 0.05
    };
    let lo = raw_min - pad;
    let hi = raw_max + pad;
    let label_text: Vec<String> = labels.iter().map(pyops::py_str).collect();
    let label = chart_label("Box plot", &label_text);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    let top = 22.0;
    let bottom = (height as f64 - 32.0).max(top + 1.0);
    let left = 44.0;
    let right = (width as f64 - 12.0).max(left + 1.0);
    let y = |value: f64| bottom - (value - lo) / (hi - lo) * (bottom - top);
    let step = (right - left) / groups.len() as f64;
    let box_width = (step * 0.5).clamp(8.0, 46.0);
    parts.push(format!(
        r##"<line x1="{left}" y1="{top}" x2="{left}" y2="{bottom}" stroke="#999"/>"##
    ));
    for (index, group) in groups.iter().enumerate() {
        let cx = left + step * (index as f64 + 0.5);
        let half = box_width / 2.0;
        let y_high = y(group.high);
        let y_q3 = y(group.q3);
        let y_median = y(group.median);
        let y_q1 = y(group.q1);
        let y_low = y(group.low);
        parts.push(format!(
            r##"<line x1="{cx:.1}" y1="{y_high:.1}" x2="{cx:.1}" y2="{y_q3:.1}" stroke="{color}" stroke-width="2"/>"##
        ));
        parts.push(format!(
            r##"<line x1="{cx:.1}" y1="{y_q1:.1}" x2="{cx:.1}" y2="{y_low:.1}" stroke="{color}" stroke-width="2"/>"##
        ));
        parts.push(format!(
            r##"<line x1="{:.1}" y1="{y_high:.1}" x2="{:.1}" y2="{y_high:.1}" stroke="{color}" stroke-width="2"/>"##,
            cx - half * 0.6,
            cx + half * 0.6
        ));
        parts.push(format!(
            r##"<line x1="{:.1}" y1="{y_low:.1}" x2="{:.1}" y2="{y_low:.1}" stroke="{color}" stroke-width="2"/>"##,
            cx - half * 0.6,
            cx + half * 0.6
        ));
        parts.push(format!(
            r##"<rect x="{:.1}" y="{y_q3:.1}" width="{box_width:.1}" height="{:.1}" fill="{color}"><title>{}: median {}, Q1 {}, Q3 {}</title></rect>"##,
            cx - half,
            (y_q1 - y_q3).max(1.0),
            escape_text(&group.name),
            format_g(group.median),
            format_g(group.q1),
            format_g(group.q3)
        ));
        parts.push(format!(
            r##"<line x1="{:.1}" y1="{y_median:.1}" x2="{:.1}" y2="{y_median:.1}" stroke="#ffffff" stroke-width="2"/>"##,
            cx - half,
            cx + half
        ));
        for outlier in &group.outliers {
            parts.push(format!(
                r##"<circle cx="{cx:.1}" cy="{:.1}" r="3.5" fill="{outlier_color}"><title>{}</title></circle>"##,
                y(*outlier),
                format_g(*outlier)
            ));
        }
        parts.push(format!(
            r##"<text x="{cx:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
            height.saturating_sub(10),
            escape_text(&group.name)
        ));
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

fn values_array(spec: &IndexMap<String, Value>, key: &str) -> Vec<Value> {
    spec.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn int_option(spec: &IndexMap<String, Value>, key: &str, default: i64) -> Result<u32> {
    match spec.get(key) {
        None | Some(Value::Null) => Ok(default as u32),
        Some(value) => {
            let value = pyops::py_int(value).map_err(|_| Error::option_field(key, format!("Invalid chart {key} (expected an integer)")))?;
            u32::try_from(value).map_err(|_| Error::option_field(key, format!("Invalid chart {key} (expected a positive integer)")))
        }
    }
}

/// Filled area chart as an inline SVG string.
pub fn area_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str) -> Result<String> {
    let color = escape_attr(color);
    let (labels, numbers) = check_series(labels, values)?;
    let top = 22.0;
    let bottom = height as f64 - 30.0;
    let left = 40.0;
    let right = width as f64 - 10.0;
    let lo = 0.0f64.min(numbers.iter().copied().fold(f64::INFINITY, f64::min));
    let hi = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if (hi - lo) == 0.0 { 1.0 } else { hi - lo };
    let n = numbers.len();
    let step = if n > 1 { (right - left) / (n - 1) as f64 } else { 0.0 };
    let x = |index: usize| left + step * index as f64;
    let y = |value: f64| bottom - (value - lo) / span * (bottom - top);
    let label = chart_label("Area", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    let points: Vec<String> = numbers
        .iter()
        .enumerate()
        .map(|(index, value)| format!("{:.1},{:.1}", x(index), y(*value)))
        .collect();
    let line = points.join(" ");
    let baseline = y(lo);
    parts.push(format!(
        r##"<polygon points="{:.1},{baseline:.1} {line} {:.1},{baseline:.1}" fill="{color}" fill-opacity="0.25"/>"##,
        x(0),
        x(n - 1)
    ));
    parts.push(format!(
        r##"<polyline points="{line}" fill="none" stroke="{color}" stroke-width="2"/>"##
    ));
    for (index, (label, value)) in labels.iter().zip(&numbers).enumerate() {
        parts.push(format!(
            r##"<circle cx="{:.1}" cy="{:.1}" r="3" fill="{color}"/>"##,
            x(index),
            y(*value)
        ));
        parts.push(format!(
            r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11">{}</text>"##,
            x(index),
            y(*value) - 8.0,
            format_g(*value)
        ));
        parts.push(format!(
            r##"<text x="{:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
            x(index),
            height - 8,
            escape_text(label)
        ));
    }
    parts.push(format!(
        r##"<line x1="{left}" y1="{bottom}" x2="{right}" y2="{bottom}" stroke="#999"/>"##
    ));
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Scatter chart with axes (labels are x categories) as an inline SVG string.
pub fn scatter_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str) -> Result<String> {
    let color = escape_attr(color);
    let (labels, numbers) = check_series(labels, values)?;
    let top = 22.0;
    let bottom = height as f64 - 30.0;
    let left = 40.0;
    let right = width as f64 - 10.0;
    let lo = 0.0f64.min(numbers.iter().copied().fold(f64::INFINITY, f64::min));
    let hi = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if (hi - lo) == 0.0 { 1.0 } else { hi - lo };
    let n = numbers.len();
    let step = if n > 1 { (right - left) / (n - 1) as f64 } else { 0.0 };
    let x = |index: usize| left + step * index as f64;
    let y = |value: f64| bottom - (value - lo) / span * (bottom - top);
    let label = chart_label("Scatter", &labels);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    parts.push(format!(
        r##"<line x1="{left}" y1="{top}" x2="{left}" y2="{bottom}" stroke="#999"/>"##
    ));
    parts.push(format!(
        r##"<line x1="{left}" y1="{bottom}" x2="{right}" y2="{bottom}" stroke="#999"/>"##
    ));
    for (index, (label, value)) in labels.iter().zip(&numbers).enumerate() {
        parts.push(format!(
            r##"<circle cx="{:.1}" cy="{:.1}" r="4" fill="{color}"/>"##,
            x(index),
            y(*value)
        ));
        parts.push(format!(
            r##"<text x="{:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
            x(index),
            height - 8,
            escape_text(label)
        ));
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Half-donut gauge for one value as an inline SVG string.
pub fn gauge_chart(value: &Value, minimum: f64, maximum: f64, label: &str, width: u32, height: u32, color: &str) -> Result<String> {
    let color = escape_attr(color);
    let number = pyops::py_float(value).map_err(|_| Error::option_field("values", "Gauge value must be numeric"))?;
    if maximum <= minimum {
        return Err(Error::option_field("maximum", "Gauge maximum must be greater than minimum"));
    }
    let fraction = ((number - minimum) / (maximum - minimum)).clamp(0.0, 1.0);
    let cx = width as f64 / 2.0;
    let cy = height as f64 - 20.0;
    let radius = ((width as f64 / 2.0 - 20.0).min(height as f64 - 40.0)).max(1.0);
    let arc = |part: f64| {
        let angle = std::f64::consts::PI * (1.0 - part);
        let end_x = cx + radius * angle.cos();
        let end_y = cy - radius * angle.sin();
        format!(
            "M {:.1},{:.1} A {:.1},{:.1} 0 0,1 {:.1},{:.1}",
            cx - radius,
            cy,
            radius,
            radius,
            end_x,
            end_y
        )
    };
    let name = escape_attr(&format!("Gauge: {}", format_g(number)));
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{name}">"##
    )];
    parts.push(format!(
        r##"<path d="{}" fill="none" stroke="#e5e7eb" stroke-width="18"/>"##,
        arc(1.0)
    ));
    if fraction > 0.0 {
        parts.push(format!(
            r##"<path d="{}" fill="none" stroke="{color}" stroke-width="18"/>"##,
            arc(fraction)
        ));
    }
    parts.push(format!(
        r##"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" font-size="22" font-weight="600">{}</text>"##,
        cy - 12.0,
        format_g(number)
    ));
    if !label.is_empty() {
        parts.push(format!(
            r##"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" font-size="11">{}</text>"##,
            cy + 8.0,
            escape_text(label)
        ));
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Stacked bar chart (one segment per series) as an inline SVG string.
pub fn stacked_bar_chart(labels: &[Value], series: &[Value], width: u32, height: u32, colors: Option<&[String]>) -> Result<String> {
    let label_texts: Vec<String> = labels.iter().map(pyops::py_str).collect();
    if label_texts.is_empty() || series.is_empty() {
        return Err(Error::option_field("series", "Stacked chart needs non-empty labels and series."));
    }
    let mut numbers: Vec<Vec<f64>> = Vec::with_capacity(series.len());
    for item in series {
        let Some(items) = item.as_array() else {
            return Err(Error::option_field("series", "Stacked chart series must be lists of numbers."));
        };
        let mut values = Vec::with_capacity(items.len());
        for value in items {
            values.push(pyops::py_float(value).map_err(|_| Error::option_field("values", "Chart values must be numeric"))?);
        }
        if values.len() != label_texts.len() {
            return Err(Error::option_field(
                "labels",
                format!(
                    "Chart labels ({}) and values ({}) must match in length.",
                    label_texts.len(),
                    values.len()
                ),
            ));
        }
        numbers.push(values);
    }
    let palette: Vec<String> = match colors {
        Some(colors) => colors.iter().map(|color| escape_attr(color)).collect(),
        None => DEFAULT_COLORS.iter().map(|color| color.to_string()).collect(),
    };
    let totals: Vec<f64> = (0..label_texts.len())
        .map(|index| numbers.iter().map(|item| item[index]).sum())
        .collect();
    let max_total = totals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if max_total > 0.0 { max_total } else { 1.0 };
    let top = 22.0;
    let bottom = height as f64 - 30.0;
    let slot = width as f64 / label_texts.len() as f64;
    let bar_w = (slot * 0.6).min(60.0);
    let label = chart_label("Stacked bar", &label_texts);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{label}">"##
    )];
    for (index, label) in label_texts.iter().enumerate() {
        let left = slot * index as f64 + (slot - bar_w) / 2.0;
        let mut cursor = bottom;
        for (series_index, item) in numbers.iter().enumerate() {
            let value = item[index];
            if value <= 0.0 {
                continue;
            }
            let bar_h = value / span * (bottom - top);
            cursor -= bar_h;
            let color = &palette[series_index % palette.len()];
            parts.push(format!(
                r##"<rect x="{left:.1}" y="{cursor:.1}" width="{bar_w:.1}" height="{bar_h:.1}" fill="{color}"/>"##
            ));
        }
        parts.push(format!(
            r##"<text x="{:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
            slot * index as f64 + slot / 2.0,
            height - 8,
            escape_text(label)
        ));
    }
    parts.push(format!(
        r##"<line x1="0" y1="{bottom}" x2="{width}" y2="{bottom}" stroke="#999"/>"##
    ));
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Heatmap grid (one row per label, cells colored by value) as inline SVG.
pub fn heatmap_chart(
    rows: &[Value],
    values: &[Value],
    col_labels: Option<&[Value]>,
    width: u32,
    height: Option<u32>,
    min_color: &str,
    max_color: &str,
) -> Result<String> {
    let row_labels: Vec<String> = rows.iter().map(pyops::py_str).collect();
    let mut matrix: Vec<Vec<f64>> = Vec::with_capacity(values.len());
    for item in values {
        let Some(items) = item.as_array() else {
            return Err(Error::option_field("values", "Heatmap values must be numeric rows"));
        };
        let mut row = Vec::with_capacity(items.len());
        for value in items {
            row.push(pyops::py_float(value).map_err(|_| Error::option_field("values", "Heatmap values must be numeric rows"))?);
        }
        matrix.push(row);
    }
    if row_labels.is_empty() || matrix.is_empty() {
        return Err(Error::option_field("values", "Heatmap needs non-empty rows and values."));
    }
    let columns = matrix[0].len();
    if columns == 0 || matrix.iter().any(|row| row.len() != columns) {
        return Err(Error::option_field("values", "Heatmap rows must have the same non-zero length."));
    }
    let numbers: Vec<f64> = matrix.iter().flatten().copied().collect();
    let lo = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let column_labels: Vec<String> = col_labels
        .map(|labels| labels.iter().map(pyops::py_str).collect())
        .unwrap_or_default();
    let left = 110.0;
    let top = if column_labels.is_empty() { 24.0 } else { 40.0 };
    let cell_h = 24.0;
    let cell_w = ((width as f64 - left - 10.0) / columns as f64).max(8.0);
    let total_h = height
        .map(f64::from)
        .unwrap_or(top + row_labels.len().max(matrix.len()) as f64 * cell_h + 10.0);
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{total_h}" viewBox="0 0 {width} {total_h}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="Heatmap">"##
    )];
    for (index, label) in column_labels.iter().take(columns).enumerate() {
        parts.push(format!(
            r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11">{}</text>"##,
            left + index as f64 * cell_w + cell_w / 2.0,
            top - 8.0,
            escape_text(label)
        ));
    }
    for (row_index, label) in row_labels.iter().enumerate() {
        let y = top + row_index as f64 * cell_h;
        parts.push(format!(
            r##"<text x="{:.1}" y="{:.1}" text-anchor="end" font-size="11">{}</text>"##,
            left - 6.0,
            y + 16.0,
            escape_text(label)
        ));
        let Some(row) = matrix.get(row_index) else {
            continue;
        };
        for (column, value) in row.iter().enumerate() {
            let fill = if hi <= lo {
                max_color.to_string()
            } else {
                color_scale_fill(*value, lo, hi, min_color, max_color)?
            };
            parts.push(format!(
                r##"<rect x="{:.1}" y="{y:.1}" width="{cell_w:.1}" height="{cell_h:.1}" fill="{}"/>"##,
                left + column as f64 * cell_w,
                escape_attr(&fill)
            ));
            parts.push(format!(
                r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="10" fill="{}">{}</text>"##,
                left + column as f64 * cell_w + cell_w / 2.0,
                y + 16.0,
                fill_text_color(&fill),
                format_g(*value)
            ));
        }
    }
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Radar/spider chart (one series, at least three axes) as inline SVG.
pub fn radar_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str, levels: u32) -> Result<String> {
    let color = escape_attr(color);
    let (labels, numbers) = check_series(labels, values)?;
    if numbers.len() < 3 {
        return Err(Error::option_field("labels", "Radar chart needs at least three axes."));
    }
    let cx = width as f64 / 2.0;
    let cy = height as f64 / 2.0;
    let radius = (width.min(height) as f64 / 2.0 - 45.0).max(1.0);
    let lo = 0.0f64.min(numbers.iter().copied().fold(f64::INFINITY, f64::min));
    let hi = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if (hi - lo) == 0.0 { 1.0 } else { hi - lo };
    let count = numbers.len();
    let point = |index: usize, scale: f64| {
        let angle = -std::f64::consts::PI / 2.0 + 2.0 * std::f64::consts::PI * index as f64 / count as f64;
        (cx + radius * scale * angle.cos(), cy + radius * scale * angle.sin())
    };
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="Radar chart">"##
    )];
    let levels = levels.max(1);
    for level in 1..=levels {
        let ring: Vec<String> = (0..count)
            .map(|index| {
                let (x, y) = point(index, level as f64 / levels as f64);
                format!("{x:.1},{y:.1}")
            })
            .collect();
        parts.push(format!(r##"<polygon points="{}" fill="none" stroke="#e5e7eb"/>"##, ring.join(" ")));
    }
    for (index, label) in labels.iter().enumerate() {
        let (x, y) = point(index, 1.0);
        parts.push(format!(
            r##"<line x1="{cx:.1}" y1="{cy:.1}" x2="{x:.1}" y2="{y:.1}" stroke="#e5e7eb"/>"##
        ));
        let (lx, ly) = point(index, 1.12);
        let anchor = if (lx - cx).abs() < 5.0 {
            "middle"
        } else if lx > cx {
            "start"
        } else {
            "end"
        };
        parts.push(format!(
            r##"<text x="{lx:.1}" y="{ly:.1}" text-anchor="{anchor}" font-size="11">{}</text>"##,
            escape_text(label)
        ));
    }
    let data: Vec<String> = numbers
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let (x, y) = point(index, (value - lo) / span);
            format!("{x:.1},{y:.1}")
        })
        .collect();
    parts.push(format!(
        r##"<polygon points="{}" fill="{color}" fill-opacity="0.3" stroke="{color}" stroke-width="2"/>"##,
        data.join(" ")
    ));
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Waterfall chart of deltas (running total) as inline SVG.
pub fn waterfall_chart(labels: &[Value], values: &[Value], width: u32, height: u32, color: &str, negative_color: &str) -> Result<String> {
    let positive = escape_attr(color);
    let negative = escape_attr(negative_color);
    let (labels, numbers) = check_series(labels, values)?;
    let mut running = 0.0;
    let mut bars: Vec<(f64, f64)> = Vec::with_capacity(numbers.len());
    for value in &numbers {
        let start = running;
        running += value;
        bars.push((start, running));
    }
    let mut bounds: Vec<f64> = bars.iter().flat_map(|(start, end)| [*start, *end]).collect();
    bounds.push(0.0);
    let lo = bounds.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = bounds.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if (hi - lo) == 0.0 { 1.0 } else { hi - lo };
    let top = 22.0;
    let bottom = height as f64 - 30.0;
    let left = 40.0;
    let right = width as f64 - 10.0;
    let plot_h = bottom - top;
    let n = bars.len();
    let slot = (right - left) / n as f64;
    let bar_w = (slot * 0.6).min(60.0);
    let y = |value: f64| bottom - (value - lo) / span * plot_h;
    let mut parts = vec![format!(
        r##"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="Waterfall chart">"##
    )];
    let mut previous: Option<f64> = None;
    for (index, (start, end)) in bars.iter().enumerate() {
        let x = left + slot * index as f64 + (slot - bar_w) / 2.0;
        let top_y = y(*start).min(y(*end));
        let bottom_y = y(*start).max(y(*end));
        let fill = if end >= start { &positive } else { &negative };
        parts.push(format!(
            r##"<rect x="{x:.1}" y="{top_y:.1}" width="{bar_w:.1}" height="{:.1}" fill="{fill}"/>"##,
            (bottom_y - top_y).max(1.0)
        ));
        let delta = end - start;
        let signed = format!("{}{}", if delta >= 0.0 { "+" } else { "" }, format_g(delta));
        parts.push(format!(
            r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11">{signed}</text>"##,
            x + bar_w / 2.0,
            top_y - 4.0
        ));
        parts.push(format!(
            r##"<text x="{:.1}" y="{}" text-anchor="middle" font-size="11">{}</text>"##,
            x + bar_w / 2.0,
            height - 8,
            escape_text(&labels[index])
        ));
        if let Some(previous) = previous {
            parts.push(format!(
                r##"<line x1="{previous:.1}" y1="{:.1}" x2="{x:.1}" y2="{:.1}" stroke="#999" stroke-dasharray="3"/>"##,
                y(*start),
                y(*start)
            ));
        }
        previous = Some(x + bar_w);
    }
    parts.push(format!(
        r##"<line x1="{left}" y1="{:.1}" x2="{right}" y2="{:.1}" stroke="#999"/>"##,
        y(0.0),
        y(0.0)
    ));
    parts.push("</svg>".to_string());
    Ok(parts.concat())
}

/// Interpolate a `#rrggbb` fill between the min and max colors (clamped).
fn color_scale_fill(value: f64, low: f64, high: f64, min_color: &str, max_color: &str) -> Result<String> {
    let (lo_r, lo_g, lo_b) = parse_hex_color(min_color, "color_scale")?;
    let (hi_r, hi_g, hi_b) = parse_hex_color(max_color, "color_scale")?;
    let t = if high == low {
        0.5
    } else {
        ((value - low) / (high - low)).clamp(0.0, 1.0)
    };
    let mix = |lo: i64, hi: i64| (lo as f64 + (hi - lo) as f64 * t).round() as i64;
    Ok(format!("#{:02X}{:02X}{:02X}", mix(lo_r, hi_r), mix(lo_g, hi_g), mix(lo_b, hi_b)))
}

fn parse_hex_color(value: &str, name: &str) -> Result<(i64, i64, i64)> {
    let text = value.trim().trim_start_matches('#');
    if text.len() != 6 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::option_field(name, format!("Invalid {name} (expected #rrggbb): {value:?}")));
    }
    let channel = |range: std::ops::Range<usize>| i64::from_str_radix(&text[range], 16).unwrap_or(0);
    Ok((channel(0..2), channel(2..4), channel(4..6)))
}

/// Pick readable text (`#ffffff` or `#111111`) for a hex fill.
fn fill_text_color(fill: &str) -> String {
    let value = fill.trim_start_matches('#');
    if value.len() != 6 {
        return "#111111".to_string();
    }
    let channel = |index: usize| {
        u8::from_str_radix(&value[index..index + 2], 16)
            .map(|value| f64::from(value) / 255.0)
            .unwrap_or(0.0)
    };
    let luminance = 0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4);
    if luminance < 0.5 {
        "#ffffff".to_string()
    } else {
        "#111111".to_string()
    }
}

/// Build a chart SVG from a section spec: `{kind, labels, values, ...}`.
pub fn build_chart(spec: &IndexMap<String, Value>) -> Result<String> {
    let kind = spec.get("kind").and_then(Value::as_str).unwrap_or("bar");
    let labels = values_array(spec, "labels");
    let values = values_array(spec, "values");
    let width = int_option(spec, "width", 600)?;
    let height = int_option(spec, "height", 300)?;
    let color = spec.get("color").and_then(Value::as_str).unwrap_or("#0A2F46");
    match kind {
        "bar" => bar_chart(
            &labels,
            &values,
            width,
            height,
            color,
            spec.get("orientation").and_then(Value::as_str).unwrap_or("vertical"),
        ),
        "line" => line_chart(&labels, &values, width, height, color),
        "area" => area_chart(&labels, &values, width, height, color),
        "scatter" => scatter_chart(&labels, &values, width, height, color),
        "gauge" => {
            let Some(first) = values.first() else {
                return Err(Error::option_field("values", "Gauge chart needs a value."));
            };
            gauge_chart(
                first,
                spec.get("minimum").and_then(|value| pyops::py_float(value).ok()).unwrap_or(0.0),
                spec.get("maximum").and_then(|value| pyops::py_float(value).ok()).unwrap_or(100.0),
                &spec.get("label").map(pyops::py_str).unwrap_or_default(),
                int_option(spec, "width", 300)?,
                int_option(spec, "height", 170)?,
                color,
            )
        }
        "stacked" => {
            let series = match spec.get("series") {
                Some(Value::Array(series)) => series.clone(),
                _ => vec![Value::Array(values.clone())],
            };
            let colors = spec.get("colors").and_then(Value::as_array).map(|colors| {
                colors
                    .iter()
                    .filter_map(|color| color.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            });
            stacked_bar_chart(&labels, &series, width, height, colors.as_deref())
        }
        "heatmap" => {
            let col_labels = spec.get("col_labels").and_then(Value::as_array).cloned();
            let height = match spec.get("height") {
                None | Some(Value::Null) => None,
                Some(_) => Some(int_option(spec, "height", 0)?),
            };
            heatmap_chart(
                &labels,
                &values,
                col_labels.as_deref(),
                width,
                height,
                spec.get("min_color").and_then(Value::as_str).unwrap_or("#f1f5f9"),
                spec.get("max_color").and_then(Value::as_str).unwrap_or("#0A2F46"),
            )
        }
        "radar" => radar_chart(
            &labels,
            &values,
            int_option(spec, "width", 400)?,
            int_option(spec, "height", 400)?,
            color,
            4,
        ),
        "waterfall" => waterfall_chart(
            &labels,
            &values,
            width,
            height,
            spec.get("color").and_then(Value::as_str).unwrap_or("#1B7A3D"),
            spec.get("negative_color").and_then(Value::as_str).unwrap_or("#B03A3A"),
        ),
        "pie" | "donut" => {
            let colors = spec.get("colors").and_then(Value::as_array).map(|colors| {
                colors
                    .iter()
                    .filter_map(|color| color.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            });
            pie_chart(&labels, &values, width, height, colors.as_deref(), kind == "donut")
        }
        "treemap" => {
            let colors = spec.get("colors").and_then(Value::as_array).map(|colors| {
                colors
                    .iter()
                    .filter_map(|color| color.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            });
            treemap_chart(&labels, &values, width, height, colors.as_deref())
        }
        "funnel" => {
            let colors = spec.get("colors").and_then(Value::as_array).map(|colors| {
                colors
                    .iter()
                    .filter_map(|color| color.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            });
            funnel_chart(&labels, &values, width, height, colors.as_deref())
        }
        "bullet" => {
            let targets = values_array(spec, "targets");
            bullet_chart(
                &labels,
                &values,
                &targets,
                width,
                height,
                color,
                spec.get("target_color").and_then(Value::as_str).unwrap_or("#B03A3A"),
            )
        }
        "boxplot" | "box" => box_plot_chart(
            &labels,
            &values,
            width,
            height,
            color,
            spec.get("outlier_color").and_then(Value::as_str).unwrap_or("#B03A3A"),
        ),
        "histogram" => {
            let bins = match spec.get("bins") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let count = pyops::py_int(value)
                        .ok()
                        .and_then(|count| u32::try_from(count).ok())
                        .filter(|count| *count > 0)
                        .ok_or_else(|| Error::option_field("bins", "Invalid histogram bins (expected a positive integer)"))?;
                    Some(count)
                }
            };
            histogram_chart(&values, width, height, color, bins)
        }
        other => Err(Error::option_field(
            "kind",
            format!(
                "Unknown chart kind: {other:?} (expected one of bar|line|area|scatter|gauge|stacked|heatmap|radar|waterfall|pie|donut|treemap|funnel|bullet|boxplot|histogram)"
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn labels(values: &[&str]) -> Vec<Value> {
        values.iter().map(|value| Value::String((*value).to_string())).collect()
    }

    fn numbers(values: &[f64]) -> Vec<Value> {
        values.iter().map(|value| Value::Float(*value)).collect()
    }

    fn array(values: &[f64]) -> Value {
        Value::Array(numbers(values))
    }

    #[test]
    fn bar_chart_structure() {
        let svg = bar_chart(&labels(&["Jan", "Feb"]), &numbers(&[10.0, 20.0]), 600, 300, "#0A2F46", "vertical").unwrap();
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<rect").count(), 2);
        assert!(svg.contains("Jan") && svg.contains("Feb"));
    }

    #[test]
    fn bar_chart_scales_to_max() {
        let svg = bar_chart(&labels(&["A", "B"]), &numbers(&[5.0, 10.0]), 200, 100, "#0A2F46", "vertical").unwrap();
        assert!(svg.contains(r##"height="48.0""##));
    }

    #[test]
    fn line_chart_structure() {
        let svg = line_chart(&labels(&["Jan", "Feb", "Mar"]), &numbers(&[1.0, 3.0, 2.0]), 600, 300, "#0A2F46").unwrap();
        assert!(svg.contains("<polyline"));
        assert_eq!(svg.matches("<circle").count(), 3);
    }

    #[test]
    fn charts_escape_labels() {
        let svg = bar_chart(&labels(&["<b>&"]), &numbers(&[1.0]), 600, 300, "#0A2F46", "vertical").unwrap();
        assert!(svg.contains("&lt;b&gt;&amp;"));
        assert!(!svg.replace("<svg", "").replace("</svg>", "").contains("<b>"));
    }

    #[test]
    fn charts_reject_bad_series() {
        assert!(bar_chart(&[], &[], 600, 300, "#000", "vertical").is_err());
        assert!(line_chart(&labels(&["a", "b"]), &numbers(&[1.0]), 600, 300, "#000").is_err());
        assert!(bar_chart(&labels(&["a"]), &[Value::String("x".into())], 600, 300, "#000", "vertical").is_err());
    }

    #[test]
    fn pie_and_donut() {
        let svg = pie_chart(&labels(&["A", "B"]), &numbers(&[30.0, 70.0]), 600, 300, None, false).unwrap();
        assert_eq!(svg.matches("<path").count(), 2);
        assert!(svg.contains("30%") && svg.contains("70%"));
        let donut = pie_chart(&labels(&["A", "B"]), &numbers(&[1.0, 1.0]), 600, 300, None, true).unwrap();
        assert!(donut.contains("<circle"));
    }

    #[test]
    fn chart_value_formatting_covers_zero_and_scientific() {
        let svg = bar_chart(
            &labels(&["zero", "big", "tiny", "plain"]),
            &numbers(&[0.0, 1e7, 1e-6, 123456.0]),
            600,
            300,
            "#000",
            "vertical",
        )
        .unwrap();
        assert!(svg.contains('0'));
        assert!(svg.contains("1e+07"), "{svg}");
        assert!(svg.contains("1e-06"), "{svg}");
        assert!(svg.contains("123456"), "{svg}");
        let colors = vec!["#ff0000".to_string(), "#00ff00".to_string()];
        let svg = pie_chart(&labels(&["A", "B"]), &numbers(&[1.0, 2.0]), 600, 300, Some(&colors), false).unwrap();
        assert!(svg.contains("#ff0000"), "{svg}");
        let spec = Value::from_json(json!({
            "kind": "pie",
            "labels": ["A", "B"],
            "values": [1.0, 2.0],
            "colors": ["#ff0000", "#00ff00"]
        }));
        let svg = build_chart(spec.as_object().unwrap()).unwrap();
        assert!(svg.contains("#ff0000"), "{svg}");
        let line = line_chart(&labels(&["zero"]), &numbers(&[0.0]), 600, 300, "#000").unwrap();
        assert!(line.contains(">0<"), "{line}");
    }

    #[test]
    fn sparkline_line_and_bar() {
        let line = sparkline(&array(&[1.0, 2.0, 3.0, 2.0, 1.0]), "line", 96, 28, "#0A2F46").unwrap();
        assert!(line.starts_with("<svg") && line.contains("<polyline") && line.contains("<circle"));
        let bar = sparkline(&array(&[1.0, 2.0, 3.0]), "bar", 96, 28, "#0A2F46").unwrap();
        assert_eq!(bar.matches("<rect").count(), 3);
        assert!(sparkline(&Value::Array(vec![]), "line", 96, 28, "#000").unwrap().is_empty());
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    fn labels(values: &[&str]) -> Vec<Value> {
        values.iter().map(|value| Value::String((*value).to_string())).collect()
    }

    fn numbers(values: &[f64]) -> Vec<Value> {
        values.iter().map(|value| Value::Float(*value)).collect()
    }

    #[test]
    fn build_chart_dispatch_and_options() {
        let mut spec = indexmap::IndexMap::new();
        spec.insert("kind".into(), Value::String("bar".into()));
        spec.insert("labels".into(), Value::Array(labels(&["A"])));
        spec.insert("values".into(), Value::Array(numbers(&[1.0])));
        spec.insert("orientation".into(), Value::String("horizontal".into()));
        spec.insert("width".into(), Value::Int(400));
        spec.insert("height".into(), Value::Int(200));
        spec.insert("color".into(), Value::String("#123456".into()));
        assert!(build_chart(&spec).unwrap().contains("#123456"));

        spec.insert("kind".into(), Value::String("line".into()));
        assert!(build_chart(&spec).unwrap().contains("<polyline"));
        spec.insert("kind".into(), Value::String("pie".into()));
        assert!(build_chart(&spec).unwrap().contains("<path"));
        spec.insert("kind".into(), Value::String("donut".into()));
        assert!(build_chart(&spec).unwrap().contains("<circle"));
        spec.insert("kind".into(), Value::String("area".into()));
        assert!(build_chart(&spec).unwrap().contains("<polygon"));
        spec.insert("kind".into(), Value::String("bubble".into()));
        assert!(build_chart(&spec).is_err());

        spec.insert("kind".into(), Value::String("bar".into()));
        spec.insert("orientation".into(), Value::String("sideways".into()));
        assert!(build_chart(&spec).is_err());
        spec.insert("orientation".into(), Value::String("vertical".into()));
        spec.insert("width".into(), Value::Int(-1));
        assert!(build_chart(&spec).is_err());
        spec.insert("width".into(), Value::String("wide".into()));
        assert!(build_chart(&spec).is_err());
    }

    #[test]
    fn pie_and_sparkline_edges() {
        assert!(pie_chart(&labels(&["A"]), &numbers(&[0.0]), 200, 100, None, false).is_err());
        assert!(pie_chart(&[], &[], 200, 100, None, false).is_err());
        let svg = pie_chart(
            &labels(&["A", "B"]),
            &numbers(&[1.0, 2.0]),
            200,
            100,
            Some(&["#111111".into(), "#222222".into()]),
            false,
        )
        .unwrap();
        assert!(svg.contains("#111111") && svg.contains("#222222"));

        let scalar = sparkline(&Value::Float(5.0), "line", 96, 28, "#000").unwrap();
        assert_eq!(scalar.matches("<circle").count(), 1);
        assert_eq!(sparkline(&Value::Array(vec![]), "bar", 96, 28, "#000").unwrap(), "");
        assert!(sparkline(&Value::Array(vec![Value::Int(1)]), "area", 96, 28, "#000").is_err());
        assert_eq!(
            sparkline(&Value::Array(vec![Value::Int(1)]), "bar", 96, 28, "#000")
                .unwrap()
                .matches("<rect")
                .count(),
            1
        );
    }

    #[test]
    fn horizontal_bar_structure() {
        let svg = horizontal_bar_chart(&labels(&["A", "B"]), &numbers(&[1.0, 2.0]), 400, 200, "#0A2F46").unwrap();
        assert!(svg.contains("A") && svg.contains("B"));
        assert_eq!(svg.matches("<rect").count(), 2);
        assert!(bar_chart(&labels(&["A"]), &numbers(&[1.0]), 400, 200, "#0A2F46", "horizontal").is_ok());
        assert!(bar_chart(&labels(&["A"]), &numbers(&[1.0]), 400, 200, "#0A2F46", "vertical").is_ok());
        assert!(bar_chart(&labels(&["A"]), &numbers(&[1.0]), 400, 200, "#0A2F46", "diagonal").is_err());
    }

    #[test]
    fn extra_chart_kinds_render_svg() {
        use serde_json::json;

        let label_list = labels(&["Jan", "Fev", "Mar"]);
        let value_list = numbers(&[10.0, 20.0, 15.0]);
        assert!(area_chart(&label_list, &value_list, 600, 300, "#000").unwrap().contains("<polygon"));
        assert!(scatter_chart(&label_list, &value_list, 600, 300, "#000")
            .unwrap()
            .contains("<circle"));

        let gauge = gauge_chart(&Value::Int(42), 0.0, 100.0, "Score", 300, 170, "#000").unwrap();
        assert!(gauge.contains("Gauge: 42"), "{gauge}");
        assert!(gauge_chart(&Value::Int(1), 10.0, 0.0, "", 300, 170, "#000").is_err());

        let series = vec![Value::from_json(json!([1, 2, 3])), Value::from_json(json!([2, 1, 1]))];
        assert!(stacked_bar_chart(&label_list, &series, 600, 300, None).unwrap().contains("<rect"));

        let matrix = vec![Value::from_json(json!([1.0, 2.0])), Value::from_json(json!([3.0, 4.0]))];
        let rows = labels(&["A", "B"]);
        let columns = labels(&["X", "Y"]);
        assert!(heatmap_chart(&rows, &matrix, Some(&columns), 600, None, "#f1f5f9", "#0A2F46")
            .unwrap()
            .contains("<rect"));

        assert!(radar_chart(&label_list, &value_list, 400, 400, "#000", 4)
            .unwrap()
            .contains("<polygon"));
        assert!(radar_chart(&labels(&["A", "B"]), &numbers(&[1.0, 2.0]), 400, 400, "#000", 4).is_err());
        assert!(waterfall_chart(&label_list, &value_list, 600, 300, "#1B7A3D", "#B03A3A")
            .unwrap()
            .contains("<rect"));

        let spec = Value::from_json(json!({"kind": "area", "labels": ["A"], "values": [1]}));
        assert!(build_chart(spec.as_object().unwrap()).is_ok());
    }

    #[test]
    fn treemap_chart_lays_out_tiles() {
        use serde_json::json;

        let svg = treemap_chart(
            &labels(&["Alpha", "Beta", "Gamma", "<tiny>"]),
            &numbers(&[50.0, 30.0, 20.0, 0.0]),
            400,
            200,
            None,
        )
        .unwrap();
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<rect").count(), 3);
        assert!(svg.contains("Alpha") && svg.contains("Beta") && svg.contains("Gamma"));
        assert!(!svg.contains("<tiny>"));
        assert!(svg.contains("&lt;tiny&gt;"));
        assert!(svg.contains("font-size=\"11\""));

        let colors = vec!["#ff0000".to_string(), "#00ff00".to_string()];
        let svg = treemap_chart(&labels(&["A", "B"]), &numbers(&[1.0, 2.0]), 300, 200, Some(&colors)).unwrap();
        assert!(svg.contains("#ff0000") && svg.contains("#00ff00"), "{svg}");

        let spec = Value::from_json(json!({"kind": "treemap", "labels": ["A", "B"], "values": [1, 2]}));
        let built = build_chart(spec.as_object().unwrap()).unwrap();
        assert!(built.contains("Treemap chart: A, B"), "{built}");
        assert!(treemap_chart(&labels(&["A"]), &numbers(&[0.0]), 100, 100, None).is_err());
        assert!(treemap_chart(&labels(&["A"]), &numbers(&[-1.0]), 100, 100, None).is_err());
        let error = build_chart(&IndexMap::from([("kind".to_string(), Value::String("nope".to_string()))]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("treemap"), "{error}");
    }

    #[test]
    fn funnel_chart_stacks_stages() {
        use serde_json::json;

        let svg = funnel_chart(
            &labels(&["Visits", "Signups", "Paid", "<raw>"]),
            &numbers(&[100.0, 50.0, 25.0, 0.0]),
            600,
            300,
            None,
        )
        .unwrap();
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<polygon").count(), 4);
        assert!(svg.contains("Visits") && svg.contains("100 (57%)"), "{svg}");
        assert!(svg.contains("Paid") && svg.contains("25 (14%)"), "{svg}");
        assert!(svg.contains("0 (0%)"), "{svg}");
        assert!(!svg.contains("<raw>"));
        assert!(svg.contains("&lt;raw&gt;"));
        assert!(svg.contains("Funnel chart: Visits, Signups, Paid"), "{svg}");

        let colors = vec!["#ff0000".to_string(), "#00ff00".to_string()];
        let svg = funnel_chart(&labels(&["A", "B"]), &numbers(&[2.0, 1.0]), 300, 200, Some(&colors)).unwrap();
        assert!(svg.contains("#ff0000") && svg.contains("#00ff00"), "{svg}");

        let spec = Value::from_json(json!({"kind": "funnel", "labels": ["A", "B"], "values": [2, 1]}));
        assert!(build_chart(spec.as_object().unwrap()).unwrap().contains("<polygon"));
        assert!(funnel_chart(&labels(&["A"]), &numbers(&[0.0]), 100, 100, None).is_err());
        assert!(funnel_chart(&labels(&["A"]), &numbers(&[-1.0]), 100, 100, None).is_err());
        let error = build_chart(&IndexMap::from([("kind".to_string(), Value::String("nope".to_string()))]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("funnel"), "{error}");
    }

    #[test]
    fn bullet_chart_draws_bands_bar_and_target() {
        use serde_json::json;

        let svg = bullet_chart(
            &labels(&["Revenue", "<Profit>"]),
            &numbers(&[80.0, 20.0]),
            &numbers(&[100.0, 50.0]),
            600,
            120,
            "#0A2F46",
            "#B03A3A",
        )
        .unwrap();
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<rect").count(), 8);
        assert_eq!(svg.matches("<line").count(), 2);
        assert!(svg.contains(r##"fill="#0A2F46""##) && svg.contains(r##"stroke="#B03A3A""##));
        assert!(svg.contains("Revenue") && svg.contains("&lt;Profit&gt;"));
        assert!(!svg.contains("<Profit>"));
        assert!(svg.contains("<title>Revenue: 80</title>") && svg.contains("<title>Target: 100</title>"));
        assert!(svg.contains("Bullet chart: Revenue, &lt;Profit&gt;"), "{svg}");

        let spec = Value::from_json(json!({
            "kind": "bullet",
            "labels": ["A"],
            "values": [5],
            "targets": [10],
            "target_color": "#ff0000"
        }));
        let built = build_chart(spec.as_object().unwrap()).unwrap();
        assert!(built.contains("#ff0000"), "{built}");
        assert!(bullet_chart(&labels(&["A"]), &numbers(&[1.0]), &numbers(&[2.0, 3.0]), 300, 100, "#000", "#f00").is_err());
        assert!(bullet_chart(
            &labels(&["A"]),
            &numbers(&[1.0]),
            &[Value::String("x".into())],
            300,
            100,
            "#000",
            "#f00"
        )
        .is_err());
        assert!(bullet_chart(&labels(&["A"]), &numbers(&[1.0]), &numbers(&[-2.0]), 300, 100, "#000", "#f00").is_err());
        assert!(bullet_chart(&labels(&["A"]), &numbers(&[-1.0]), &numbers(&[2.0]), 300, 100, "#000", "#f00").is_err());
    }

    #[test]
    fn box_plot_chart_summarizes_groups() {
        use serde_json::json;

        let svg = box_plot_chart(
            &labels(&["<A>", "B"]),
            &[Value::from_json(json!([1, 2, 3, 4, 100])), Value::from_json(json!([10, 12, 14]))],
            600,
            300,
            "#0A2F46",
            "#B03A3A",
        )
        .unwrap();
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<rect").count(), 2);
        assert_eq!(svg.matches("<circle").count(), 1);
        assert_eq!(svg.matches("<line").count(), 11);
        assert!(svg.contains("&lt;A&gt;") && !svg.contains("<A>"));
        assert!(svg.contains("<title>&lt;A&gt;: median 3, Q1 2, Q3 4</title>"), "{svg}");
        assert!(svg.contains("<title>100</title>"), "{svg}");
        assert!(svg.contains(r##"fill="#B03A3A""##), "{svg}");
        assert!(svg.contains("Box plot chart: &lt;A&gt;, B"), "{svg}");

        let flat = box_plot_chart(&[], &numbers(&[1.0, 2.0, 3.0]), 300, 200, "#000", "#f00").unwrap();
        assert_eq!(flat.matches("<rect").count(), 1);
        assert_eq!(flat.matches("<circle").count(), 0);

        let spec = Value::from_json(json!({
            "kind": "boxplot",
            "labels": ["G"],
            "values": [[1, 2, 3, 4, 100]],
            "outlier_color": "#ff0000"
        }));
        let built = build_chart(spec.as_object().unwrap()).unwrap();
        assert!(built.contains("#ff0000") && built.contains("<circle"), "{built}");
        let alias = Value::from_json(json!({"kind": "box", "values": [1, 2, 3, 4, 100]}));
        assert!(build_chart(alias.as_object().unwrap()).unwrap().contains("<circle"));

        let groups = [Value::from_json(json!([1])), Value::from_json(json!([2, 3, 4]))];
        assert!(box_plot_chart(&labels(&["A"]), &groups, 300, 200, "#000", "#f00").is_err());
        let strings = [Value::Array(vec![Value::String("x".into())])];
        assert!(box_plot_chart(&labels(&["A"]), &strings, 300, 200, "#000", "#f00").is_err());
        let empty_group = [Value::Array(Vec::new())];
        assert!(box_plot_chart(&labels(&["A"]), &empty_group, 300, 200, "#000", "#f00").is_err());
        let numbers_only_empty: Vec<Value> = Vec::new();
        assert!(box_plot_chart(&[], &numbers_only_empty, 300, 200, "#000", "#f00").is_err());
        let mixed = [Value::Int(1), Value::from_json(json!([2]))];
        assert!(box_plot_chart(&[], &mixed, 300, 200, "#000", "#f00").is_err());
        let error = build_chart(&IndexMap::from([("kind".to_string(), Value::String("nope".to_string()))]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("boxplot"), "{error}");
    }

    #[test]
    fn histogram_chart_bins_values() {
        use serde_json::json;

        let svg = histogram_chart(&numbers(&[1.0, 2.0, 2.0, 3.0, 4.0]), 600, 300, "#0A2F46", Some(2)).unwrap();
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<rect").count(), 2);
        assert!(svg.contains("Histogram chart: 5 values, 2 bins"), "{svg}");
        assert!(svg.contains("<title>1 – 2.5: 3</title>"), "{svg}");
        assert!(svg.contains("<title>2.5 – 4: 2</title>"), "{svg}");

        let default_bins = histogram_chart(&numbers(&[1.0, 2.0, 3.0, 4.0]), 400, 200, "#000", None).unwrap();
        assert_eq!(default_bins.matches("<rect").count(), 2);
        let single = histogram_chart(&numbers(&[5.0]), 300, 150, "#000", Some(3)).unwrap();
        assert_eq!(single.matches("<rect").count(), 1);

        let spec = Value::from_json(json!({"kind": "histogram", "values": [1, 2, 2, 3, 4], "bins": 2}));
        let built = build_chart(spec.as_object().unwrap()).unwrap();
        assert!(built.contains("<rect") && built.contains("Histogram chart"), "{built}");
        assert!(histogram_chart(&[], 300, 200, "#000", None).is_err());
        assert!(histogram_chart(&[Value::String("x".into())], 300, 200, "#000", None).is_err());
        assert!(histogram_chart(&numbers(&[1.0]), 300, 200, "#000", Some(0)).is_err());
        assert!(build_chart(&IndexMap::from([
            ("kind".to_string(), Value::String("histogram".to_string())),
            ("values".to_string(), Value::from_json(json!([1, 2]))),
            ("bins".to_string(), Value::from_json(json!(-1))),
        ]))
        .is_err());
    }

    #[test]
    fn build_chart_covers_remaining_kinds_and_errors() {
        use serde_json::json;

        let spec = |value: serde_json::Value| Value::from_json(value).as_object().unwrap().clone();
        let svg = build_chart(&spec(json!({
            "kind": "gauge", "values": [42], "minimum": 0, "maximum": 100,
            "label": "Score", "width": 300, "height": 170, "color": "#000"
        })))
        .unwrap();
        assert!(svg.contains("Gauge: 42"), "{svg}");
        assert!(build_chart(&spec(json!({"kind": "gauge", "values": []}))).is_err());

        let svg = build_chart(&spec(json!({
            "kind": "stacked", "labels": ["A", "B"], "series": [[1, 2], [2, 1]],
            "colors": ["#111111", 5, "#222222"]
        })))
        .unwrap();
        assert!(svg.contains("#111111") && svg.contains("#222222"), "{svg}");
        assert!(build_chart(&spec(json!({"kind": "stacked", "labels": [], "values": [1]}))).is_err());
        assert!(build_chart(&spec(json!({"kind": "stacked", "labels": ["A"], "series": ["bad"]}))).is_err());
        assert!(build_chart(&spec(json!({"kind": "stacked", "labels": ["A"], "series": [[1, 2]]}))).is_err());

        let svg = build_chart(&spec(json!({
            "kind": "heatmap", "labels": ["A"], "values": [[1, 2]],
            "col_labels": ["X", "Y"], "height": 120,
            "min_color": "#000000", "max_color": "#ffffff"
        })))
        .unwrap();
        assert!(svg.contains("X") && svg.contains("Y"), "{svg}");
        assert!(build_chart(&spec(json!({"kind": "heatmap", "labels": ["A"], "values": [1]}))).is_err());
        assert!(build_chart(&spec(json!({"kind": "heatmap", "labels": [], "values": []}))).is_err());
        assert!(build_chart(&spec(json!({"kind": "heatmap", "labels": ["A", "B"], "values": [[1], [1, 2]]}))).is_err());

        assert!(build_chart(&spec(json!({
            "kind": "radar", "labels": ["A", "B", "C"], "values": [1, 2, 3], "width": 400, "height": 400
        })))
        .unwrap()
        .contains("<polygon"));
        let svg = build_chart(&spec(json!({
            "kind": "waterfall", "labels": ["A", "B"], "values": [5, -2], "negative_color": "#ff0000"
        })))
        .unwrap();
        assert!(svg.contains("#ff0000"), "{svg}");
        for kind in ["pie", "treemap", "funnel"] {
            let svg = build_chart(&spec(json!({
                "kind": kind, "labels": ["A", "B"], "values": [1, 2], "colors": ["#111111", 3]
            })))
            .unwrap();
            assert!(svg.contains("#111111"), "{kind}: {svg}");
        }
        let svg = build_chart(&spec(json!({
            "kind": "bullet", "labels": ["A"], "values": [5], "targets": [10]
        })))
        .unwrap();
        assert!(svg.contains("<svg"), "{svg}");

        assert!(histogram_chart(&numbers(&[f64::NAN]), 300, 200, "#000", None).is_err());
        assert!(box_plot_chart(&labels(&["A"]), &numbers(&[f64::INFINITY]), 300, 200, "#000", "#f00").is_err());
        assert!(box_plot_chart(
            &labels(&["A"]),
            &[Value::Array(vec![Value::Float(f64::NAN)])],
            300,
            200,
            "#000",
            "#f00"
        )
        .is_err());
        assert_eq!(format_g(f64::INFINITY), pyops::py_float_str(f64::INFINITY));
        assert_eq!(fill_text_color("bad"), "#111111");
        assert_eq!(color_scale_fill(5.0, 2.0, 2.0, "#000000", "#ffffff").unwrap(), "#808080");
        assert!(color_scale_fill(1.0, 0.0, 1.0, "red", "#ffffff").is_err());

        let svg = treemap_chart(
            &labels(&["A", "B", "C", "D", "E"]),
            &numbers(&[50.0, 30.0, 10.0, 5.0, 5.0]),
            400,
            200,
            None,
        )
        .unwrap();
        assert!(svg.contains("E"), "{svg}");
        let one = box_plot_chart(&labels(&["Only"]), &numbers(&[7.0]), 300, 200, "#000", "#f00").unwrap();
        assert!(one.contains("Only"), "{one}");
    }
}
