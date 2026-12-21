//! `PyO3` bindings for the browser-free exports.
//!
//! Built with the `python` feature (an extension module, `isis_report_rs`), so
//! the Python reference implementation can opt into the Rust code path. Set
//! `PYO3_BUILD_EXTENSION_MODULE=1` when producing the extension itself (pyo3
//! skips linking libpython then); tests link normally. The PDF backend is
//! native-only and not exposed here.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
#[cfg(any(feature = "xlsx", feature = "parquet"))]
use pyo3::types::PyBytes;

use crate::api;
use crate::error::Error;
use crate::inputs::from_json_str;
use crate::value::Value;

fn payload(json: &str) -> PyResult<Value> {
    from_json_str(json, None, None).map_err(py_error)
}

fn py_error(error: Error) -> PyErr {
    PyValueError::new_err(error.to_string())
}

/// Render the intermediate HTML for a JSON payload.
#[pyfunction]
fn render_html(payload_json: &str) -> PyResult<String> {
    api::render_html(&payload(payload_json)?, None, "tabular.jinja", false, None).map_err(py_error)
}

/// Render the visible-only, sanitized plain-text export for a JSON payload.
#[pyfunction]
fn render_text(payload_json: &str) -> PyResult<String> {
    api::render_text(&payload(payload_json)?, true, None).map_err(py_error)
}

/// Generate CSV text for a JSON payload.
#[pyfunction]
#[pyo3(signature = (payload_json, delimiter=',', bom=false))]
fn generate_csv(payload_json: &str, delimiter: char, bom: bool) -> PyResult<String> {
    api::generate_csv(&payload(payload_json)?, delimiter, bom, None).map_err(py_error)
}

/// Generate GitHub-flavored Markdown text for a JSON payload.
#[pyfunction]
fn generate_markdown(payload_json: &str) -> PyResult<String> {
    api::generate_markdown(&payload(payload_json)?, None).map_err(py_error)
}

/// Generate a JSON dataset document for a JSON payload.
#[pyfunction]
fn generate_json(payload_json: &str) -> PyResult<String> {
    api::generate_json(&payload(payload_json)?, None).map_err(py_error)
}

/// Generate JSON Lines rows for a JSON payload.
#[pyfunction]
fn generate_jsonl(payload_json: &str) -> PyResult<String> {
    api::generate_jsonl(&payload(payload_json)?, None).map_err(py_error)
}

/// Generate an XLSX workbook for a JSON payload.
#[cfg(feature = "xlsx")]
#[pyfunction]
fn generate_xlsx<'py>(py: Python<'py>, payload_json: &str) -> PyResult<Bound<'py, PyBytes>> {
    let bytes = api::generate_xlsx(&payload(payload_json)?, None).map_err(py_error)?;
    Ok(PyBytes::new(py, &bytes))
}

/// Generate Parquet bytes for one report table of a JSON payload.
#[cfg(feature = "parquet")]
#[pyfunction]
#[pyo3(signature = (payload_json, table=None))]
fn write_parquet<'py>(py: Python<'py>, payload_json: &str, table: Option<&str>) -> PyResult<Bound<'py, PyBytes>> {
    let bytes = api::generate_parquet(&payload(payload_json)?, table, None).map_err(py_error)?;
    Ok(PyBytes::new(py, &bytes))
}

/// JSON Schema of the payload, as a JSON string.
#[pyfunction]
fn payload_schema() -> PyResult<String> {
    serde_json::to_string_pretty(&crate::inputs::payload_schema()).map_err(|error| PyValueError::new_err(error.to_string()))
}

/// The `isis_report_rs` extension module.
#[pymodule]
fn isis_report_rs(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("__doc__", "Rust implementation of isis-report-lib (browser-free exports).")?;
    module.add_function(wrap_pyfunction!(render_html, module)?)?;
    module.add_function(wrap_pyfunction!(render_text, module)?)?;
    module.add_function(wrap_pyfunction!(generate_csv, module)?)?;
    module.add_function(wrap_pyfunction!(generate_markdown, module)?)?;
    module.add_function(wrap_pyfunction!(generate_json, module)?)?;
    module.add_function(wrap_pyfunction!(generate_jsonl, module)?)?;
    #[cfg(feature = "xlsx")]
    module.add_function(wrap_pyfunction!(generate_xlsx, module)?)?;
    #[cfg(feature = "parquet")]
    module.add_function(wrap_pyfunction!(write_parquet, module)?)?;
    module.add_function(wrap_pyfunction!(payload_schema, module)?)?;
    Ok(())
}
