//! Fitness function for the module dependency rule.
//!
//! The crate is a single package with feature-gated modules, so the layering
//! is enforced here instead of by the compiler: the domain never references
//! the services, adapters or infrastructure that surround it, and the outer
//! layers only point inward.
//!
//! Add a module to the matching layer when you create one; the
//! `every_module_is_classified` test fails otherwise.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Pure domain: values, payload, layout, formatting, charts, exports shapes.
const DOMAIN: &[&str] = &[
    "charts",
    "crosstab",
    "error",
    "formatting",
    "layout",
    "media",
    "options",
    "payload",
    "pdf",
    "pyops",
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
    "pdf_attachments",
    "pdf_backend",
    "rendering",
    "report",
    "signing",
];

/// Infrastructure that the application may still reach directly: `rendering`
/// is the HTML stage the pipeline orchestrates.
const APPLICATION_ALLOWED: &[&str] = &["rendering"];

fn source_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Production code only: modules keep their `#[cfg(test)]` tests at the end of
/// the file, and tests may exercise the public API across layers. Line comments
/// are dropped because documentation links do not create dependencies.
fn source(module: &str) -> String {
    let path = source_dir().join(format!("{module}.rs"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let production = match text.find("#[cfg(test)]") {
        Some(position) => &text[..position],
        None => &text,
    };
    production
        .lines()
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
fn every_module_is_classified() {
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(source_dir()).unwrap() {
        let path = entry.unwrap().path();
        let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if path.extension().is_some_and(|extension| extension == "rs") && name != "lib" {
            found.insert(name.to_string());
        }
    }
    let mut classified = BTreeSet::new();
    for module in DOMAIN.iter().chain(APPLICATION).chain(OUTER) {
        classified.insert((*module).to_string());
    }
    assert_eq!(
        found, classified,
        "classify every module in DOMAIN, APPLICATION or OUTER (and keep the lists in sync)"
    );
}
