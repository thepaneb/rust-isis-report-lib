use super::*;

pub(super) fn run_structure(input: &Path, password_env: Option<&str>, json: bool) -> Result<()> {
    let pdf = std::fs::read(input).map_err(|error| Error::option_field("input", format!("Cannot read PDF {input:?}: {error}")))?;
    let password = match password_env {
        Some(variable) => Some(read_env_password(variable, "PDF")?),
        None => None,
    };
    let tree = crate::inspect_pdf_structure(&pdf, password.as_deref()).map_err(|error| Error::pdf_field("pdf", error.to_string()))?;
    if json {
        let text = serde_json::to_string_pretty(&tree.to_json())
            .map_err(|error| Error::option_field("json", format!("Cannot encode the structure as JSON: {error}")))?;
        println!("{text}");
    } else {
        print!("{}", crate::structure_text(&tree));
    }
    Ok(())
}

pub(super) fn run_skill(output: Option<&Path>) -> Result<()> {
    let text = crate::agent_skill();
    match output {
        Some(path) => {
            std::fs::write(path, text.as_bytes()).map_err(Error::from)?;
            println!("{}", path.display());
        }
        None => {
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
        }
    }
    Ok(())
}

pub(super) fn validation_json(report: &Value) -> Result<String> {
    serde_json::to_string_pretty(&report.to_json())
        .map_err(|error| Error::option_field("json", format!("Cannot encode the validation report as JSON: {error}")))
}

pub(super) fn print_validation_text(summary: &Value) {
    if summary.get("valid").and_then(Value::as_bool).unwrap_or(true) {
        println!("valid");
    } else {
        println!("invalid");
    }
    if let Some(title) = summary.get("title").and_then(Value::as_str).filter(|title| !title.is_empty()) {
        println!("title: {title}");
    }
    if let Some(locale) = summary.get("locale").and_then(Value::as_str).filter(|locale| !locale.is_empty()) {
        println!("locale: {locale}");
    }
    if let Some(tables) = summary.get("tables").and_then(Value::as_array) {
        println!("tables: {}", tables.len());
        for table in tables {
            let key = table.get("key").and_then(Value::as_str).unwrap_or_default();
            let rows = table.get("rows").and_then(Value::as_i64).unwrap_or(0);
            let columns = table.get("columns").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
            println!("  {key}: {rows} rows, {columns} columns");
        }
    }
    println!("summary: {}", summary.get("summary").and_then(Value::as_i64).unwrap_or(0));
    println!("sections: {}", summary.get("sections").and_then(Value::as_i64).unwrap_or(0));
    if let Some(template) = summary.get("template") {
        let name = template.get("name").and_then(Value::as_str).unwrap_or_default();
        println!("template: {name}");
        let variables = template
            .get("variables")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        println!("template variables: {variables}");
        let unknown = template
            .get("unknown_variables")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        if unknown.is_empty() {
            println!("template unknown: none");
        } else {
            println!("template unknown: {unknown}");
        }
    }
    if let Some(errors) = summary.get("errors").and_then(Value::as_array) {
        for error in errors {
            println!("error: {}", error.get("message").and_then(Value::as_str).unwrap_or_default());
        }
    }
}
