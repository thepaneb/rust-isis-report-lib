//! Run the optional veraPDF tests through Docker without installing veraPDF.
//!
//! ```console
//! cargo build --example verapdf_docker
//! VERAPDF=target/debug/examples/verapdf_docker cargo test -p isis-report-lib --features pdf \
//!   verapdf_ -- --ignored --test-threads=1
//! ```
//!
//! The wrapper translates the fixed CLI shape used by the tests
//! (`--flavour X --format Y <file>`) into a `verapdf/cli` container with the
//! file's directory mounted at `/data`. It requires Docker and network access
//! for the first image pull.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut flavour = None;
    let mut format = None;
    let mut path: Option<PathBuf> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--flavour" => {
                flavour = args.get(index + 1).cloned();
                index += 2;
            }
            "--format" => {
                format = args.get(index + 1).cloned();
                index += 2;
            }
            other => {
                path = Some(PathBuf::from(other));
                index += 1;
            }
        }
    }
    let (Some(flavour), Some(format), Some(path)) = (flavour, format, path) else {
        eprintln!("usage: verapdf_docker --flavour <profile> --format <text|xml> <file>");
        return ExitCode::from(2);
    };
    let path = if path.is_absolute() {
        path
    } else {
        match std::env::current_dir().map(|directory| directory.join(&path)) {
            Ok(path) => path,
            Err(error) => {
                eprintln!("cannot resolve {}: {error}", path.display());
                return ExitCode::from(2);
            }
        }
    };
    if !path.is_file() {
        eprintln!("not a file: {}", path.display());
        return ExitCode::from(2);
    }
    let (Some(directory), Some(name)) = (path.parent(), path.file_name()) else {
        eprintln!("invalid path: {}", path.display());
        return ExitCode::from(2);
    };
    let mount = format!("{}:/data", directory.display());
    let status = Command::new("docker")
        .args(["run", "--rm", "-v", &mount, "verapdf/cli"])
        .args(["--flavour", &flavour, "--format", &format])
        .arg(format!("/data/{}", name.to_string_lossy()))
        .status();
    match status {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(error) => {
            eprintln!("cannot run docker: {error}");
            ExitCode::from(2)
        }
    }
}
