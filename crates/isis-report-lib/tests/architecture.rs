//! Fitness function for the module dependency rule.
//!
//! The crate is a single package with feature-gated modules, so the layering
//! is enforced here instead of by the compiler: the domain never references
//! the services, adapters or infrastructure that surround it, and the outer
//! layers only point inward.
//!
//! Add a module to the matching layer when you create one; the
//! `every_module_is_classified` test fails otherwise.

#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Pure domain: values, payload, layout, formatting, charts, exports shapes.
const DOMAIN: &[&str] = &[
    "charts",
    "themes",
    "codes",
    "crosstab",
    "error",
    "formatting",
    "layout",
    "media",
    "options",
    "payload",
    "pdf",
    "pyops",
    "tabular",
    "text",
    "toon",
    "value",
];

/// Application services that orchestrate the domain.
const APPLICATION: &[&str] = &["service"];

/// Entry points and adapters (interface + infrastructure + facade).
const OUTER: &[&str] = &[
    "api",
    "cli",
    "export",
    "inputs",
    "logging",
    "mcp",
    "pades",
    "pdf_attachments",
    "pdf_backend",
    "python",
    "rendering",
    "report",
    "signing",
    "skills",
    "wasm",
];

/// Infrastructure that the application may still reach directly: `rendering`
/// is the HTML stage the pipeline orchestrates.
const APPLICATION_ALLOWED: &[&str] = &["rendering"];

fn source_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` file grouped by its root module: `pdf_backend/pool.rs` belongs
/// to `pdf_backend`, and `bin/` targets are not library modules.
fn module_files() -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    let mut directories = vec![source_dir()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            if !path.extension().is_some_and(|extension| extension == "rs") {
                continue;
            }
            let relative = path.strip_prefix(source_dir()).unwrap();
            let first = relative.components().next().unwrap().as_os_str().to_string_lossy().to_string();
            let root = first.trim_end_matches(".rs").to_string();
            if root != "lib" && root != "bin" {
                files.push((root, path));
            }
        }
    }
    files
}

/// Production code only: modules keep their `#[cfg(test)]` tests at the end of
/// the file, and tests may exercise the public API across layers. Line comments
/// are dropped because documentation links do not create dependencies.
fn source(module: &str) -> String {
    let mut text = String::new();
    for (root, path) in module_files() {
        if root != module {
            continue;
        }
        let file = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        match file.find("#[cfg(test)]") {
            Some(position) => text.push_str(&file[..position]),
            None => text.push_str(&file),
        }
        text.push('\n');
    }
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `source` references `module` through `crate::module`,
/// `crate::module::item` or a braced import such as `crate::{module::Item}`.
fn references(source: &str, module: &str) -> bool {
    if source.contains(&format!("crate::{module}")) {
        return true;
    }
    let mut rest = source;
    while let Some(position) = rest.find("crate::{") {
        let after = &rest[position + "crate::{".len()..];
        let end = after.find('}').unwrap_or(after.len());
        let group = &after[..end];
        if group
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|token| token == module)
        {
            return true;
        }
        rest = &after[end..];
    }
    false
}

fn assert_no_reference(from: &str, forbidden: &[&str], reason: &str) {
    let source = source(from);
    for module in forbidden {
        assert!(
            !references(&source, module),
            "{from}.rs must not reference crate::{module}: {reason}"
        );
    }
}

#[test]
fn the_domain_does_not_reference_the_outer_layers() {
    let outer: Vec<&str> = APPLICATION.iter().chain(OUTER).copied().collect();
    for module in DOMAIN {
        assert_no_reference(
            module,
            &outer,
            "the domain stays independent of services, adapters and infrastructure",
        );
    }
}

#[test]
fn the_application_does_not_reference_the_interface() {
    let interface: Vec<&str> = OUTER
        .iter()
        .copied()
        .filter(|module| !APPLICATION_ALLOWED.contains(module))
        .collect();
    for module in APPLICATION {
        assert_no_reference(module, &interface, "services must not depend on entry points or adapters");
    }
}

#[test]
fn the_infrastructure_does_not_reference_the_pipeline() {
    let pipeline: Vec<&str> = APPLICATION
        .iter()
        .chain(["api", "cli", "export", "inputs", "rendering", "report"].iter())
        .copied()
        .collect();
    for module in ["pdf_backend", "pdf_attachments"] {
        assert_no_reference(module, &pipeline, "infrastructure must not depend on the services or the interface");
    }
}

#[test]
fn the_value_module_does_not_depend_on_pyops() {
    assert_no_reference(
        "value",
        &["pyops"],
        "Python semantics depend on the value type, never the other way around",
    );
}

#[test]
fn pdf_backend_internals_are_not_used_by_unrelated_adapters() {
    // The PDF engine is infrastructure behind the PdfRenderer port. Only the
    // facade/service/report/api glue and pdf types may reference it directly.
    let allowed = ["api", "cli", "lib", "pdf", "pdf_attachments", "pdf_backend", "report", "service"];
    for (module, _) in module_files() {
        if allowed.contains(&module.as_str()) {
            continue;
        }
        assert_no_reference(
            &module,
            &["pdf_backend"],
            "use PdfRenderer/service/report APIs instead of reaching into pdf_backend internals",
        );
    }
}

#[test]
fn every_module_is_classified() {
    let found: BTreeSet<String> = module_files().into_iter().map(|(root, _)| root).collect();
    let mut classified = BTreeSet::new();
    for module in DOMAIN.iter().chain(APPLICATION).chain(OUTER) {
        classified.insert((*module).to_string());
    }
    assert_eq!(
        found, classified,
        "classify every module in DOMAIN, APPLICATION or OUTER (and keep the lists in sync)"
    );
}
