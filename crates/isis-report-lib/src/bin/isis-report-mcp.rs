//! MCP server entry point (feature `mcp`): report tools over stdio.

fn main() -> std::process::ExitCode {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    match isis_report_lib::serve(stdin.lock(), stdout.lock()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("isis-report-mcp: error: {error}");
            std::process::ExitCode::from(2)
        }
    }
}
