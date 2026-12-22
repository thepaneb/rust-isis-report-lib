//! Command-line interface: `isis-report generate|render|schema|keygen|sign|verify`
//! and `isis-report attachments list|extract`.

use std::ffi::{OsStr, OsString};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use indexmap::IndexMap;

use crate::api::{
    generate_json, generate_jsonl, generate_markdown, generate_parquet, generate_xlsx_with_options, render_diff_input, render_html,
    render_text, unified_diff,
};
use crate::error::{Error, Result};
use crate::inputs::{
    from_csv_reader_with_options, from_json_reader_with_options, from_jsonl_reader_with_options, from_markdown_reader_with_options,
    from_toon_reader_with_options, payload_schema, ReadOptions,
};
use crate::options::{CsvOptions, RenderOptions, TextOptions, XlsxOptions};
use crate::payload::{Limits, DEFAULT_MAX_BYTES, DEFAULT_MAX_ROWS};
use crate::report::Report;
use crate::service::ReportService;
use crate::signing::{generate_ed25519_keypair, generate_hmac_key, sign_pdf, verify_pdf, KeyMaterial, SignatureAlg};
use crate::value::Value;

#[cfg(feature = "pdf")]
use crate::{FacturX, FacturXLevel, PageFormat, PdfAConformance, PdfAttachment, PdfEncryption, PdfMetadata, PdfPermissions, PdfProfile};

#[derive(Debug, Parser)]
#[command(
    name = "isis-report",
    version,
    about = "Generate tabular reports from JSON, JSONL, TOON or CSV files.",
    after_help = "Run `isis-report attachments --help` to list or extract embedded files from a PDF."
)]
/// Parsed CLI arguments.
///
/// [`parse_from`] parses the full binary surface, including the PDF-only
/// flags that are not fields of [`GenerateArgs`].
#[non_exhaustive]
pub struct Cli {
    /// Selected subcommand.
    #[command(subcommand)]
    pub command: Command,
}

/// CLI subcommands.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Generate a report (PDF, XLSX, CSV, HTML or text).
    Generate(GenerateArgs),
    /// Render HTML or plain text (no browser needed).
    Render(RenderArgs),
    /// Serve a live HTML preview of a report on localhost.
    Serve(ServeArgs),
    /// Scaffold a starter report project (optionally inferring a payload from data).
    Init(InitArgs),
    /// Lint a template against the rendering context.
    Lint(LintArgs),
    /// Compare the rendered output of two payloads.
    Diff(DiffArgs),
    /// Validate a report payload and its template and print a summary.
    Validate {
        /// Input file (.json, .jsonl, .toon, .csv or .md).
        input: PathBuf,
        /// Override input format detection.
        #[arg(long, value_enum, default_value = "auto")]
        input_format: InputFormat,
        /// CSV delimiter (one ASCII character).
        #[arg(long, default_value = ",")]
        delimiter: String,
        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Operator row cap.
        #[arg(long)]
        max_rows: Option<usize>,
        /// Operator payload byte cap.
        #[arg(long)]
        max_bytes: Option<usize>,
        /// Disable operator caps.
        #[arg(long)]
        unlimited: bool,
        /// Custom template directory layered over the bundled templates.
        #[arg(long)]
        template_dir: Option<PathBuf>,
        /// Template name to validate (sections payloads use sections.jinja when the default is kept).
        #[arg(long, default_value = "tabular.jinja")]
        template_name: String,
    },
    /// Render a chart spec as an SVG file.
    Chart {
        /// Chart spec JSON file (`-` reads stdin).
        input: PathBuf,
        /// Write the SVG here instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Print the report payload JSON Schema.
    Schema {
        /// Write the schema here instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Generate a QR code as SVG.
    #[command(alias = "barcode")]
    Qr {
        /// Value to encode (`-` reads it from stdin).
        value: String,
        /// Pixel size of each module.
        #[arg(long, default_value_t = 4)]
        scale: u32,
        /// Quiet zone in modules.
        #[arg(long, default_value_t = 2)]
        border: u32,
        /// Foreground color (`#rgb`/`#rrggbb` or a CSS color name).
        #[arg(long, default_value = "#0A2F46")]
        dark: String,
        /// Background color.
        #[arg(long, default_value = "#ffffff")]
        light: String,
        /// Error-correction level (`l`, `m`, `q` or `h`).
        #[arg(long, default_value = "m")]
        error: String,
        /// Write the SVG here instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Generate a signing key.
    Keygen {
        /// Key type.
        #[arg(long, value_enum, default_value = "hmac")]
        kind: KeyKind,
        /// Private key output path.
        #[arg(short, long)]
        output: PathBuf,
        /// Optional public key output path (Ed25519).
        #[arg(long)]
        public_out: Option<PathBuf>,
    },
    /// Append a tamper-evident signature block to a PDF.
    Sign {
        /// PDF input path.
        input: PathBuf,
        /// Private key file.
        #[arg(long)]
        key_file: PathBuf,
        /// Signature algorithm.
        #[arg(long, value_enum, default_value = "hmac-sha256")]
        alg: AlgArg,
        /// Optional key id recorded in the envelope.
        #[arg(long)]
        key_id: Option<String>,
        /// Reject keys readable by other users.
        #[arg(long)]
        require_key_permissions: bool,
        /// Signed PDF output path.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Verify a signed PDF (exit 0 = valid).
    Verify {
        /// PDF to verify.
        input: PathBuf,
        /// Verification key file (repeatable).
        #[arg(long, action = clap::ArgAction::Append)]
        key_file: Vec<PathBuf>,
        /// Expected signature algorithm.
        #[arg(long, value_enum, default_value = "hmac-sha256")]
        alg: AlgArg,
        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Reject keys readable by other users.
        #[arg(long)]
        require_key_permissions: bool,
    },
    /// Inspect a PDF's encryption and permission metadata.
    Inspect {
        /// PDF file.
        input: PathBuf,
        /// Environment variable holding the password for an encrypted PDF.
        #[arg(long)]
        password_env: Option<String>,
        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Dump a PDF's structure tree (roles, alt text, MCIDs).
    Structure {
        /// PDF file.
        input: PathBuf,
        /// Environment variable holding the password for an encrypted PDF.
        #[arg(long)]
        password_env: Option<String>,
        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Print the bundled agent skill (`SKILL.md`).
    Skill {
        /// Write the skill here instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Print shell completions for the CLI.
    Completions {
        /// Target shell.
        #[arg(value_enum)]
        shell: ShellArg,
    },
    /// Print the roff man page for the CLI.
    Man,
}

/// Target shell for `isis-report completions`.
#[derive(Debug, Clone, Copy, ValueEnum)]
#[non_exhaustive]
pub enum ShellArg {
    /// Bash.
    Bash,
    /// Zsh.
    Zsh,
    /// Fish.
    Fish,
    /// PowerShell.
    PowerShell,
    /// Elvish.
    Elvish,
}

impl From<ShellArg> for clap_complete::Shell {
    fn from(shell: ShellArg) -> Self {
        match shell {
            ShellArg::Bash => Self::Bash,
            ShellArg::Zsh => Self::Zsh,
            ShellArg::Fish => Self::Fish,
            ShellArg::PowerShell => Self::PowerShell,
            ShellArg::Elvish => Self::Elvish,
        }
    }
}

/// Input file format.
#[derive(Debug, Clone, ValueEnum)]
#[non_exhaustive]
pub enum InputFormat {
    /// Detect from the file extension.
    Auto,
    /// JSON payload.
    Json,
    /// JSON Lines rows.
    Jsonl,
    /// TOON document.
    Toon,
    /// CSV rows.
    Csv,
    /// Markdown table.
    Markdown,
}

/// Report output format.
#[derive(Debug, Clone, ValueEnum)]
#[non_exhaustive]
pub enum OutputFormat {
    /// Detect from the output path.
    Auto,
    /// PDF (requires the `pdf` feature and Chromium).
    Pdf,
    /// Excel workbook (requires the `xlsx` feature).
    Xlsx,
    /// CSV text.
    Csv,
    /// HTML.
    Html,
    /// Plain text.
    Text,
    /// GitHub-flavored Markdown.
    Markdown,
    /// JSON dataset document.
    Json,
    /// JSON Lines (one object per row).
    Jsonl,
    /// Parquet table (requires the `parquet` feature).
    Parquet,
}

/// Key type for `keygen`.
#[derive(Debug, Clone, ValueEnum)]
#[non_exhaustive]
pub enum KeyKind {
    /// HMAC-SHA256 shared secret.
    Hmac,
    /// Ed25519 key pair.
    Ed25519,
}

/// Signature algorithm argument.
#[derive(Debug, Clone, ValueEnum)]
#[non_exhaustive]
pub enum AlgArg {
    /// HMAC-SHA256.
    #[value(name = "hmac-sha256")]
    HmacSha256,
    /// Ed25519.
    #[value(name = "ed25519")]
    Ed25519,
}

impl From<AlgArg> for SignatureAlg {
    fn from(value: AlgArg) -> Self {
        match value {
            AlgArg::HmacSha256 => SignatureAlg::HmacSha256,
            AlgArg::Ed25519 => SignatureAlg::Ed25519,
        }
    }
}

/// Arguments for `generate`.
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct GenerateArgs {
    /// Input file (.json, .jsonl, .toon or .csv).
    pub input: PathBuf,
    /// Output path (default: `<input>.<format>`).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Override input format detection.
    #[arg(long, value_enum, default_value = "auto")]
    pub input_format: InputFormat,
    /// Output format.
    #[arg(long, value_enum, default_value = "auto")]
    pub format: OutputFormat,
    /// PDF page format (A0-A6, Letter, Legal, Tabloid or Ledger).
    #[arg(long, default_value = "A4")]
    pub page_format: String,
    /// Override the payload locale.
    #[arg(long)]
    pub locale: Option<String>,
    /// Prefix CSV output with a UTF-8 BOM.
    #[arg(long)]
    pub bom: bool,
    /// Make XLSX output byte-stable (fixed document timestamps).
    #[arg(long)]
    pub reproducible: bool,
    /// Wrap each non-empty table in an Excel table (XLSX only).
    #[arg(long)]
    pub excel_table: bool,
    /// Write live SUBTOTAL formulas in total rows (XLSX only).
    #[arg(long)]
    pub totals_formula: bool,
    /// Merge the title and subtitle across columns (XLSX only).
    #[arg(long)]
    pub merge_title: bool,
    /// Write real Excel sparklines for sparkline columns (XLSX only).
    #[arg(long)]
    pub native_sparklines: bool,
    /// Inline CSS into HTML (requires the `email` feature).
    #[arg(long)]
    pub inline_css: bool,
    /// Add the interactive table filter/sort script (HTML only).
    #[arg(long)]
    pub interactive: bool,
    /// CSV delimiter (one ASCII character).
    #[arg(long, default_value = ",")]
    pub delimiter: String,
    /// Custom template directory.
    #[arg(long)]
    pub template_dir: Option<PathBuf>,
    /// Template name.
    #[arg(long, default_value = "tabular.jinja")]
    pub template_name: String,
    /// Operator row cap.
    #[arg(long)]
    pub max_rows: Option<usize>,
    /// Operator payload byte cap.
    #[arg(long)]
    pub max_bytes: Option<usize>,
    /// Disable operator caps.
    #[arg(long)]
    pub unlimited: bool,
    /// Allow outbound http(s) to a host (repeatable; PDF only).
    #[arg(long, action = clap::ArgAction::Append)]
    pub allowed_hosts: Vec<String>,
    /// HTML file for the PDF header.
    #[arg(long)]
    pub header_template: Option<PathBuf>,
    /// HTML file for the PDF footer.
    #[arg(long)]
    pub footer_template: Option<PathBuf>,
    /// Write report.html, report.png and trace.json (Chrome Trace) here (PDF only).
    #[arg(long)]
    pub debug_dir: Option<PathBuf>,
}

/// PDF-only flags attached to `generate` at parse time.
///
/// Keeping these out of [`GenerateArgs`] preserves its public field set for
/// semver; the flags are still shown in `--help` by the full command.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct PdfCliOptions {
    /// Emit a tagged PDF/UA-1 profile.
    pub pdf_ua: bool,
    /// Emit a tagged PDF/UA-2 profile (PDF 2.0).
    pub pdf_ua2: bool,
    /// PDF/A conformance target.
    pub pdf_a: Option<PdfAConformance>,
    /// Override the PDF author.
    pub author: Option<String>,
    /// Override the PDF subject.
    pub subject: Option<String>,
    /// Override the PDF keywords.
    pub keywords: Option<String>,
    /// Attachment paths.
    pub attachments: Vec<PathBuf>,
    /// Factur-X/ZUGFeRD invoice XML path.
    pub factur_x: Option<PathBuf>,
    /// Factur-X conformance level.
    pub factur_x_level: Option<String>,
    /// Environment variable holding the user password.
    pub user_password_env: Option<String>,
    /// Environment variable holding the owner password.
    pub owner_password_env: Option<String>,
    /// Comma-separated permission list for encrypted PDFs.
    pub permissions: Option<String>,
    /// Leave XMP metadata unencrypted.
    pub no_encrypt_metadata: bool,
}

/// A fully parsed CLI invocation.
#[derive(Debug)]
#[non_exhaustive]
pub struct ParsedCli {
    /// Parsed subcommand and shared arguments.
    pub cli: Cli,
    /// PDF-only flags (empty when the subcommand is not `generate`).
    pub pdf: PdfCliOptions,
}

/// Parse the full CLI, including the PDF-only `generate` flags.
///
/// Unlike [`Cli::try_parse_from`], this accepts `--pdf-ua`, `--author`,
/// `--subject` and `--keywords`. The `attachments` subcommand is parsed by
/// `AttachmentsCli`/`run_attachments_from` so the public [`Command`] enum
/// stays source-compatible.
pub fn parse_from<I, T>(args: I) -> std::result::Result<ParsedCli, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let matches = cli_command().try_get_matches_from(args)?;
    let cli = Cli::from_arg_matches(&matches)?;
    Ok(ParsedCli {
        cli,
        pdf: pdf_cli_options(&matches),
    })
}

/// Parsed `isis-report attachments` arguments.
#[cfg(feature = "pdf")]
#[derive(Debug, Parser)]
#[command(name = "isis-report attachments", about = "List or extract embedded files from a PDF.")]
#[non_exhaustive]
pub struct AttachmentsCli {
    /// Selected attachments subcommand.
    #[command(subcommand)]
    pub command: AttachmentsCommand,
}

/// Attachments subcommands.
#[cfg(feature = "pdf")]
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum AttachmentsCommand {
    /// List embedded files.
    List(AttachmentsListArgs),
    /// Extract one embedded file.
    Extract(AttachmentsExtractArgs),
}

/// Arguments for `attachments list`.
#[cfg(feature = "pdf")]
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct AttachmentsListArgs {
    /// PDF file.
    pub input: PathBuf,
    /// Print JSON instead of a tab-separated table.
    #[arg(long)]
    pub json: bool,
    /// Environment variable holding the password for an encrypted PDF.
    #[arg(long)]
    pub password_env: Option<String>,
}

/// Arguments for `attachments extract`.
#[cfg(feature = "pdf")]
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct AttachmentsExtractArgs {
    /// PDF file.
    pub input: PathBuf,
    /// Attachment name.
    #[arg(long)]
    pub name: String,
    /// Output path; `-` writes to stdout (default: the attachment name).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Environment variable holding the password for an encrypted PDF.
    #[arg(long)]
    pub password_env: Option<String>,
}

/// True when the arguments select the `attachments` subcommand.
#[cfg(feature = "pdf")]
pub fn is_attachments_invocation<I, T>(args: I) -> bool
where
    I: IntoIterator<Item = T>,
    T: AsRef<OsStr>,
{
    args.into_iter()
        .skip(1)
        .find(|arg| !arg.as_ref().to_string_lossy().starts_with('-'))
        .is_some_and(|arg| arg.as_ref() == "attachments")
}

/// Run `isis-report attachments` from raw arguments and return an exit code.
#[cfg(feature = "pdf")]
pub fn run_attachments_from<I, T>(args: I) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let mut args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    if args.get(1).is_some_and(|arg| arg == "attachments") {
        args.remove(1);
    }
    let cli = match AttachmentsCli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let display = matches!(
                error.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            );
            let _ = error.print();
            return if display { 0 } else { 2 };
        }
    };
    match run_attachments(cli) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

#[cfg(feature = "pdf")]
fn run_attachments(cli: AttachmentsCli) -> Result<()> {
    match cli.command {
        AttachmentsCommand::List(args) => {
            let pdf = std::fs::read(&args.input)
                .map_err(|error| Error::option_field("input", format!("Cannot read PDF {:?}: {error}", args.input)))?;
            let password = match args.password_env.as_deref() {
                Some(variable) => Some(read_env_password(variable, "attachments")?),
                None => None,
            };
            let attachments = crate::list_pdf_attachments_with_password(&pdf, password.as_deref())
                .map_err(|error| Error::pdf_field("pdf", error.to_string()))?;
            if args.json {
                let text = serde_json::to_string_pretty(&attachments)
                    .map_err(|error| Error::option_field("json", format!("Cannot encode attachments as JSON: {error}")))?;
                println!("{text}");
            } else {
                for attachment in attachments {
                    println!(
                        "{}\t{}\t{}\t{}",
                        attachment.name,
                        attachment.mime_type,
                        attachment.size,
                        attachment.description.unwrap_or_default()
                    );
                }
            }
        }
        AttachmentsCommand::Extract(args) => {
            let pdf = std::fs::read(&args.input)
                .map_err(|error| Error::option_field("input", format!("Cannot read PDF {:?}: {error}", args.input)))?;
            let password = match args.password_env.as_deref() {
                Some(variable) => Some(read_env_password(variable, "attachments")?),
                None => None,
            };
            let bytes = crate::extract_pdf_attachment_with_password(&pdf, &args.name, password.as_deref())
                .map_err(|error| Error::pdf_field("pdf", error.to_string()))?;
            match args.output.as_deref() {
                Some(path) if is_stdio(path) => write_stdout(&bytes)?,
                Some(path) => std::fs::write(path, &bytes)?,
                None => {
                    let name = Path::new(&args.name)
                        .file_name()
                        .ok_or_else(|| Error::option_field("output", "Cannot derive an output file name; pass --output"))?;
                    std::fs::write(name, &bytes)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(feature = "pdf")]
fn write_stdout(bytes: &[u8]) -> Result<()> {
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    output.write_all(bytes)?;
    output.flush()?;
    Ok(())
}

fn cli_command() -> clap::Command {
    Cli::command().mut_subcommand("generate", |command| {
        command
            .arg(
                Arg::new("pdf-ua")
                    .long("pdf-ua")
                    .action(ArgAction::SetTrue)
                    .conflicts_with("pdf-ua-2")
                    .help("Emit a tagged PDF/UA-1 profile (PDF only)."),
            )
            .arg(
                Arg::new("pdf-ua-2")
                    .long("pdf-ua-2")
                    .action(ArgAction::SetTrue)
                    .help("Emit a tagged PDF/UA-2 profile for PDF 2.0 (PDF only)."),
            )
            .arg(
                Arg::new("pdf-a")
                    .long("pdf-a")
                    .value_name("LEVEL")
                    .value_parser(["1a", "1b", "2a", "2b", "2u", "3a", "3b", "3u", "4", "4e", "4f"])
                    .help("Emit PDF/A-1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e or 4f (PDF only)."),
            )
            .arg(
                Arg::new("user-password-env")
                    .long("user-password-env")
                    .value_name("VAR")
                    .help("Read the AES-256 user password from this environment variable (PDF only)."),
            )
            .arg(
                Arg::new("owner-password-env")
                    .long("owner-password-env")
                    .value_name("VAR")
                    .help("Read the AES-256 owner password from this environment variable (PDF only)."),
            )
            .arg(
                Arg::new("permissions")
                    .long("permissions")
                    .value_name("LIST")
                    .help(
                        "Allowed operations for encrypted PDFs: all, none, print, high-quality-print, modify, copy, annotate, fill-forms, assemble.",
                    ),
            )
            .arg(
                Arg::new("no-encrypt-metadata")
                    .long("no-encrypt-metadata")
                    .action(ArgAction::SetTrue)
                    .help("Leave XMP metadata unencrypted."),
            )
            .arg(
                Arg::new("author")
                    .long("author")
                    .value_name("AUTHOR")
                    .help("Override the PDF author (PDF only)."),
            )
            .arg(
                Arg::new("subject")
                    .long("subject")
                    .value_name("SUBJECT")
                    .help("Override the PDF subject (PDF only)."),
            )
            .arg(
                Arg::new("keywords")
                    .long("keywords")
                    .value_name("KEYWORDS")
                    .help("Override the PDF keywords (PDF only)."),
            )
            .arg(
                Arg::new("attach")
                    .long("attach")
                    .value_name("PATH")
                    .action(ArgAction::Append)
                    .help("Attach a file (PDF/A-3b, PDF/A-4e, PDF/A-4f or PDF; repeatable)."),
            )
            .arg(
                Arg::new("factur-x")
                    .long("factur-x")
                    .value_name("XML")
                    .help("Embed a Factur-X/ZUGFeRD invoice XML and select PDF/A-3b (PDF only)."),
            )
            .arg(
                Arg::new("factur-x-level")
                    .long("factur-x-level")
                    .value_name("LEVEL")
                    .value_parser(["minimum", "basic-wl", "basic", "en16931", "extended"])
                    .requires("factur-x")
                    .help("Factur-X conformance level declared in the metadata (default: en16931)."),
            )
    })
}

fn pdf_cli_options(matches: &clap::ArgMatches) -> PdfCliOptions {
    let Some(("generate", generate)) = matches.subcommand() else {
        return PdfCliOptions::default();
    };
    PdfCliOptions {
        pdf_ua: generate.get_flag("pdf-ua"),
        pdf_ua2: generate.get_flag("pdf-ua-2"),
        pdf_a: generate.get_one::<String>("pdf-a").map(|value| match value.as_str() {
            "1a" => PdfAConformance::A1a,
            "1b" => PdfAConformance::A1b,
            "2a" => PdfAConformance::A2a,
            "2b" => PdfAConformance::A2b,
            "2u" => PdfAConformance::A2u,
            "3a" => PdfAConformance::A3a,
            "3b" => PdfAConformance::A3b,
            "3u" => PdfAConformance::A3u,
            "4" => PdfAConformance::A4,
            "4e" => PdfAConformance::A4e,
            "4f" => PdfAConformance::A4f,
            _ => unreachable!("clap restricts --pdf-a to 1a|1b|2a|2b|2u|3a|3b|3u|4|4e|4f"),
        }),
        author: generate.get_one::<String>("author").cloned(),
        subject: generate.get_one::<String>("subject").cloned(),
        keywords: generate.get_one::<String>("keywords").cloned(),
        attachments: generate
            .get_many::<String>("attach")
            .map(|values| values.map(PathBuf::from).collect())
            .unwrap_or_default(),
        factur_x: generate.get_one::<String>("factur-x").map(PathBuf::from),
        factur_x_level: generate.get_one::<String>("factur-x-level").cloned(),
        user_password_env: generate.get_one::<String>("user-password-env").cloned(),
        owner_password_env: generate.get_one::<String>("owner-password-env").cloned(),
        permissions: generate.get_one::<String>("permissions").cloned(),
        no_encrypt_metadata: generate.get_flag("no-encrypt-metadata"),
    }
}

/// Arguments for `render`.
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct RenderArgs {
    /// Input file (.json, .jsonl, .toon or .csv).
    pub input: PathBuf,
    /// Output path (default: `<input>.<format>`).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Override input format detection.
    #[arg(long, value_enum, default_value = "auto")]
    pub input_format: InputFormat,
    /// Output format (`html` or `text`).
    #[arg(long, value_enum, default_value = "auto")]
    pub format: OutputFormat,
    /// Custom template directory.
    #[arg(long)]
    pub template_dir: Option<PathBuf>,
    /// Template name.
    #[arg(long, default_value = "tabular.jinja")]
    pub template_name: String,
    /// Override the payload locale.
    #[arg(long)]
    pub locale: Option<String>,
    /// Inline CSS into HTML (requires the `email` feature).
    #[arg(long)]
    pub inline_css: bool,
    /// Add the interactive table filter/sort script (HTML only).
    #[arg(long)]
    pub interactive: bool,
    /// CSV delimiter (one ASCII character).
    #[arg(long, default_value = ",")]
    pub delimiter: String,
    /// Operator row cap.
    #[arg(long)]
    pub max_rows: Option<usize>,
    /// Operator payload byte cap.
    #[arg(long)]
    pub max_bytes: Option<usize>,
    /// Disable operator caps.
    #[arg(long)]
    pub unlimited: bool,
}

/// Arguments for `lint`.
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct LintArgs {
    /// Template name (bundled, or in `--template-dir`).
    pub template: String,
    /// Input payload used to bind the metadata and validate the context.
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    /// Custom template directory layered over the bundled templates.
    #[arg(long)]
    pub template_dir: Option<PathBuf>,
}

/// Arguments for `serve`.
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct ServeArgs {
    /// Input file (.json, .jsonl, .toon or .csv).
    pub input: PathBuf,
    /// Bind address (default: 127.0.0.1, local only).
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
    /// Port (0 picks a free one).
    #[arg(short, long, default_value_t = 8000)]
    pub port: u16,
    /// Open the preview in the default browser.
    #[arg(long)]
    pub open: bool,
    /// Reload the preview when the input or templates change.
    #[arg(long)]
    pub watch: bool,
    /// Override input format detection.
    #[arg(long, value_enum, default_value = "auto")]
    pub input_format: InputFormat,
    /// Override the payload locale.
    #[arg(long)]
    pub locale: Option<String>,
    /// Inline CSS into HTML (requires the `email` feature).
    #[arg(long)]
    pub inline_css: bool,
    /// CSV delimiter (one ASCII character).
    #[arg(long, default_value = ",")]
    pub delimiter: String,
    /// Custom template directory.
    #[arg(long)]
    pub template_dir: Option<PathBuf>,
    /// Template name.
    #[arg(long, default_value = "tabular.jinja")]
    pub template_name: String,
}

/// Arguments for `init`.
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct InitArgs {
    /// Target directory.
    #[arg(default_value = ".")]
    pub directory: PathBuf,
    /// Overwrite existing files.
    #[arg(long)]
    pub force: bool,
    /// Infer `payload.json` from a data file (CSV, Parquet or Excel).
    #[arg(long)]
    pub from: Option<PathBuf>,
    /// Excel sheet name used with `--from` (default: first sheet).
    #[arg(long)]
    pub sheet: Option<String>,
    /// CSV delimiter (one ASCII character) used with `--from` CSV input.
    #[arg(long, default_value = ",")]
    pub delimiter: String,
    /// Maximum number of sample rows written into the inferred payload.
    #[arg(long, default_value_t = 5)]
    pub sample_rows: usize,
}

/// Arguments for `diff`.
#[derive(Debug, clap::Args)]
#[non_exhaustive]
pub struct DiffArgs {
    /// First input file.
    pub left: PathBuf,
    /// Second input file.
    pub right: PathBuf,
    /// Output to compare (`html`, `csv`, `text`, `markdown`, `json` or `jsonl`).
    #[arg(long, value_enum, default_value = "html")]
    pub format: OutputFormat,
    /// Lines of context around the change.
    #[arg(long, default_value_t = 3)]
    pub context: usize,
    /// Override the payload locale.
    #[arg(long)]
    pub locale: Option<String>,
    /// CSV delimiter (one ASCII character).
    #[arg(long, default_value = ",")]
    pub delimiter: String,
}

fn detect_input_format(path: &Path, explicit: &InputFormat) -> Result<&'static str> {
    if path == Path::new("-") && matches!(explicit, InputFormat::Auto) {
        return Err(Error::option_field(
            "input_format",
            "stdin requires an explicit --input-format (json, jsonl, toon, csv or markdown)",
        ));
    }
    match explicit {
        InputFormat::Auto => match path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "json" => Ok("json"),
            "jsonl" => Ok("jsonl"),
            "toon" => Ok("toon"),
            "csv" => Ok("csv"),
            "md" | "markdown" => Ok("markdown"),
            other => Err(Error::option_field(
                "input_format",
                format!("Cannot guess input format from extension {other:?}; use --input-format."),
            )),
        },
        InputFormat::Json => Ok("json"),
        InputFormat::Jsonl => Ok("jsonl"),
        InputFormat::Toon => Ok("toon"),
        InputFormat::Csv => Ok("csv"),
        InputFormat::Markdown => Ok("markdown"),
    }
}

fn read_text(path: &Path, label: &str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|error| Error::option_field("path", format!("Cannot read {label} file {path:?}: {error}")))
}

fn read_attachment(path: &Path) -> Result<PdfAttachment> {
    let data = std::fs::read(path).map_err(|error| Error::option_field("path", format!("Cannot read attachment {path:?}: {error}")))?;
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("attachment").to_string();
    Ok(PdfAttachment::new(name, mime_type_for_path(path), data))
}

fn encryption_from_options(options: &PdfCliOptions) -> Result<Option<PdfEncryption>> {
    let requested = options.user_password_env.is_some()
        || options.owner_password_env.is_some()
        || options.permissions.is_some()
        || options.no_encrypt_metadata;
    if !requested {
        return Ok(None);
    }
    let user = match options.user_password_env.as_deref() {
        Some(variable) => read_env_password(variable, "user")?,
        None => String::new(),
    };
    let owner = match options.owner_password_env.as_deref() {
        Some(variable) => read_env_password(variable, "owner")?,
        None => String::new(),
    };
    if user.is_empty() && owner.is_empty() {
        return Err(Error::option_field(
            "encryption",
            "encryption requires --user-password-env or --owner-password-env",
        ));
    }
    let permissions = match options.permissions.as_deref() {
        Some(value) => parse_permissions(value)?,
        None => PdfPermissions::all(),
    };
    Ok(Some(
        PdfEncryption::new(user, owner)
            .with_permissions(permissions)
            .with_encrypt_metadata(!options.no_encrypt_metadata),
    ))
}

fn read_env_password(variable: &str, label: &str) -> Result<String> {
    let field = format!("{}_password_env", label.to_lowercase());
    match std::env::var(variable) {
        Ok(value) if !value.is_empty() => Ok(value),
        Ok(_) => Err(Error::option_field(
            field,
            format!("{label} password environment variable {variable:?} is empty"),
        )),
        Err(std::env::VarError::NotPresent) => Err(Error::option_field(
            field,
            format!("{label} password environment variable {variable:?} is not set"),
        )),
        Err(std::env::VarError::NotUnicode(_)) => Err(Error::option_field(
            field,
            format!("{label} password environment variable {variable:?} is not valid Unicode"),
        )),
    }
}

fn parse_permissions(value: &str) -> Result<PdfPermissions> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Error::option_field("permissions", "--permissions cannot be empty"));
    }
    if value.eq_ignore_ascii_case("all") {
        return Ok(PdfPermissions::all());
    }
    if value.eq_ignore_ascii_case("none") {
        return Ok(PdfPermissions::none());
    }
    let mut permissions = PdfPermissions::none();
    for token in value.split(',') {
        match token.trim().to_ascii_lowercase().as_str() {
            "" => continue,
            "print" | "printable" => permissions = permissions.with_print(true),
            "high-quality-print" | "print-high-quality" => permissions = permissions.with_high_quality_print(true),
            "modify" => permissions = permissions.with_modify(true),
            "copy" => permissions = permissions.with_copy(true),
            "annotate" => permissions = permissions.with_annotate(true),
            "fill-forms" | "fill" => permissions = permissions.with_fill_forms(true),
            "assemble" => permissions = permissions.with_assemble(true),
            other => {
                return Err(Error::option_field(
                    "permissions",
                    format!(
                        "unknown permission {other:?} (expected all, none, print, high-quality-print, modify, copy, annotate, fill-forms or assemble)"
                    ),
                ));
            }
        }
    }
    Ok(permissions)
}

fn mime_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "xml" => "application/xml",
        "html" | "htm" => "text/html",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn load_payload_reader<R: Read>(reader: R, format: &str, delimiter: char, limits: Option<Limits>) -> Result<Value> {
    let options = ReadOptions { limits, delimiter };
    match format {
        "jsonl" => from_jsonl_reader_with_options(BufReader::new(reader), None, None, options),
        "csv" => from_csv_reader_with_options(reader, None, None, options),
        "json" => from_json_reader_with_options(reader, None, None, options),
        "toon" => from_toon_reader_with_options(reader, None, None, options),
        "markdown" => from_markdown_reader_with_options(reader, None, None, 0, true, options),
        other => Err(Error::option_field("input_format", format!("Unknown input format: {other}"))),
    }
}

fn load_payload_with_limits(path: &Path, format: &str, delimiter: char, limits: Option<Limits>) -> Result<Value> {
    if path == Path::new("-") {
        let stdin = std::io::stdin();
        return load_payload_reader(stdin.lock(), format, delimiter, limits);
    }
    let file =
        std::fs::File::open(path).map_err(|error| Error::option_field("input", format!("Input file not found: {:?} ({error})", path)))?;
    load_payload_reader(file, format, delimiter, limits)
}

fn load_prepared_payload(
    input: &Path,
    input_format: &InputFormat,
    delimiter: &str,
    locale: Option<&str>,
    unlimited: bool,
    max_rows: Option<usize>,
    max_bytes: Option<usize>,
) -> Result<(Value, Option<Limits>, char)> {
    let input_format = detect_input_format(input, input_format)?;
    let delimiter = first_delimiter(delimiter)?;
    let limits = limits_from_args(unlimited, max_rows, max_bytes)?;
    let mut payload = load_payload_with_limits(input, input_format, delimiter, limits)?;
    apply_locale(&mut payload, locale);
    Ok((payload, limits, delimiter))
}

#[cfg(test)]
fn load_payload(path: &Path, format: &str, delimiter: char) -> Result<Value> {
    load_payload_with_limits(path, format, delimiter, None)
}

fn apply_locale(payload: &mut Value, locale: Option<&str>) {
    let Some(locale) = locale else {
        return;
    };
    if let Some(object) = payload.as_object_mut() {
        let mut meta = object.get("meta").and_then(Value::as_object).cloned().unwrap_or_default();
        meta.insert("locale".to_string(), Value::String(locale.to_string()));
        object.insert("meta".to_string(), Value::Object(meta));
    }
}

fn limits_from_args(unlimited: bool, max_rows: Option<usize>, max_bytes: Option<usize>) -> Result<Option<Limits>> {
    if unlimited {
        if max_rows.is_some() || max_bytes.is_some() {
            return Err(Error::option_field(
                "unlimited",
                "--unlimited cannot be combined with --max-rows/--max-bytes",
            ));
        }
        return Ok(Some(Limits::none()));
    }
    if max_rows.is_none() && max_bytes.is_none() {
        return Ok(None);
    }
    Ok(Some(Limits {
        max_rows: Some(max_rows.unwrap_or(DEFAULT_MAX_ROWS)),
        max_bytes: Some(max_bytes.unwrap_or(DEFAULT_MAX_BYTES)),
    }))
}

fn detect_output_format(explicit: &OutputFormat, output: Option<&Path>, default: &str) -> Result<String> {
    if !matches!(explicit, OutputFormat::Auto) {
        return Ok(match explicit {
            OutputFormat::Pdf => "pdf",
            OutputFormat::Xlsx => "xlsx",
            OutputFormat::Csv => "csv",
            OutputFormat::Html => "html",
            OutputFormat::Text => "text",
            OutputFormat::Markdown => "markdown",
            OutputFormat::Json => "json",
            OutputFormat::Jsonl => "jsonl",
            OutputFormat::Parquet => "parquet",
            OutputFormat::Auto => unreachable!(),
        }
        .to_string());
    }
    if let Some(output) = output {
        if output == Path::new("-") {
            return Ok(default.to_string());
        }
        let extension = output
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        return match extension.as_str() {
            "pdf" => Ok("pdf".to_string()),
            "xlsx" => Ok("xlsx".to_string()),
            "csv" => Ok("csv".to_string()),
            "html" | "htm" => Ok("html".to_string()),
            "txt" => Ok("text".to_string()),
            "md" | "markdown" => Ok("markdown".to_string()),
            "json" => Ok("json".to_string()),
            "jsonl" => Ok("jsonl".to_string()),
            "parquet" => Ok("parquet".to_string()),
            _ => Err(Error::option_field(
                "format",
                format!("Cannot guess output format from extension {extension:?}; use --format."),
            )),
        };
    }
    Ok(default.to_string())
}

fn first_delimiter(delimiter: &str) -> Result<char> {
    let mut chars = delimiter.chars();
    let Some(ch) = chars.next() else {
        return Err(Error::option_field(
            "delimiter",
            "Invalid CSV delimiter (must be a single character)",
        ));
    };
    if chars.next().is_some() {
        return Err(Error::option_field(
            "delimiter",
            "Invalid CSV delimiter (must be a single character)",
        ));
    }
    Ok(ch)
}

fn is_stdio(path: &Path) -> bool {
    path == Path::new("-")
}

/// Writer for an output path: stdout for `-`, a buffered file otherwise.
fn output_writer(path: &Path, format: &str) -> Result<Box<dyn Write>> {
    if is_stdio(path) {
        if matches!(format, "pdf" | "xlsx") {
            return Err(Error::option_field(
                "output",
                format!("{format} output requires a file path; '-' is only supported for csv, text and html"),
            ));
        }
        return Ok(Box::new(std::io::stdout().lock()));
    }
    let file = std::fs::File::create(path).map_err(|error| Error::message(format!("Cannot create {}: {error}", path.display())))?;
    Ok(Box::new(std::io::BufWriter::new(file)))
}

fn write_output(path: &Path, bytes: &[u8], format: &str) -> Result<()> {
    let mut output = output_writer(path, format)?;
    output.write_all(bytes)?;
    output.flush()?;
    Ok(())
}

fn run_generate(args: GenerateArgs, pdf: PdfCliOptions) -> Result<()> {
    let (payload, limits, delimiter) = load_prepared_payload(
        &args.input,
        &args.input_format,
        &args.delimiter,
        args.locale.as_deref(),
        args.unlimited,
        args.max_rows,
        args.max_bytes,
    )?;
    let output_format = detect_output_format(&args.format, args.output.as_deref(), "pdf")?;
    if args.debug_dir.is_some() && output_format != "pdf" {
        return Err(Error::option_field("debug_dir", "--debug-dir only applies to PDF output"));
    }
    if pdf.factur_x.is_none() && pdf.factur_x_level.is_some() {
        return Err(Error::option_field("factur_x_level", "--factur-x-level requires --factur-x"));
    }
    if args.reproducible && output_format != "xlsx" {
        return Err(Error::option_field("reproducible", "--reproducible only applies to XLSX output"));
    }
    if (args.excel_table || args.totals_formula || args.merge_title || args.native_sparklines) && output_format != "xlsx" {
        return Err(Error::option_field(
            "format",
            "--excel-table/--totals-formula/--merge-title/--native-sparklines only apply to XLSX output",
        ));
    }
    if output_format != "pdf"
        && (pdf.pdf_ua
            || pdf.pdf_ua2
            || pdf.pdf_a.is_some()
            || pdf.author.is_some()
            || pdf.subject.is_some()
            || pdf.keywords.is_some()
            || pdf.factur_x.is_some()
            || !pdf.attachments.is_empty())
    {
        return Err(Error::option_field(
            "format",
            "--pdf-ua/--author/--subject/--keywords only apply to PDF output",
        ));
    }
    let output = args.output.unwrap_or_else(|| {
        if is_stdio(&args.input) {
            PathBuf::from("-")
        } else {
            let extension = match output_format.as_str() {
                "text" => "txt",
                "markdown" => "md",
                other => other,
            };
            args.input.with_extension(extension)
        }
    });
    if is_stdio(&output) && matches!(output_format.as_str(), "pdf" | "xlsx") {
        return Err(Error::option_field(
            "output",
            format!("{output_format} output requires a file path; '-' is only supported for csv, text and html"),
        ));
    }
    match output_format.as_str() {
        "pdf" => {
            if args.debug_dir.is_some() {
                eprintln!("warning: the PDF debug dump may contain report data; protect or delete it.");
            }
            let service = ReportService {
                template_dir: args.template_dir.clone(),
                template_name: args.template_name.clone(),
                limits,
                ..ReportService::default()
            };
            let prepared = service.prepare(&payload)?;
            let mut options = service.resolve_pdf_options(&prepared.meta)?;
            options.format = args
                .page_format
                .parse::<PageFormat>()
                .map_err(|error| Error::option_field("page_format", error.to_string()))?;
            if let Some(path) = args.header_template.as_deref() {
                options.header_template = Some(read_text(path, "Header template")?);
            }
            if let Some(path) = args.footer_template.as_deref() {
                options.footer_template = Some(read_text(path, "Footer template")?);
            }
            if !args.allowed_hosts.is_empty() {
                options.allowed_hosts = Some(args.allowed_hosts.clone());
            }
            options.debug_dir = args.debug_dir.clone();
            let mut overrides = PdfMetadata::new();
            if let Some(author) = &pdf.author {
                overrides = overrides.with_author(author.clone());
            }
            if let Some(subject) = &pdf.subject {
                overrides = overrides.with_subject(subject.clone());
            }
            if let Some(keywords) = &pdf.keywords {
                overrides = overrides.with_keywords(keywords.clone());
            }
            let mut profile = PdfProfile::new().with_pdf_ua(pdf.pdf_ua).with_pdf_ua2(pdf.pdf_ua2);
            if let Some(pdf_a) = pdf.pdf_a {
                profile = profile.with_pdf_a(pdf_a);
            }
            if !overrides.is_empty() {
                profile = profile.with_metadata(overrides);
            }
            if !pdf.attachments.is_empty() {
                if matches!(pdf.pdf_a, Some(PdfAConformance::A2b) | Some(PdfAConformance::A4)) {
                    return Err(Error::option_field(
                        "pdf_a",
                        "--attach requires PDF/A-3b, PDF/A-4e, PDF/A-4f or no PDF/A profile; PDF/A-2b and PDF/A-4 base do not allow embedded files",
                    ));
                }
                for path in &pdf.attachments {
                    profile = profile.with_attachment(read_attachment(path)?);
                }
            }
            if let Some(path) = &pdf.factur_x {
                if pdf.pdf_a.is_some_and(|pdf_a| pdf_a != PdfAConformance::A3b) {
                    return Err(Error::option_field(
                        "factur_x",
                        "--factur-x requires PDF/A-3b; omit --pdf-a or use --pdf-a 3b",
                    ));
                }
                let xml = read_text(path, "Factur-X XML")?;
                let mut invoice = FacturX::new(xml);
                if let Some(level) = &pdf.factur_x_level {
                    invoice = invoice.with_level(match level.as_str() {
                        "minimum" => FacturXLevel::Minimum,
                        "basic-wl" => FacturXLevel::BasicWl,
                        "basic" => FacturXLevel::Basic,
                        "extended" => FacturXLevel::Extended,
                        _ => FacturXLevel::En16931,
                    });
                }
                profile = profile.with_factur_x(invoice);
            }
            if let Some(encryption) = encryption_from_options(&pdf)? {
                if pdf.pdf_a.is_some() {
                    return Err(Error::option_field("encryption", "PDF/A does not allow encryption"));
                }
                profile = profile.with_encryption(encryption);
            }
            let bytes = service.generate_pdf_prepared_with_profile(&prepared, &options, &profile)?;
            write_output(&output, &bytes, "pdf")?;
        }
        "xlsx" => {
            let options = XlsxOptions::new()
                .with_reproducible(args.reproducible)
                .with_excel_table(args.excel_table)
                .with_totals_formula(args.totals_formula)
                .with_merge_title(args.merge_title)
                .with_native_sparklines(args.native_sparklines);
            let bytes = generate_xlsx_with_options(&payload, limits, &options)?;
            write_output(&output, &bytes, "xlsx")?;
        }
        "csv" => {
            let report = Report::from_value(payload.clone())?;
            let mut options = CsvOptions::default().with_delimiter(delimiter).with_bom(args.bom);
            if let Some(limits) = limits {
                options = options.with_limits(limits);
            }
            let mut writer = output_writer(&output, "csv")?;
            report.write_csv(&mut writer, options)?;
            writer.flush()?;
        }
        "text" => {
            let report = Report::from_value(payload.clone())?;
            let mut options = TextOptions::default().with_sanitize(true);
            if let Some(limits) = limits {
                options = options.with_limits(limits);
            }
            let mut writer = output_writer(&output, "text")?;
            report.write_text(&mut writer, options)?;
            writer.flush()?;
        }
        "html" => {
            let text = render_html(&payload, args.template_dir.as_deref(), &args.template_name, args.inline_css, limits)?;
            write_output(&output, text.as_bytes(), "html")?;
        }
        "markdown" => {
            let text = generate_markdown(&payload, limits)?;
            write_output(&output, text.as_bytes(), "markdown")?;
        }
        "json" => {
            let text = generate_json(&payload, limits)?;
            write_output(&output, text.as_bytes(), "json")?;
        }
        "jsonl" => {
            let text = generate_jsonl(&payload, limits)?;
            write_output(&output, text.as_bytes(), "jsonl")?;
        }
        "parquet" => {
            let bytes = generate_parquet(&payload, None, limits)?;
            write_output(&output, &bytes, "parquet")?;
        }
        other => return Err(Error::option_field("format", format!("Unknown output format: {other}"))),
    }
    if !is_stdio(&output) {
        println!("{}", output.display());
    }
    Ok(())
}

fn run_render(args: RenderArgs) -> Result<()> {
    let (payload, limits, _delimiter) = load_prepared_payload(
        &args.input,
        &args.input_format,
        &args.delimiter,
        args.locale.as_deref(),
        args.unlimited,
        args.max_rows,
        args.max_bytes,
    )?;
    let output_format = detect_output_format(&args.format, args.output.as_deref(), "html")?;
    let result = match output_format.as_str() {
        "text" => render_text(&payload, true, limits)?,
        "html" => {
            let options = RenderOptions {
                template_dir: args.template_dir.clone(),
                template_name: args.template_name.clone(),
                inline_css: args.inline_css,
                interactive: args.interactive,
                limits,
            };
            Report::from_value(payload.clone())?.render_html(&options)?
        }
        other => {
            return Err(Error::option_field(
                "format",
                format!("Unknown render format: {other} (expected html|text)"),
            ))
        }
    };
    let output = args.output.unwrap_or_else(|| PathBuf::from("-"));
    write_output(&output, result.as_bytes(), &output_format)?;
    if !is_stdio(&output) {
        println!("{}", output.display());
    }
    Ok(())
}

fn run_structure(input: &Path, password_env: Option<&str>, json: bool) -> Result<()> {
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

fn run_skill(output: Option<&Path>) -> Result<()> {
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

fn validation_json(report: &Value) -> Result<String> {
    serde_json::to_string_pretty(&report.to_json())
        .map_err(|error| Error::option_field("json", format!("Cannot encode the validation report as JSON: {error}")))
}

fn print_validation_text(summary: &Value) {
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

#[allow(clippy::too_many_arguments)] // keeps the CLI flags explicit at both dispatch sites
fn run_validate(
    input: &Path,
    input_format: &InputFormat,
    delimiter: &str,
    json: bool,
    max_rows: Option<usize>,
    max_bytes: Option<usize>,
    unlimited: bool,
    template_dir: Option<&Path>,
    template_name: &str,
) -> Result<bool> {
    let format = detect_input_format(input, input_format)?;
    let delimiter = first_delimiter(delimiter)?;
    let limits = limits_from_args(unlimited, max_rows, max_bytes)?;
    let payload = match load_payload_with_limits(input, format, delimiter, limits) {
        Ok(payload) => payload,
        Err(error) if json => {
            let report = crate::service::validation_failure_report(None, &error, limits, template_name, template_dir);
            println!("{}", validation_json(&report)?);
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    let summary = match crate::service::validate_project_summary(&payload, limits, template_name, template_dir) {
        Ok(summary) => summary,
        Err(error) if json => {
            let report = crate::service::validation_failure_report(Some(&payload), &error, limits, template_name, template_dir);
            println!("{}", validation_json(&report)?);
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    let valid = summary.get("valid").and_then(Value::as_bool).unwrap_or(true);
    if json {
        println!("{}", validation_json(&summary)?);
        return Ok(valid);
    }
    print_validation_text(&summary);
    Ok(valid)
}

fn run_chart(input: &Path, output: Option<&Path>) -> Result<()> {
    let text = if input == Path::new("-") {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).map_err(Error::from)?;
        text
    } else {
        read_text(input, "chart spec")?
    };
    let spec = serde_json::from_str::<serde_json::Value>(&text)
        .map_err(|error| Error::option_field("spec", format!("Invalid chart spec JSON: {error}")))?;
    let spec = Value::from_json(spec);
    let object = spec
        .as_object()
        .ok_or_else(|| Error::option_field("spec", "Chart spec must be a JSON object"))?;
    let svg = crate::charts::build_chart(object)?;
    match output {
        Some(path) => std::fs::write(path, svg.as_bytes()).map_err(Error::from)?,
        None => print!("{svg}"),
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)] // mirrors the CLI flag set
fn run_qr(value: &str, scale: u32, border: u32, dark: &str, light: &str, error: &str, output: Option<&Path>) -> Result<()> {
    #[cfg(not(feature = "barcode"))]
    {
        let _ = (value, scale, border, dark, light, error, output);
        return Err(Error::FeatureDisabled(
            "QR generation requires the 'barcode' feature (rebuild with --features cli,barcode)",
        ));
    }
    #[cfg(feature = "barcode")]
    {
        let value = if value == "-" {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text).map_err(Error::from)?;
            text.trim_end_matches(['\r', '\n']).to_string()
        } else {
            value.to_string()
        };
        let svg = crate::codes::qr_code(&Value::String(value), scale, border, dark, light, error)?;
        match output {
            Some(path) => std::fs::write(path, svg.as_bytes()).map_err(Error::from)?,
            None => print!("{svg}"),
        }
        Ok(())
    }
}

fn run_lint(args: LintArgs) -> Result<bool> {
    let meta = match &args.input {
        Some(path) => {
            let format = detect_input_format(path, &InputFormat::Auto)?;
            let payload = load_payload_with_limits(path, format, ',', None)?;
            payload.get("meta").cloned().unwrap_or(Value::Null)
        }
        None => Value::Null,
    };
    let lint = crate::rendering::lint_template(&args.template, args.template_dir.as_deref(), &meta)?;
    println!("template: {}", args.template);
    println!("variables: {}", lint.variables.join(", "));
    if lint.unknown_variables.is_empty() {
        println!("unknown: none");
        Ok(true)
    } else {
        println!("unknown: {}", lint.unknown_variables.join(", "));
        Ok(false)
    }
}

fn run_diff(args: DiffArgs) -> Result<bool> {
    let delimiter = first_delimiter(&args.delimiter)?;
    let format = match args.format {
        OutputFormat::Auto | OutputFormat::Html => "html",
        OutputFormat::Csv => "csv",
        OutputFormat::Text => "text",
        OutputFormat::Markdown => "markdown",
        OutputFormat::Json => "json",
        OutputFormat::Jsonl => "jsonl",
        other => {
            return Err(Error::option_field(
                "format",
                format!("--format {other:?} is not supported by diff (expected html, csv, text, markdown, json or jsonl)"),
            ))
        }
    };
    let mut left = load_payload_with_limits(&args.left, detect_input_format(&args.left, &InputFormat::Auto)?, delimiter, None)?;
    let mut right = load_payload_with_limits(&args.right, detect_input_format(&args.right, &InputFormat::Auto)?, delimiter, None)?;
    apply_locale(&mut left, args.locale.as_deref());
    apply_locale(&mut right, args.locale.as_deref());
    let left = render_diff_input(&left, format, delimiter)?;
    let right = render_diff_input(&right, format, delimiter)?;
    if left == right {
        println!("identical");
        return Ok(true);
    }
    print!(
        "{}",
        unified_diff(
            &left,
            &right,
            args.context,
            &args.left.display().to_string(),
            &args.right.display().to_string()
        )
    );
    Ok(false)
}

/// Starter payload written by `init`.
const INIT_PAYLOAD: &str = r#"{
  "meta": {"title": "Sales report", "locale": "pt-BR"},
  "layout": {
    "company": {"label": "Company", "format_mask": "str"},
    "orders": {
      "order": {"label": "Order", "format_mask": "int"},
      "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"},
      "items": {
        "product": {"label": "Product"},
        "qty": {"label": "Qty", "format_mask": "int", "aggregate": "sum"},
        "price": {"label": "Price", "format_mask": "currency"}
      }
    }
  },
  "data": [
    {
      "company": "ACME",
      "orders": [
        {"order": 1, "total": 150.0, "items": [{"product": "Pen", "qty": 10, "price": 5.0}]},
        {"order": 2, "total": 90.0, "items": [{"product": "Pencil", "qty": 30, "price": 3.0}]}
      ]
    }
  ]
}
"#;

/// Starter template written by `init`.
const INIT_TEMPLATE: &str = "{% extends 'tabular.jinja' %}
{% block content %}
{{ super() }}
<p style=\"text-align:right;font-size:11px\">Prepared by {{ meta.printed_at }}</p>
{% endblock %}
";

/// Starter README written by `init`.
const INIT_README: &str = "# My isis-report project

- `payload.json` - an example report payload (meta + layout + data).
- `templates/report.jinja` - a custom template extending the bundled one.

Generate a PDF:

```console
isis-report generate payload.json -o report.pdf --template-dir templates --template-name report.jinja
```

Live preview while editing:

```console
isis-report serve payload.json --open --watch
```
";

fn init_title(source: &Path) -> String {
    let stem = source.file_stem().and_then(|value| value.to_str()).unwrap_or("Report");
    let title = crate::layout::py_title(&stem.replace(['_', '-'], " "));
    if title.trim().is_empty() {
        "Report".to_string()
    } else {
        title
    }
}

fn infer_init_layout(rows: &[Value]) -> Value {
    let Some(first) = rows.iter().find_map(Value::as_object) else {
        return Value::Object(IndexMap::new());
    };
    let mut layout = IndexMap::new();
    for key in first.keys() {
        let sample = rows
            .iter()
            .filter_map(Value::as_object)
            .find_map(|row| row.get(key).filter(|value| !value.is_null()));
        let (mask, alignment) = match sample {
            Some(Value::Int(_)) | Some(Value::UInt(_)) => ("int", "right"),
            Some(Value::Float(_)) | Some(Value::Decimal(_)) => ("float", "right"),
            Some(Value::Bool(_)) => ("bool", "left"),
            Some(Value::Date(_)) | Some(Value::DateTime(_)) => ("date", "left"),
            _ => ("str", "left"),
        };
        let mut field = IndexMap::new();
        field.insert("label".to_string(), Value::String(crate::layout::py_title(&key.replace('_', " "))));
        field.insert("format_mask".to_string(), Value::String(mask.to_string()));
        field.insert("alignment".to_string(), Value::String(alignment.to_string()));
        layout.insert(key.clone(), Value::Object(field));
    }
    Value::Object(layout)
}

fn init_readme_from(source: &Path, included: usize, total: usize) -> String {
    let name = source.file_name().and_then(|value| value.to_str()).unwrap_or("source data");
    let note = if included == 0 {
        "layout inferred; no sample rows included".to_string()
    } else if total > included {
        format!("{included} of {total} rows included as a preview")
    } else {
        format!("{included} rows included")
    };
    format!(
        "# My isis-report project\n\n- `payload.json` - a report payload inferred from `{name}` ({note}).\n- `templates/report.jinja` - a custom template extending the bundled one.\n\nReplace `data` with your full dataset (or load it with `from_csv`/`from_parquet`/`from_excel`), then generate a PDF:\n\n```console\nisis-report generate payload.json -o report.pdf --template-dir templates --template-name report.jinja\n```\n\nLive preview while editing:\n\n```console\nisis-report serve payload.json --open --watch\n```\n"
    )
}

fn init_payload_from_source(source: &Path, args: &InitArgs) -> Result<(String, usize, usize)> {
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let data_payload = match extension.as_str() {
        "csv" => {
            let delimiter = first_delimiter(&args.delimiter)?;
            crate::inputs::from_csv(source, None, None, delimiter)?
        }
        "parquet" => {
            #[cfg(feature = "parquet")]
            {
                crate::inputs::from_parquet(source, None, None)?
            }
            #[cfg(not(feature = "parquet"))]
            {
                return Err(Error::FeatureDisabled(
                    "Parquet input requires the 'parquet' feature (rebuild with --features cli,parquet)",
                ));
            }
        }
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => {
            #[cfg(feature = "excel")]
            {
                crate::inputs::from_excel(source, args.sheet.as_deref(), None, None)?
            }
            #[cfg(not(feature = "excel"))]
            {
                return Err(Error::FeatureDisabled(
                    "Excel input requires the 'excel' feature (rebuild with --features cli,excel)",
                ));
            }
        }
        other => {
            return Err(Error::option_field(
                "from",
                format!(
                    "Unsupported --from extension {other:?} for {} (expected csv, parquet or xlsx/xlsm/xls/xlsb/ods)",
                    source.display()
                ),
            ))
        }
    };
    let data = data_payload.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
    if data.is_empty() {
        return Err(Error::option_field("from", format!("No data rows found in {}", source.display())));
    }
    let layout = infer_init_layout(&data);
    let total = data.len();
    let sample: Vec<Value> = data.into_iter().take(args.sample_rows).collect();
    let included = sample.len();
    let mut meta = IndexMap::new();
    meta.insert("title".to_string(), Value::String(init_title(source)));
    meta.insert("locale".to_string(), Value::String("pt-BR".to_string()));
    let mut payload = IndexMap::new();
    payload.insert("meta".to_string(), Value::Object(meta));
    payload.insert("layout".to_string(), layout);
    payload.insert("data".to_string(), Value::Array(sample));
    let text = serde_json::to_string_pretty(&Value::Object(payload).to_json())
        .map_err(|error| Error::message(format!("Cannot encode the inferred payload as JSON: {error}")))?;
    Ok((text, included, total))
}

fn run_init(args: InitArgs) -> Result<()> {
    let (payload_text, readme_text) = if let Some(source) = args.from.as_deref() {
        let (payload, included, total) = init_payload_from_source(source, &args)?;
        (payload, init_readme_from(source, included, total))
    } else {
        (INIT_PAYLOAD.to_string(), INIT_README.to_string())
    };
    let files = vec![
        (args.directory.join("payload.json"), payload_text),
        (args.directory.join("templates").join("report.jinja"), INIT_TEMPLATE.to_string()),
        (args.directory.join("README.md"), readme_text),
    ];
    let existing: Vec<String> = files
        .iter()
        .filter(|(path, _)| path.exists())
        .map(|(path, _)| path.display().to_string())
        .collect();
    if !existing.is_empty() && !args.force {
        return Err(Error::option_field(
            "directory",
            format!("already exists (use --force): {}", existing.join(", ")),
        ));
    }
    for (path, content) in &files {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| Error::message(format!("Cannot create {}: {error}", parent.display())))?;
        }
        std::fs::write(path, content).map_err(|error| Error::message(format!("Cannot write {}: {error}", path.display())))?;
        println!("{}", path.display());
    }
    Ok(())
}

fn run_serve(args: ServeArgs) -> Result<()> {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    let listener = TcpListener::bind((args.host.as_str(), args.port))
        .map_err(|error| Error::option_field("host", format!("Cannot listen on {}:{}: {error}", args.host, args.port)))?;
    let port = listener
        .local_addr()
        .map_err(|error| Error::option_field("host", format!("Cannot read the server address: {error}")))?
        .port();
    let url = format!("http://{}:{port}/", args.host);
    println!("serving {} at {url} (Ctrl+C to stop)", args.input.display());
    if args.open {
        open_browser(&url);
    }
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else {
            continue;
        };
        let mut request_line = String::new();
        {
            let mut reader = BufReader::new(&mut stream);
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let mut header = String::new();
            while reader.read_line(&mut header).map(|read| read > 0).unwrap_or(false) {
                if header.trim().is_empty() {
                    break;
                }
                header.clear();
            }
        }
        let path = request_line.split_whitespace().nth(1).unwrap_or("/").to_string();
        let (content_type, body) = if path == "/__version" {
            ("text/plain; charset=utf-8", watch_version(&args).to_string())
        } else {
            ("text/html; charset=utf-8", render_preview(&args))
        };
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.write_all(body.as_bytes());
        let _ = stream.flush();
    }
    Ok(())
}

fn render_preview(args: &ServeArgs) -> String {
    match preview_html(args) {
        Ok(html) => html,
        Err(error) => format!(
            "<pre style='color:#b00020;font-family:monospace'>isis-report: error: {}</pre>",
            escape_html(&error.to_string())
        ),
    }
}

fn preview_html(args: &ServeArgs) -> Result<String> {
    let delimiter = first_delimiter(&args.delimiter)?;
    let format = detect_input_format(&args.input, &args.input_format)?;
    let mut payload = load_payload_with_limits(&args.input, format, delimiter, None)?;
    apply_locale(&mut payload, args.locale.as_deref());
    let options = RenderOptions {
        template_dir: args.template_dir.clone(),
        template_name: args.template_name.clone(),
        inline_css: args.inline_css,
        interactive: false,
        limits: None,
    };
    let html = Report::from_value(payload)?.render_html(&options)?;
    Ok(if args.watch { inject_reload(&html) } else { html })
}

/// Add the auto-reload script that polls `/__version`.
fn inject_reload(html: &str) -> String {
    const SCRIPT: &str = "<script>let seen;setInterval(async()=>{const r=await fetch('/__version');const n=await r.text();if(seen===undefined)seen=n;else if(n!==seen)location.reload()},1000)</script>";
    match html.rfind("</body>") {
        Some(index) => format!("{}{SCRIPT}{}", &html[..index], &html[index..]),
        None => format!("{html}{SCRIPT}"),
    }
}

/// A counter over the modification times and sizes of the watched files.
fn watch_version(args: &ServeArgs) -> u128 {
    let mut files = vec![args.input.clone()];
    if let Some(directory) = &args.template_dir {
        let mut pending = vec![directory.clone()];
        while let Some(path) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&path) else {
                continue;
            };
            for entry in entries.flatten() {
                let entry_path = entry.path();
                if entry_path.is_dir() {
                    pending.push(entry_path);
                } else {
                    files.push(entry_path);
                }
            }
        }
    }
    let mut version = 0u128;
    for path in files {
        if let Ok(metadata) = std::fs::metadata(&path) {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or_default();
            version = version.wrapping_add(modified ^ metadata.len() as u128);
        }
    }
    version
}

fn open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn read_key_file(path: &Path, require_permissions: bool) -> Result<Vec<u8>> {
    let data = std::fs::read(path).map_err(|error| Error::option_field("key_file", format!("Cannot read key file {path:?}: {error}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(path) {
            if metadata.permissions().mode() & 0o077 != 0 {
                if require_permissions {
                    return Err(Error::option_field(
                        "key_file",
                        "Key file is readable by group/others; chmod 600 or omit --require-key-permissions.",
                    ));
                }
                eprintln!("warning: key file is readable by group/others; restrict it (chmod 600)");
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = require_permissions;
    }
    Ok(data)
}

fn run_keygen(kind: KeyKind, output: &Path, public_out: Option<&Path>) -> Result<()> {
    match kind {
        KeyKind::Hmac => {
            if public_out.is_some() {
                return Err(Error::option_field("public_out", "--public-out only applies to ed25519"));
            }
            std::fs::write(output, generate_hmac_key(32)?)?;
        }
        KeyKind::Ed25519 => {
            let (private, public) = generate_ed25519_keypair()?;
            std::fs::write(output, private)?;
            if let Some(public_out) = public_out {
                std::fs::write(public_out, public)?;
            }
        }
    }
    println!("{}", output.display());
    Ok(())
}

fn run_sign(
    input: &Path,
    key_file: &Path,
    alg: AlgArg,
    key_id: Option<&str>,
    require_permissions: bool,
    output: Option<&Path>,
) -> Result<()> {
    let pdf = std::fs::read(input).map_err(|error| Error::option_field("input", format!("Cannot read PDF {input:?}: {error}")))?;
    let key = read_key_file(key_file, require_permissions)?;
    let signed = sign_pdf(&pdf, &key, alg.into(), key_id, None)?;
    let output = output.map(Path::to_path_buf).unwrap_or_else(|| {
        input.with_file_name(format!(
            "{}.signed.pdf",
            input.file_stem().and_then(|stem| stem.to_str()).unwrap_or("report")
        ))
    });
    std::fs::write(&output, signed)?;
    println!("{}", output.display());
    Ok(())
}

fn run_verify(input: &Path, key_files: &[PathBuf], alg: AlgArg, json: bool, require_permissions: bool) -> Result<bool> {
    let signed = std::fs::read(input).map_err(|error| Error::option_field("input", format!("Cannot read PDF {input:?}: {error}")))?;
    let keys: Vec<Vec<u8>> = key_files
        .iter()
        .map(|path| read_key_file(path, require_permissions))
        .collect::<Result<_>>()?;
    let info = verify_pdf(&signed, KeyMaterial::List(&keys), alg.into());
    if json {
        let object = serde_json::json!({
            "valid": info.valid,
            "reason": info.reason,
            "alg": info.alg,
            "sha256": info.sha256,
            "key_id": info.key_id,
            "issued_at": info.issued_at,
            "details": info.details,
        });
        println!("{}", object);
    } else if info.valid {
        println!("VALID");
    } else {
        println!("INVALID: {}", info.reason);
    }
    if let Some(warning) = info.details.get("warning").and_then(Value::as_str) {
        eprintln!("warning: {warning}");
    }
    Ok(info.valid)
}

fn run_inspect(input: &Path, password_env: Option<&str>, json: bool) -> Result<()> {
    let pdf = std::fs::read(input).map_err(|error| Error::option_field("input", format!("Cannot read PDF {input:?}: {error}")))?;
    let password = match password_env {
        Some(variable) => Some(read_env_password(variable, "PDF")?),
        None => None,
    };
    let info = crate::inspect_pdf_security(&pdf, password.as_deref()).map_err(|error| Error::pdf_field("pdf", error.to_string()))?;
    if json {
        let text = serde_json::to_string_pretty(&info)
            .map_err(|error| Error::option_field("json", format!("Cannot encode the security info as JSON: {error}")))?;
        println!("{text}");
    } else if info.encrypted {
        let key = info
            .key_length
            .map(|length| format!("{length}-bit"))
            .unwrap_or_else(|| "unknown length".to_string());
        println!("Encrypted: yes (V{} / R{}, {key})", info.version, info.revision);
        println!("Metadata encrypted: {}", if info.encrypt_metadata { "yes" } else { "no" });
        println!("Permissions: {}", info.permission_names());
    } else {
        println!("Encrypted: no");
        println!("Permissions: {}", info.permission_names());
    }
    Ok(())
}

/// CLI entry point.
pub fn main() -> std::process::ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    #[cfg(feature = "pdf")]
    if is_attachments_invocation(args.iter().map(OsString::as_os_str)) {
        return std::process::ExitCode::from(run_attachments_from(args) as u8);
    }
    let ParsedCli { cli, pdf } = match parse_from(args) {
        Ok(parsed) => parsed,
        Err(error) => error.exit(),
    };
    let result = match cli.command {
        Command::Generate(args) => run_generate(args, pdf).map(|_| true),
        Command::Render(args) => run_render(args).map(|_| true),
        Command::Serve(args) => run_serve(args).map(|_| true),
        Command::Init(args) => run_init(args).map(|_| true),
        Command::Diff(args) => run_diff(args),
        Command::Validate {
            input,
            input_format,
            delimiter,
            json,
            max_rows,
            max_bytes,
            unlimited,
            template_dir,
            template_name,
        } => run_validate(
            &input,
            &input_format,
            &delimiter,
            json,
            max_rows,
            max_bytes,
            unlimited,
            template_dir.as_deref(),
            &template_name,
        ),
        Command::Chart { input, output } => run_chart(&input, output.as_deref()).map(|_| true),
        Command::Qr {
            value,
            scale,
            border,
            dark,
            light,
            error,
            output,
        } => run_qr(&value, scale, border, &dark, &light, &error, output.as_deref()).map(|_| true),
        Command::Lint(args) => run_lint(args),
        Command::Schema { output } => {
            let text = serde_json::to_string_pretty(&payload_schema()).unwrap_or_default();
            if let Some(output) = output {
                std::fs::write(&output, text).map(|_| true).map_err(Error::from)
            } else {
                println!("{text}");
                Ok(true)
            }
        }
        Command::Keygen { kind, output, public_out } => run_keygen(kind, &output, public_out.as_deref()).map(|_| true),
        Command::Sign {
            input,
            key_file,
            alg,
            key_id,
            require_key_permissions,
            output,
        } => run_sign(
            &input,
            &key_file,
            alg,
            key_id.as_deref(),
            require_key_permissions,
            output.as_deref(),
        )
        .map(|_| true),
        Command::Verify {
            input,
            key_file,
            alg,
            json,
            require_key_permissions,
        } => run_verify(&input, &key_file, alg, json, require_key_permissions),
        Command::Inspect { input, password_env, json } => run_inspect(&input, password_env.as_deref(), json).map(|_| true),
        Command::Structure { input, password_env, json } => run_structure(&input, password_env.as_deref(), json).map(|_| true),
        Command::Skill { output } => run_skill(output.as_deref()).map(|_| true),
        Command::Completions { shell } => {
            let mut command = cli_command();
            let shell: clap_complete::Shell = shell.into();
            clap_complete::generate(shell, &mut command, "isis-report", &mut std::io::stdout());
            Ok(true)
        }
        Command::Man => clap_mangen::Man::new(cli_command())
            .render(&mut std::io::stdout())
            .map(|_| true)
            .map_err(Error::from),
    };
    let code = match result {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::from(1),
        Err(error) => {
            eprintln!("isis-report: error: {error}");
            std::process::ExitCode::from(2)
        }
    };
    shutdown_browser_pool();
    code
}

#[cfg(feature = "pdf")]
fn shutdown_browser_pool() {
    crate::pdf_backend::shutdown_pdf_pool();
}

#[cfg(not(feature = "pdf"))]
fn shutdown_browser_pool() {}

/// Testable command dispatcher.
pub fn run_with_args(args: &[&str]) -> i32 {
    #[cfg(feature = "pdf")]
    if is_attachments_invocation(args.iter().copied()) {
        return run_attachments_from(args.iter().copied());
    }
    let ParsedCli { cli, pdf } = match parse_from(args.iter().copied()) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{error}");
            return 2;
        }
    };
    let result = match cli.command {
        Command::Generate(args) => run_generate(args, pdf).map(|_| true),
        Command::Render(args) => run_render(args).map(|_| true),
        Command::Serve(args) => run_serve(args).map(|_| true),
        Command::Init(args) => run_init(args).map(|_| true),
        Command::Diff(args) => run_diff(args),
        Command::Validate {
            input,
            input_format,
            delimiter,
            json,
            max_rows,
            max_bytes,
            unlimited,
            template_dir,
            template_name,
        } => run_validate(
            &input,
            &input_format,
            &delimiter,
            json,
            max_rows,
            max_bytes,
            unlimited,
            template_dir.as_deref(),
            &template_name,
        ),
        Command::Chart { input, output } => run_chart(&input, output.as_deref()).map(|_| true),
        Command::Qr {
            value,
            scale,
            border,
            dark,
            light,
            error,
            output,
        } => run_qr(&value, scale, border, &dark, &light, &error, output.as_deref()).map(|_| true),
        Command::Lint(args) => run_lint(args),
        Command::Schema { output } => {
            let text = serde_json::to_string_pretty(&payload_schema()).unwrap_or_default();
            if let Some(output) = output {
                std::fs::write(&output, text).map(|_| true).map_err(Error::from)
            } else {
                println!("{text}");
                Ok(true)
            }
        }
        Command::Keygen { kind, output, public_out } => run_keygen(kind, &output, public_out.as_deref()).map(|_| true),
        Command::Sign {
            input,
            key_file,
            alg,
            key_id,
            require_key_permissions,
            output,
        } => run_sign(
            &input,
            &key_file,
            alg,
            key_id.as_deref(),
            require_key_permissions,
            output.as_deref(),
        )
        .map(|_| true),
        Command::Verify {
            input,
            key_file,
            alg,
            json,
            require_key_permissions,
        } => run_verify(&input, &key_file, alg, json, require_key_permissions),
        Command::Inspect { input, password_env, json } => run_inspect(&input, password_env.as_deref(), json).map(|_| true),
        Command::Structure { input, password_env, json } => run_structure(&input, password_env.as_deref(), json).map(|_| true),
        Command::Skill { output } => run_skill(output.as_deref()).map(|_| true),
        Command::Completions { shell } => {
            let mut command = cli_command();
            let shell: clap_complete::Shell = shell.into();
            clap_complete::generate(shell, &mut command, "isis-report", &mut std::io::stdout());
            Ok(true)
        }
        Command::Man => clap_mangen::Man::new(cli_command())
            .render(&mut std::io::stdout())
            .map(|_| true)
            .map_err(Error::from),
    };
    let code = match result {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(error) => {
            eprintln!("isis-report: error: {error}");
            2
        }
    };
    shutdown_browser_pool();
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_command_works() {
        assert_eq!(run_with_args(&["isis-report", "schema"]), 0);
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn detects_attachments_invocation() {
        assert!(is_attachments_invocation(["isis-report", "attachments", "list"]));
        assert!(is_attachments_invocation(["isis-report", "attachments", "extract"]));
        assert!(!is_attachments_invocation(["isis-report", "generate", "in.json"]));
        assert!(!is_attachments_invocation(["isis-report", "--help"]));
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn parses_encryption_flags_and_permissions() {
        let parsed = parse_from([
            "isis-report",
            "generate",
            "in.json",
            "--user-password-env",
            "USER_PW",
            "--owner-password-env",
            "OWNER_PW",
            "--permissions",
            "print,copy",
            "--no-encrypt-metadata",
        ])
        .unwrap();
        assert_eq!(parsed.pdf.user_password_env.as_deref(), Some("USER_PW"));
        assert_eq!(parsed.pdf.owner_password_env.as_deref(), Some("OWNER_PW"));
        assert_eq!(parsed.pdf.permissions.as_deref(), Some("print,copy"));
        assert!(parsed.pdf.no_encrypt_metadata);

        let all = parse_permissions("all").unwrap();
        assert!(all.print && all.copy && all.modify);
        let none = parse_permissions("none").unwrap();
        assert!(!none.print && !none.copy && !none.modify);
        let limited = parse_permissions("print,copy").unwrap();
        assert!(limited.print && limited.copy);
        assert!(!limited.modify && !limited.annotate);

        let aliases = parse_permissions("printable,print-high-quality,modify,annotate,fill-forms,assemble").unwrap();
        assert!(aliases.print && aliases.print_high_quality && aliases.modify);
        assert!(aliases.annotate && aliases.fill_forms && aliases.assemble);
        assert_eq!(SignatureAlg::from(AlgArg::Ed25519), SignatureAlg::Ed25519);
        assert_eq!(SignatureAlg::from(AlgArg::HmacSha256), SignatureAlg::HmacSha256);
        assert!(parse_permissions("bogus").is_err());
        assert!(parse_permissions(" ").is_err());
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn reads_passwords_from_environment_only() {
        let variable = "ISIS_REPORT_TEST_USER_PASSWORD";
        std::env::set_var(variable, "user-secret");
        let options = PdfCliOptions {
            user_password_env: Some(variable.to_string()),
            ..PdfCliOptions::default()
        };
        let encryption = encryption_from_options(&options).unwrap().unwrap();
        assert_eq!(encryption.user_password, "user-secret");
        assert!(encryption.owner_password.is_empty());
        assert!(encryption.encrypt_metadata);
        std::env::remove_var(variable);

        let options = PdfCliOptions {
            user_password_env: Some("ISIS_REPORT_TEST_MISSING_PASSWORD".to_string()),
            ..PdfCliOptions::default()
        };
        assert!(encryption_from_options(&options).is_err());
        std::env::set_var("ISIS_REPORT_TEST_EMPTY_PASSWORD", "");
        let options = PdfCliOptions {
            user_password_env: Some("ISIS_REPORT_TEST_EMPTY_PASSWORD".to_string()),
            ..PdfCliOptions::default()
        };
        let error = encryption_from_options(&options).unwrap_err();
        assert!(error.to_string().contains("empty"), "{error}");
        std::env::remove_var("ISIS_REPORT_TEST_EMPTY_PASSWORD");
        let options = PdfCliOptions {
            permissions: Some("copy".to_string()),
            ..PdfCliOptions::default()
        };
        assert!(encryption_from_options(&options).is_err());
    }

    #[test]
    fn detects_formats() {
        assert_eq!(detect_input_format(Path::new("x.toon"), &InputFormat::Auto).unwrap(), "toon");
        assert!(detect_input_format(Path::new("x.unknown"), &InputFormat::Auto).is_err());
        assert_eq!(
            detect_output_format(&OutputFormat::Auto, Some(Path::new("x.txt")), "html").unwrap(),
            "text"
        );
    }

    #[test]
    fn unlimited_conflicts_with_caps() {
        assert!(limits_from_args(true, Some(1), None).is_err());
        assert!(limits_from_args(true, None, None).unwrap().unwrap().is_empty());
    }

    #[test]
    fn generate_flag_conflicts_and_render_errors() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1}]}"#).unwrap();
        let input = input.to_str().unwrap();

        assert_eq!(run_with_args(&["isis-report", "generate", input, "--format", "csv", "--pdf-ua"]), 2);
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input,
                "--format",
                "csv",
                "--debug-dir",
                directory.path().to_str().unwrap(),
            ]),
            2
        );
        assert_eq!(run_with_args(&["isis-report", "render", input, "--format", "pdf"]), 2);

        std::env::set_var("ISIS_REPORT_TEST_CONFLICT_PW", "secret");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input,
                "--pdf-a",
                "3b",
                "--user-password-env",
                "ISIS_REPORT_TEST_CONFLICT_PW",
                "--output",
                directory.path().join("out.pdf").to_str().unwrap(),
            ]),
            2
        );
        std::env::remove_var("ISIS_REPORT_TEST_CONFLICT_PW");
    }

    #[test]
    fn keygen_ed25519_writes_both_keys() {
        let directory = tempfile::tempdir().unwrap();
        let private = directory.path().join("private.bin");
        let public = directory.path().join("public.bin");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "keygen",
                "--kind",
                "ed25519",
                "--output",
                private.to_str().unwrap(),
                "--public-out",
                public.to_str().unwrap(),
            ]),
            0
        );
        assert!(private.metadata().unwrap().len() > 0);
        assert!(public.metadata().unwrap().len() > 0);
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn attachments_errors_return_one() {
        assert_eq!(run_attachments_from(["isis-report", "attachments", "list", "missing.pdf"]), 1);
        assert_eq!(
            run_attachments_from(["isis-report", "attachments", "extract", "missing.pdf", "--name", "x"]),
            1
        );
    }

    #[test]
    fn generate_and_render_end_to_end() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(
            &input,
            r#"{"meta":{"title":"CLI Report","locale":"en-US"},"data":[{"name":"A","total":10.5}]}"#,
        )
        .unwrap();

        let csv = directory.path().join("report.csv");
        let status = run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--output",
            csv.to_str().unwrap(),
        ]);
        assert_eq!(status, 0);
        let text = std::fs::read_to_string(&csv).unwrap();
        assert!(text.contains("CLI Report"));
        assert!(text.contains("A,10.5"));

        let html = directory.path().join("report.html");
        let status = run_with_args(&[
            "isis-report",
            "render",
            input.to_str().unwrap(),
            "--format",
            "html",
            "--output",
            html.to_str().unwrap(),
        ]);
        assert_eq!(status, 0);
        let text = std::fs::read_to_string(&html).unwrap();
        assert!(text.contains("CLI Report"));
        assert!(text.contains("10.5"));
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn parses_pdf_ua2_and_rejects_the_ua1_conflict() {
        let parsed = parse_from(["isis-report", "generate", "in.json", "--pdf-ua-2", "--pdf-a", "4e"]).unwrap();
        assert!(parsed.pdf.pdf_ua2);
        assert!(!parsed.pdf.pdf_ua);
        assert_eq!(parsed.pdf.pdf_a, Some(PdfAConformance::A4e));
        assert!(parse_from(["isis-report", "generate", "in.json", "--pdf-ua", "--pdf-ua-2"]).is_err());
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn parses_factur_x_flags() {
        let parsed = parse_from([
            "isis-report",
            "generate",
            "in.json",
            "--factur-x",
            "invoice.xml",
            "--factur-x-level",
            "minimum",
        ])
        .unwrap();
        assert_eq!(parsed.pdf.factur_x.as_deref(), Some(std::path::Path::new("invoice.xml")));
        assert_eq!(parsed.pdf.factur_x_level.as_deref(), Some("minimum"));
        assert!(parse_from(["isis-report", "generate", "in.json", "--factur-x-level", "minimum"]).is_err());
    }

    #[test]
    fn lint_command_accepts_the_bundled_template() {
        assert_eq!(run_with_args(&["isis-report", "lint", "tabular.jinja"]), 0);
        let directory = tempfile::tempdir().unwrap();
        let template = directory.path().join("custom.jinja");
        std::fs::write(&template, "{{ meta.title }} {{ mystery }}").unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta": {"title": "T"}, "data": []}"#).unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "lint",
                "custom.jinja",
                "--template-dir",
                directory.path().to_str().unwrap(),
                "--input",
                input.to_str().unwrap()
            ]),
            1
        );
    }

    #[test]
    fn completions_and_man_pages_are_generated() {
        assert_eq!(run_with_args(&["isis-report", "completions", "bash"]), 0);
        for shell in ["zsh", "fish", "power-shell", "elvish"] {
            assert_eq!(run_with_args(&["isis-report", "completions", shell]), 0, "{shell}");
        }
        let parsed = parse_from(["isis-report", "completions", "zsh"]).unwrap();
        assert!(matches!(parsed.cli.command, Command::Completions { .. }));
        let parsed = parse_from(["isis-report", "man"]).unwrap();
        assert!(matches!(parsed.cli.command, Command::Man));
    }

    #[test]
    fn parses_pdf_metadata_flags() {
        let parsed = parse_from([
            "isis-report",
            "generate",
            "in.json",
            "--pdf-ua",
            "--pdf-a",
            "3b",
            "--author",
            "Author",
            "--subject",
            "Subject",
            "--keywords",
            "one,two",
            "--attach",
            "a.csv",
            "--attach",
            "b.pdf",
        ])
        .unwrap();
        assert!(matches!(parsed.cli.command, Command::Generate(_)));
        assert!(parsed.pdf.pdf_ua);
        assert_eq!(parsed.pdf.pdf_a, Some(PdfAConformance::A3b));
        assert_eq!(parsed.pdf.author.as_deref(), Some("Author"));
        assert_eq!(parsed.pdf.subject.as_deref(), Some("Subject"));
        assert_eq!(parsed.pdf.keywords.as_deref(), Some("one,two"));
        assert_eq!(parsed.pdf.attachments, vec![PathBuf::from("a.csv"), PathBuf::from("b.pdf")]);
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn reads_attachments_and_infers_mime() {
        let directory = tempfile::tempdir().unwrap();
        let csv = directory.path().join("data.csv");
        std::fs::write(&csv, b"a,b\n1,2\n").unwrap();
        let attachment = read_attachment(&csv).unwrap();
        assert_eq!(attachment.name, "data.csv");
        assert_eq!(attachment.mime_type, "text/csv");
        assert_eq!(attachment.data, b"a,b\n1,2\n");
        assert_eq!(mime_type_for_path(Path::new("unknown.bin")), "application/octet-stream");
        assert_eq!(mime_type_for_path(Path::new("report.PDF")), "application/pdf");
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn parses_pdfa4f() {
        let parsed = parse_from(["isis-report", "generate", "in.json", "--pdf-a", "4f"]).unwrap();
        assert_eq!(parsed.pdf.pdf_a, Some(PdfAConformance::A4f));
    }

    #[test]
    fn pdfa4f_requires_an_attachment() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
        let output = directory.path().join("report.pdf");
        let status = run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "pdf",
            "--pdf-a",
            "4f",
            "--output",
            output.to_str().unwrap(),
        ]);
        assert_eq!(status, 2);
        assert!(!output.exists());
    }

    #[test]
    fn attachments_require_a3b_or_plain_pdf() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
        let attachment = directory.path().join("a.txt");
        std::fs::write(&attachment, b"x").unwrap();
        let output = directory.path().join("report.pdf");
        let status = run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "pdf",
            "--output",
            output.to_str().unwrap(),
            "--pdf-a",
            "2b",
            "--attach",
            attachment.to_str().unwrap(),
        ]);
        assert_eq!(status, 2);
        assert!(!output.exists());
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn pdf_metadata_flags_require_pdf_output() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
        for (flag, value) in [
            ("--pdf-ua", None),
            ("--pdf-a", Some("2b")),
            ("--author", Some("value")),
            ("--subject", Some("value")),
            ("--keywords", Some("value")),
            ("--attach", Some("value")),
        ] {
            let mut args = vec!["isis-report", "generate", input.to_str().unwrap(), "--format", "csv", flag];
            if let Some(value) = value {
                args.push(value);
            }
            assert_eq!(run_with_args(&args), 2, "{flag} was accepted for CSV output");
        }
    }

    #[test]
    fn debug_dir_requires_pdf_output() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"CLI"},"data":[]}"#).unwrap();
        let status = run_with_args(&[
            "isis-report",
            "generate",
            input.to_str().unwrap(),
            "--format",
            "csv",
            "--debug-dir",
            directory.path().join("debug").to_str().unwrap(),
        ]);
        assert_eq!(status, 2);
    }

    #[cfg(feature = "sign")]
    #[test]
    fn keygen_sign_and_verify_roundtrip() {
        let directory = tempfile::tempdir().unwrap();
        let key = directory.path().join("key.bin");
        assert_eq!(
            run_with_args(&["isis-report", "keygen", "--kind", "hmac", "--output", key.to_str().unwrap()]),
            0
        );
        let pdf = directory.path().join("input.pdf");
        std::fs::write(&pdf, b"%PDF-1.4\ntrailer\n%%EOF\n").unwrap();
        let signed = directory.path().join("signed.pdf");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "sign",
                pdf.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap(),
                "--output",
                signed.to_str().unwrap()
            ]),
            0
        );
        assert!(signed.exists());
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "verify",
                signed.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap()
            ]),
            0
        );
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;

    #[test]
    fn payload_helpers_cover_formats_and_errors() {
        let directory = tempfile::tempdir().unwrap();
        let json = directory.path().join("in.json");
        std::fs::write(&json, r#"[{"a": 1}]"#).unwrap();
        let payload = load_payload(&json, "json", ',').unwrap();
        assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
        std::fs::write(&json, r#"{"meta": {"title": "T"}, "data": []}"#).unwrap();
        assert!(load_payload(&json, "json", ',').unwrap().get("meta").is_some());
        std::fs::write(&json, "42").unwrap();
        assert!(load_payload(&json, "json", ',').is_err());
        std::fs::write(&json, "{").unwrap();
        assert!(load_payload(&json, "json", ',').is_err());
        assert!(load_payload(&directory.path().join("missing.json"), "json", ',').is_err());

        let csv = directory.path().join("in.csv");
        std::fs::write(&csv, "a,b\n1,2\n").unwrap();
        assert!(load_payload(&csv, "csv", ',').unwrap().get("data").is_some());
        let toon = directory.path().join("in.toon");
        std::fs::write(&toon, "meta:\n  title: T\ndata[1]:\n  - a: 1").unwrap();
        assert!(load_payload(&toon, "toon", ',').unwrap().get("meta").is_some());
        assert!(load_payload(&json, "unknown", ',').is_err());
    }

    #[test]
    fn locale_limits_and_delimiters() {
        let mut payload = Value::from_json(serde_json::json!({"meta": {"title": "T"}, "data": []}));
        apply_locale(&mut payload, Some("en-US"));
        assert_eq!(
            payload.get("meta").and_then(|meta| meta.get("locale")).and_then(Value::as_str),
            Some("en-US")
        );
        apply_locale(&mut payload, None);

        assert_eq!(limits_from_args(false, None, None).unwrap(), None);
        let limits = limits_from_args(false, Some(2), Some(3)).unwrap().unwrap();
        assert_eq!(limits.max_rows, Some(2));
        assert_eq!(limits.max_bytes, Some(3));
        assert!(limits_from_args(true, Some(1), None).is_err());

        assert_eq!(first_delimiter(",").unwrap(), ',');
        assert!(first_delimiter("").is_err());
        assert!(first_delimiter(";;").is_err());
    }

    #[test]
    fn output_format_detection_and_read_text() {
        let directory = tempfile::tempdir().unwrap();
        let text = directory.path().join("x.txt");
        std::fs::write(&text, "hello").unwrap();
        assert_eq!(read_text(&text, "File").unwrap(), "hello");
        assert!(read_text(&directory.path().join("missing"), "File").is_err());

        for (explicit, expected) in [
            (OutputFormat::Pdf, "pdf"),
            (OutputFormat::Xlsx, "xlsx"),
            (OutputFormat::Csv, "csv"),
            (OutputFormat::Html, "html"),
            (OutputFormat::Text, "text"),
            (OutputFormat::Markdown, "markdown"),
            (OutputFormat::Json, "json"),
            (OutputFormat::Jsonl, "jsonl"),
            (OutputFormat::Parquet, "parquet"),
        ] {
            assert_eq!(detect_output_format(&explicit, None, "html").unwrap(), expected);
        }
        assert_eq!(
            detect_output_format(&OutputFormat::Auto, Some(Path::new("x.htm")), "html").unwrap(),
            "html"
        );
        assert_eq!(
            detect_output_format(&OutputFormat::Auto, Some(Path::new("x.txt")), "html").unwrap(),
            "text"
        );
        assert_eq!(detect_output_format(&OutputFormat::Auto, None, "csv").unwrap(), "csv");
        assert!(detect_output_format(&OutputFormat::Auto, Some(Path::new("x.bin")), "html").is_err());
    }

    #[test]
    fn input_format_detection_covers_extensions_and_explicit_values() {
        for (path, expected) in [
            ("x.json", "json"),
            ("x.JSON", "json"),
            ("x.jsonl", "jsonl"),
            ("x.toon", "toon"),
            ("x.csv", "csv"),
            ("x.md", "markdown"),
            ("x.markdown", "markdown"),
        ] {
            assert_eq!(detect_input_format(Path::new(path), &InputFormat::Auto).unwrap(), expected);
        }
        for (explicit, expected) in [
            (InputFormat::Json, "json"),
            (InputFormat::Jsonl, "jsonl"),
            (InputFormat::Toon, "toon"),
            (InputFormat::Csv, "csv"),
            (InputFormat::Markdown, "markdown"),
        ] {
            assert_eq!(detect_input_format(Path::new("x.unknown"), &explicit).unwrap(), expected);
        }
        assert!(detect_input_format(Path::new("x.unknown"), &InputFormat::Auto).is_err());
        assert!(detect_input_format(Path::new("x"), &InputFormat::Auto).is_err());
    }

    #[test]
    fn output_format_detection_covers_all_extensions() {
        for (path, expected) in [
            ("x.pdf", "pdf"),
            ("x.xlsx", "xlsx"),
            ("x.csv", "csv"),
            ("x.html", "html"),
            ("x.HTM", "html"),
            ("x.txt", "text"),
            ("x.md", "markdown"),
            ("x.markdown", "markdown"),
            ("x.json", "json"),
            ("x.jsonl", "jsonl"),
            ("x.parquet", "parquet"),
        ] {
            assert_eq!(
                detect_output_format(&OutputFormat::Auto, Some(Path::new(path)), "html").unwrap(),
                expected
            );
        }
        assert_eq!(detect_output_format(&OutputFormat::Auto, None, "html").unwrap(), "html");
        assert!(detect_output_format(&OutputFormat::Auto, Some(Path::new("x")), "html").is_err());
    }

    #[test]
    fn jsonl_payloads_and_invalid_lines() {
        let directory = tempfile::tempdir().unwrap();
        let jsonl = directory.path().join("in.jsonl");
        std::fs::write(&jsonl, "{\"a\": 1}\n\n{\"a\": 2}\n").unwrap();
        let payload = load_payload(&jsonl, "jsonl", ',').unwrap();
        assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(2));
        std::fs::write(&jsonl, "{\"a\": 1}\nnot-json\n").unwrap();
        assert!(load_payload(&jsonl, "jsonl", ',').is_err());
    }

    #[test]
    fn generate_default_paths_and_export_flags() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(
            &input,
            r#"{"meta":{"title":"CLI Report"},"data":[{"name":"A","total":1234.5},{"name":"B","total":2}]}"#,
        )
        .unwrap();

        assert_eq!(
            run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "text"]),
            0
        );
        assert!(directory.path().join("payload.txt").exists());

        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "html",
                "--inline-css"
            ]),
            0
        );
        let html = std::fs::read_to_string(directory.path().join("payload.html")).unwrap();
        assert!(html.contains("CLI Report"));

        let csv = directory.path().join("report.csv");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "csv",
                "--output",
                csv.to_str().unwrap(),
                "--bom",
                "--delimiter",
                ";",
                "--locale",
                "en-US"
            ]),
            0
        );
        let bytes = std::fs::read(&csv).unwrap();
        assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("A"));
        assert!(text.contains("1,234.50"));

        assert_eq!(
            run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "csv", "--unlimited"]),
            0
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "csv",
                "--max-rows",
                "1"
            ]),
            2
        );
    }

    #[test]
    fn generate_markdown_and_json_exports() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(
            &input,
            r#"{"meta":{"title":"CLI Report"},"data":[{"name":"A","total":1234.5},{"name":"B","total":2}]}"#,
        )
        .unwrap();
        assert_eq!(
            run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "markdown"]),
            0
        );
        let markdown = std::fs::read_to_string(directory.path().join("payload.md")).unwrap();
        assert!(markdown.starts_with("# CLI Report\n"), "{markdown}");
        assert!(markdown.contains("| --- |"), "{markdown}");
        assert!(markdown.contains("1.234,50"), "{markdown}");

        let json_output = directory.path().join("report.json");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "json",
                "--output",
                json_output.to_str().unwrap()
            ]),
            0
        );
        let document: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json_output).unwrap()).unwrap();
        assert_eq!(document["meta"]["title"], "CLI Report");
        assert_eq!(document["tables"][0]["rows"][0]["name"], "A");

        let jsonl_output = directory.path().join("report.jsonl");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "jsonl",
                "--output",
                jsonl_output.to_str().unwrap()
            ]),
            0
        );
        let jsonl_text = std::fs::read_to_string(&jsonl_output).unwrap();
        let first: serde_json::Value = serde_json::from_str(jsonl_text.lines().next().unwrap()).unwrap();
        assert_eq!(first["meta"]["title"], "CLI Report");
    }

    #[test]
    fn generate_reads_jsonl_toon_and_csv_inputs() {
        let directory = tempfile::tempdir().unwrap();
        let jsonl = directory.path().join("in.jsonl");
        std::fs::write(&jsonl, "{\"a\": 1}\n{\"a\": 2}\n").unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                jsonl.to_str().unwrap(),
                "--format",
                "csv",
                "--output",
                directory.path().join("jsonl.csv").to_str().unwrap()
            ]),
            0
        );

        let toon = directory.path().join("in.toon");
        std::fs::write(&toon, "meta:\n  title: T\ndata[1]:\n  - a: 1").unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                toon.to_str().unwrap(),
                "--format",
                "text",
                "--output",
                directory.path().join("toon.txt").to_str().unwrap()
            ]),
            0
        );

        let csv = directory.path().join("in.csv");
        std::fs::write(&csv, "a;b\n1;2\n").unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                csv.to_str().unwrap(),
                "--input-format",
                "csv",
                "--delimiter",
                ";",
                "--format",
                "csv",
                "--output",
                directory.path().join("csv.csv").to_str().unwrap()
            ]),
            0
        );

        let markdown = directory.path().join("in.md");
        std::fs::write(&markdown, "# T\n\n| Name | Qty |\n| --- | ---: |\n| Pen | 2 |\n").unwrap();
        let markdown_csv = directory.path().join("markdown.csv");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                markdown.to_str().unwrap(),
                "--format",
                "csv",
                "--output",
                markdown_csv.to_str().unwrap()
            ]),
            0
        );
        let text = std::fs::read_to_string(&markdown_csv).unwrap();
        assert!(text.contains("Name,Qty") && text.contains("Pen,2"), "{text}");
    }

    #[test]
    fn generate_rejects_bad_inputs_and_delimiters() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"data":[]}"#).unwrap();

        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                directory.path().join("x.unknown").to_str().unwrap(),
                "--format",
                "csv"
            ]),
            2
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--delimiter",
                "",
                "--format",
                "csv"
            ]),
            2
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--output",
                directory.path().join("x.bin").to_str().unwrap()
            ]),
            2
        );
        assert_eq!(
            run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--max-rows", "1", "--unlimited"]),
            2
        );

        let invalid = directory.path().join("invalid.json");
        std::fs::write(&invalid, "{").unwrap();
        assert_eq!(
            run_with_args(&["isis-report", "generate", invalid.to_str().unwrap(), "--format", "csv"]),
            2
        );
    }

    #[test]
    fn render_text_and_invalid_formats() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1}]}"#).unwrap();

        assert_eq!(
            run_with_args(&["isis-report", "render", input.to_str().unwrap(), "--format", "text"]),
            0
        );
        let text = directory.path().join("rendered.txt");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "render",
                input.to_str().unwrap(),
                "--format",
                "text",
                "--output",
                text.to_str().unwrap()
            ]),
            0
        );
        assert!(std::fs::read_to_string(&text).unwrap().contains("T"));
        assert_eq!(
            run_with_args(&["isis-report", "render", input.to_str().unwrap(), "--format", "csv"]),
            2
        );
        assert_eq!(
            run_with_args(&["isis-report", "render", directory.path().join("x.unknown").to_str().unwrap()]),
            2
        );
    }

    #[test]
    fn schema_and_keygen_paths() {
        let directory = tempfile::tempdir().unwrap();
        let schema = directory.path().join("schema.json");
        assert_eq!(run_with_args(&["isis-report", "schema", "--output", schema.to_str().unwrap()]), 0);
        assert!(std::fs::read_to_string(&schema).unwrap().contains("properties"));

        let key = directory.path().join("key.bin");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "keygen",
                "--kind",
                "hmac",
                "--output",
                key.to_str().unwrap(),
                "--public-out",
                directory.path().join("public.bin").to_str().unwrap()
            ]),
            2
        );

        assert_eq!(run_with_args(&["isis-report", "keygen", "--kind", "hmac"]), 2);
        assert_eq!(run_with_args(&["isis-report", "generate"]), 2);
        assert_eq!(run_with_args(&["isis-report", "generate", "x.json", "--format", "bogus"]), 2);
    }

    #[cfg(feature = "sign")]
    #[test]
    fn ed25519_keygen_writes_both_keys() {
        let directory = tempfile::tempdir().unwrap();
        let private = directory.path().join("private.pem");
        let public = directory.path().join("public.pem");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "keygen",
                "--kind",
                "ed25519",
                "--output",
                private.to_str().unwrap(),
                "--public-out",
                public.to_str().unwrap()
            ]),
            0
        );
        assert!(!std::fs::read(&private).unwrap().is_empty());
        assert!(!std::fs::read(&public).unwrap().is_empty());
    }

    #[test]
    fn sign_default_output_and_verify_json_failure() {
        let directory = tempfile::tempdir().unwrap();
        let key = directory.path().join("key.bin");
        assert_eq!(
            run_with_args(&["isis-report", "keygen", "--kind", "hmac", "--output", key.to_str().unwrap()]),
            0
        );
        let pdf = directory.path().join("report.pdf");
        std::fs::write(&pdf, b"%PDF-1.4\ntrailer\n%%EOF\n").unwrap();
        assert_eq!(
            run_with_args(&["isis-report", "sign", pdf.to_str().unwrap(), "--key-file", key.to_str().unwrap()]),
            0
        );
        let signed = directory.path().join("report.signed.pdf");
        assert!(signed.exists());
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "verify",
                signed.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap()
            ]),
            0
        );

        std::fs::write(&signed, b"not a signed pdf").unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "verify",
                signed.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap(),
                "--json"
            ]),
            1
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "verify",
                signed.to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap()
            ]),
            1
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "sign",
                directory.path().join("missing.pdf").to_str().unwrap(),
                "--key-file",
                key.to_str().unwrap()
            ]),
            2
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "verify",
                signed.to_str().unwrap(),
                "--key-file",
                directory.path().join("missing-key").to_str().unwrap()
            ]),
            2
        );
    }

    #[cfg(feature = "xlsx")]
    #[test]
    fn generate_xlsx_to_default_and_explicit_paths() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1}]}"#).unwrap();
        assert_eq!(
            run_with_args(&["isis-report", "generate", input.to_str().unwrap(), "--format", "xlsx"]),
            0
        );
        assert!(directory.path().join("payload.xlsx").exists());

        let output = directory.path().join("explicit.xlsx");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "xlsx",
                "--output",
                output.to_str().unwrap()
            ]),
            0
        );
        assert_eq!(&std::fs::read(&output).unwrap()[..2], b"PK");

        let reproducible = directory.path().join("reproducible.xlsx");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "xlsx",
                "--reproducible",
                "--output",
                reproducible.to_str().unwrap()
            ]),
            0
        );
        assert_eq!(&std::fs::read(&reproducible).unwrap()[..2], b"PK");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "csv",
                "--reproducible"
            ]),
            2
        );
    }

    #[test]
    fn stdio_detection_and_payload_readers() {
        assert!(detect_input_format(Path::new("-"), &InputFormat::Auto).is_err());
        assert_eq!(detect_input_format(Path::new("-"), &InputFormat::Jsonl).unwrap(), "jsonl");
        assert_eq!(
            detect_output_format(&OutputFormat::Auto, Some(Path::new("-")), "html").unwrap(),
            "html"
        );

        let payload = load_payload_reader(std::io::Cursor::new("{\"a\":1}\n"), "jsonl", ',', None).unwrap();
        assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
        let payload = load_payload_reader(std::io::Cursor::new("[{\"a\":1}]"), "json", ',', None).unwrap();
        assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
        let payload = load_payload_reader(std::io::Cursor::new("a,b\n1,2\n"), "csv", ',', None).unwrap();
        assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
        let payload = load_payload_reader(std::io::Cursor::new("data[1]{a}:\n  1"), "toon", ',', None).unwrap();
        assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
        assert!(load_payload_reader(std::io::Cursor::new("{}"), "unknown", ',', None).is_err());

        let limits = Limits {
            max_rows: Some(1),
            max_bytes: None,
        };
        let error = load_payload_reader(std::io::Cursor::new("{\"a\":1}\n{\"a\":2}\n"), "jsonl", ',', Some(limits)).unwrap_err();
        assert!(error.to_string().contains("max_rows"), "{error}");

        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("out.txt");
        write_output(&output, b"hello", "text").unwrap();
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "hello");
        assert!(write_output(Path::new("-"), b"%PDF", "pdf").is_err());
    }
    #[test]
    fn parses_render_interactive() {
        let parsed = parse_from(["isis-report", "render", "in.json", "--interactive"]).unwrap();
        match parsed.cli.command {
            Command::Render(args) => assert!(args.interactive),
            _ => panic!("expected the render command"),
        }
    }
    #[test]
    fn parses_serve_flags() {
        let parsed = parse_from(["isis-report", "serve", "in.json", "--watch", "--port", "0", "--open"]).unwrap();
        match parsed.cli.command {
            Command::Serve(args) => {
                assert!(args.watch);
                assert!(args.open);
                assert_eq!(args.port, 0);
            }
            _ => panic!("expected the serve command"),
        }
    }

    #[test]
    fn init_scaffolds_a_project() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("project");
        let path = target.to_str().unwrap();
        assert_eq!(run_with_args(&["isis-report", "init", path]), 0);
        assert!(target.join("payload.json").exists());
        assert!(target.join("templates").join("report.jinja").exists());
        assert!(target.join("README.md").exists());
        assert_eq!(run_with_args(&["isis-report", "init", path]), 2);
        assert_eq!(run_with_args(&["isis-report", "init", path, "--force"]), 0);
    }

    #[test]
    fn init_from_csv_infers_payload_and_samples() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("sales_data.csv");
        std::fs::write(
            &source,
            "product,qty,total,active\nPen,2,12.5,true\nPencil,4,3.0,false\nNotebook,1,9.75,true\n",
        )
        .unwrap();
        let target = directory.path().join("project");
        let target_path = target.to_str().unwrap();
        let source_path = source.to_str().unwrap();
        assert_eq!(
            run_with_args(&["isis-report", "init", target_path, "--from", source_path, "--sample-rows", "2"]),
            0
        );
        let payload: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(target.join("payload.json")).unwrap()).unwrap();
        assert_eq!(payload["meta"]["title"], "Sales Data");
        assert_eq!(payload["meta"]["locale"], "pt-BR");
        assert_eq!(payload["layout"]["product"]["label"], "Product");
        assert_eq!(payload["layout"]["product"]["format_mask"], "str");
        assert_eq!(payload["layout"]["qty"]["format_mask"], "int");
        assert_eq!(payload["layout"]["qty"]["alignment"], "right");
        assert_eq!(payload["layout"]["total"]["format_mask"], "float");
        assert_eq!(payload["layout"]["active"]["format_mask"], "bool");
        assert_eq!(payload["data"].as_array().unwrap().len(), 2);
        assert_eq!(payload["data"][0]["product"], "Pen");
        let readme = std::fs::read_to_string(target.join("README.md")).unwrap();
        assert!(readme.contains("sales_data.csv"));
        assert!(readme.contains("2 of 3 rows"));
        assert!(target.join("templates").join("report.jinja").exists());

        let payload_path = target.join("payload.json");
        assert_eq!(
            run_with_args(&["isis-report", "validate", payload_path.to_str().unwrap(), "--json"]),
            0
        );
        assert_eq!(run_with_args(&["isis-report", "init", target_path, "--from", source_path]), 2);
        assert_eq!(
            run_with_args(&["isis-report", "init", target_path, "--from", source_path, "--force"]),
            0
        );

        let unsupported = directory.path().join("data.txt");
        std::fs::write(&unsupported, "a\n1\n").unwrap();
        let unsupported_target = directory.path().join("unsupported");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "init",
                unsupported_target.to_str().unwrap(),
                "--from",
                unsupported.to_str().unwrap()
            ]),
            2
        );
    }

    #[cfg(feature = "parquet")]
    #[test]
    fn init_from_parquet_infers_payload() {
        use std::sync::Arc;

        use arrow::array::{BooleanArray, Int64Array, StringArray};
        use arrow::datatypes::{DataType as ArrowType, Field, Schema};
        use arrow::record_batch::RecordBatch;
        use parquet::arrow::ArrowWriter;

        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("orders.parquet");
        let schema = Arc::new(Schema::new(vec![
            Field::new("customer", ArrowType::Utf8, false),
            Field::new("qty", ArrowType::Int64, false),
            Field::new("active", ArrowType::Boolean, false),
        ]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![
                Arc::new(StringArray::from(vec!["ACME", "Beta"])),
                Arc::new(Int64Array::from(vec![2, 4])),
                Arc::new(BooleanArray::from(vec![true, false])),
            ],
        )
        .unwrap();
        let file = std::fs::File::create(&source).unwrap();
        let mut writer = ArrowWriter::try_new(file, schema, None).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();

        let target = directory.path().join("project");
        assert_eq!(
            run_with_args(&["isis-report", "init", target.to_str().unwrap(), "--from", source.to_str().unwrap()]),
            0
        );
        let payload: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(target.join("payload.json")).unwrap()).unwrap();
        assert_eq!(payload["meta"]["title"], "Orders");
        assert_eq!(payload["layout"]["customer"]["format_mask"], "str");
        assert_eq!(payload["layout"]["qty"]["format_mask"], "int");
        assert_eq!(payload["layout"]["active"]["format_mask"], "bool");
        assert_eq!(payload["data"].as_array().unwrap().len(), 2);
    }

    #[cfg(all(feature = "excel", feature = "xlsx"))]
    #[test]
    fn init_from_excel_infers_payload_and_sheet() {
        use rust_xlsxwriter::Workbook;

        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("ledger.xlsx");
        let mut workbook = Workbook::new();
        let notes = workbook.add_worksheet();
        notes.set_name("Notes").unwrap();
        notes.write_string(0, 0, "ignored").unwrap();
        let sheet = workbook.add_worksheet();
        sheet.set_name("Orders").unwrap();
        sheet.write_string(0, 0, "product").unwrap();
        sheet.write_string(0, 1, "qty").unwrap();
        sheet.write_string(0, 2, "total").unwrap();
        sheet.write_string(1, 0, "Pen").unwrap();
        sheet.write_number(1, 1, 2.0).unwrap();
        sheet.write_number(1, 2, 12.5).unwrap();
        sheet.write_string(2, 0, "Pencil").unwrap();
        sheet.write_number(2, 1, 4.0).unwrap();
        sheet.write_number(2, 2, 3.0).unwrap();
        workbook.save(&source).unwrap();

        let target = directory.path().join("project");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "init",
                target.to_str().unwrap(),
                "--from",
                source.to_str().unwrap(),
                "--sheet",
                "Orders",
                "--sample-rows",
                "1"
            ]),
            0
        );
        let payload: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(target.join("payload.json")).unwrap()).unwrap();
        assert_eq!(payload["meta"]["title"], "Ledger");
        assert_eq!(payload["layout"]["product"]["format_mask"], "str");
        assert_eq!(payload["layout"]["qty"]["format_mask"], "float");
        assert_eq!(payload["layout"]["total"]["format_mask"], "float");
        assert_eq!(payload["data"].as_array().unwrap().len(), 1);
        assert_eq!(payload["data"][0]["product"], "Pen");
    }

    #[test]
    fn serve_helpers_reload_and_escape() {
        let html = inject_reload("<html><body>x</body></html>");
        assert!(html.contains("<script>"), "{html}");
        assert!(html.ends_with("</body></html>"), "{html}");
        assert_eq!(escape_html("<a&\"b>"), "&lt;a&amp;&quot;b&gt;");
        let args = ServeArgs {
            input: PathBuf::from("missing.json"),
            host: "127.0.0.1".to_string(),
            port: 0,
            open: false,
            watch: true,
            input_format: InputFormat::Auto,
            locale: None,
            inline_css: false,
            delimiter: ",".to_string(),
            template_dir: None,
            template_name: "tabular.jinja".to_string(),
        };
        assert_eq!(watch_version(&args), 0);
    }
    #[test]
    fn unified_diff_splits_hunks() {
        assert_eq!(unified_diff("a\nb\n", "a\nb\n", 3, "l", "r"), "");
        let left = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n";
        let right = "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nK\nl\n";
        let diff = unified_diff(left, right, 1, "l", "r");
        assert!(diff.contains("--- l"), "{diff}");
        assert_eq!(diff.matches("@@").count(), 4, "{diff}");
        assert!(diff.contains("-b") && diff.contains("+B"), "{diff}");
        assert!(diff.contains("-k") && diff.contains("+K"), "{diff}");
        assert!(!diff.contains("-c"), "{diff}");
    }

    #[test]
    fn diff_command_compares_rendered_output() {
        let directory = tempfile::tempdir().unwrap();
        let left = directory.path().join("a.json");
        let right = directory.path().join("b.json");
        std::fs::write(
            &left,
            r#"{"meta": {"title": "A"}, "layout": {"x": {"label": "X"}}, "data": [{"x": 1}]}"#,
        )
        .unwrap();
        std::fs::write(
            &right,
            r#"{"meta": {"title": "B"}, "layout": {"x": {"label": "X"}}, "data": [{"x": 1}]}"#,
        )
        .unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "diff",
                left.to_str().unwrap(),
                right.to_str().unwrap(),
                "--format",
                "csv"
            ]),
            1
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "diff",
                left.to_str().unwrap(),
                left.to_str().unwrap(),
                "--format",
                "csv"
            ]),
            0
        );
        for format in ["markdown", "json", "jsonl"] {
            assert_eq!(
                run_with_args(&[
                    "isis-report",
                    "diff",
                    left.to_str().unwrap(),
                    right.to_str().unwrap(),
                    "--format",
                    format
                ]),
                1,
                "{format}"
            );
            assert_eq!(
                run_with_args(&[
                    "isis-report",
                    "diff",
                    left.to_str().unwrap(),
                    left.to_str().unwrap(),
                    "--format",
                    format
                ]),
                0,
                "{format}"
            );
        }
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "diff",
                left.to_str().unwrap(),
                right.to_str().unwrap(),
                "--format",
                "xlsx"
            ]),
            2
        );
    }

    #[test]
    fn diff_render_formats_cover_markdown_and_json() {
        let payload = Value::from_json(serde_json::json!({"meta": {"title": "A"}, "data": [{"x": 1}]}));
        let markdown = render_diff_input(&payload, "markdown", ',').unwrap();
        assert!(markdown.starts_with("# A\n"), "{markdown}");
        assert!(markdown.contains("| --- |") && markdown.contains("| 1 |"), "{markdown}");
        let json_text = render_diff_input(&payload, "json", ',').unwrap();
        let document: serde_json::Value = serde_json::from_str(&json_text).unwrap();
        assert_eq!(document["meta"]["title"], "A");
        assert_eq!(document["tables"][0]["rows"][0]["x"], 1);
        let jsonl = render_diff_input(&payload, "jsonl", ',').unwrap();
        let lines: Vec<serde_json::Value> = jsonl.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(lines[0]["meta"]["title"], "A");
        assert!(lines.iter().any(|line| line.get("table").is_some()), "{jsonl}");
        assert!(render_diff_input(&payload, "nope", ',').is_err());
    }
    #[test]
    fn structure_command_dumps_the_tree() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/assets/gallery/board_pack-ua.pdf");
        assert_eq!(run_with_args(&["isis-report", "structure", path, "--json"]), 0);
    }

    #[test]
    fn validate_command_reports_a_summary() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(
            &input,
            r#"{"meta":{"title":"T"},"layout":{"a":{"label":"A"}},"data":[{"a":1},{"a":2}]}"#,
        )
        .unwrap();
        assert_eq!(run_with_args(&["isis-report", "validate", input.to_str().unwrap()]), 0);
        assert_eq!(run_with_args(&["isis-report", "validate", input.to_str().unwrap(), "--json"]), 0);
        let invalid = directory.path().join("invalid.json");
        std::fs::write(&invalid, r#"{"data":"nope"}"#).unwrap();
        assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap()]), 2);
        assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap(), "--json"]), 1);
        assert_eq!(
            run_with_args(&["isis-report", "validate", input.to_str().unwrap(), "--max-rows", "1"]),
            2
        );
    }

    #[test]
    fn validate_command_checks_templates_and_json_exit_codes() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(
            &input,
            r#"{"meta":{"title":"T"},"layout":{"a":{"label":"A"}},"data":[{"a":1},{"a":2}]}"#,
        )
        .unwrap();
        let templates = directory.path().join("templates");
        std::fs::create_dir_all(&templates).unwrap();
        std::fs::write(templates.join("good.jinja"), "{{ dataset.groups | length }}").unwrap();
        std::fs::write(templates.join("bad.jinja"), "{{ mystery }}{{ dataset.groups }}").unwrap();
        std::fs::write(templates.join("broken.jinja"), "{% if %}").unwrap();
        let input_path = input.to_str().unwrap();
        let template_dir = templates.to_str().unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "validate",
                input_path,
                "--template-dir",
                template_dir,
                "--template-name",
                "good.jinja"
            ]),
            0
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "validate",
                input_path,
                "--template-dir",
                template_dir,
                "--template-name",
                "bad.jinja"
            ]),
            1
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "validate",
                input_path,
                "--template-dir",
                template_dir,
                "--template-name",
                "bad.jinja",
                "--json"
            ]),
            1
        );
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "validate",
                input_path,
                "--template-dir",
                template_dir,
                "--template-name",
                "broken.jinja",
                "--json"
            ]),
            1
        );

        let invalid = directory.path().join("invalid.json");
        std::fs::write(&invalid, r#"{"data":"nope"}"#).unwrap();
        assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap(), "--json"]), 1);
        assert_eq!(run_with_args(&["isis-report", "validate", invalid.to_str().unwrap()]), 2);
    }

    #[cfg(feature = "parquet")]
    #[test]
    fn generate_parquet_output() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(&input, r#"{"meta":{"title":"T"},"data":[{"a":1,"b":"x"},{"a":2,"b":null}]}"#).unwrap();
        let output = directory.path().join("report.parquet");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "parquet",
                "--output",
                output.to_str().unwrap()
            ]),
            0
        );
        let bytes = std::fs::read(&output).unwrap();
        assert!(bytes.starts_with(b"PAR1"));
        let payload = crate::inputs::from_parquet(&output, None, None).unwrap();
        let rows = payload.get("data").and_then(Value::as_array).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get("a"), Some(&Value::Int(1)));
        assert_eq!(rows[0].get("b").and_then(Value::as_str), Some("x"));
        assert_eq!(rows[1].get("b"), Some(&Value::Null));
    }

    #[cfg(feature = "xlsx")]
    #[test]
    fn generate_xlsx_cli_options() {
        use std::io::Read;

        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(
            &input,
            r#"{"meta":{"title":"T","sub_title":"S"},"layout":{"a":{"label":"A"},"trend":{"label":"Trend","format_mask":"sparkline"},"orders":{"order":{"label":"Order","format_mask":"int"},"total":{"label":"Total","format_mask":"float","aggregate":"sum"}}},"data":[{"a":1,"trend":[1,2,3],"orders":[{"order":1,"total":10},{"order":2,"total":20}]}]}"#,
        )
        .unwrap();
        let output = directory.path().join("options.xlsx");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "xlsx",
                "--excel-table",
                "--totals-formula",
                "--merge-title",
                "--native-sparklines",
                "--output",
                output.to_str().unwrap()
            ]),
            0
        );
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(&output).unwrap())).unwrap();
        let mut sheet = String::new();
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut sheet)
            .unwrap();
        assert!(sheet.contains(r#"ref="A1:D1""#), "{sheet}");
        assert!(sheet.contains(r#"ref="A2:D2""#), "{sheet}");
        assert!(sheet.contains("SUBTOTAL(109,D4:D5)"), "{sheet}");
        assert!(sheet.contains("x14:sparklineGroups"), "{sheet}");
        assert!(sheet.contains("tableParts"), "{sheet}");
        assert!(archive.by_name("xl/tables/table1.xml").is_ok());

        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input.to_str().unwrap(),
                "--format",
                "csv",
                "--excel-table"
            ]),
            2
        );
    }

    #[test]
    fn skill_command_writes_the_bundled_skill() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("SKILL.md");
        assert_eq!(run_with_args(&["isis-report", "skill", "--output", output.to_str().unwrap()]), 0);
        let text = std::fs::read_to_string(&output).unwrap();
        assert_eq!(text, crate::agent_skill());
        assert!(text.starts_with("---\nname: isis-report\n"), "{text}");
        assert_eq!(run_with_args(&["isis-report", "skill"]), 0);
        assert_eq!(run_with_args(&["isis-report", "skill", "--output", "missing/dir/SKILL.md"]), 2);
    }

    #[cfg(feature = "barcode")]
    #[test]
    fn qr_command_renders_svg_and_validates_options() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("qr.svg");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "qr",
                "hello",
                "--scale",
                "2",
                "--border",
                "1",
                "--dark",
                "#123456",
                "--light",
                "#ffffff",
                "--error",
                "h",
                "--output",
                output.to_str().unwrap()
            ]),
            0
        );
        let svg = std::fs::read_to_string(&output).unwrap();
        assert!(svg.starts_with("<svg"), "{svg}");
        assert!(svg.contains("aria-label=\"QR code\""), "{svg}");
        assert!(svg.contains("fill=\"#123456\""), "{svg}");
        assert!(svg.contains("width=\"46\" height=\"46\""), "{svg}");

        let alias = directory.path().join("alias.svg");
        assert_eq!(
            run_with_args(&["isis-report", "barcode", "hello", "--output", alias.to_str().unwrap()]),
            0
        );
        assert!(std::fs::read_to_string(&alias).unwrap().starts_with("<svg"));

        assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--scale", "0"]), 2);
        assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--error", "x"]), 2);
        assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--dark", "bad color;"]), 2);
        assert_eq!(run_with_args(&["isis-report", "qr", "hello", "--border", "-1"]), 2);
    }

    #[test]
    fn chart_command_renders_svg() {
        let directory = tempfile::tempdir().unwrap();
        let spec = directory.path().join("spec.json");
        let output = directory.path().join("chart.svg");
        std::fs::write(
            &spec,
            r#"{"kind": "bullet", "labels": ["Revenue"], "values": [80], "targets": [100]}"#,
        )
        .unwrap();
        assert_eq!(
            run_with_args(&["isis-report", "chart", spec.to_str().unwrap(), "--output", output.to_str().unwrap()]),
            0
        );
        let svg = std::fs::read_to_string(&output).unwrap();
        assert!(
            svg.starts_with("<svg") && svg.contains("<line") && svg.contains("Bullet chart: Revenue"),
            "{svg}"
        );

        let invalid = directory.path().join("invalid.json");
        std::fs::write(&invalid, r#"[1, 2, 3]"#).unwrap();
        assert_eq!(run_with_args(&["isis-report", "chart", invalid.to_str().unwrap()]), 2);
        assert_eq!(run_with_args(&["isis-report", "chart", spec.to_str().unwrap()]), 0);
        let broken = directory.path().join("broken.json");
        std::fs::write(&broken, "{bad").unwrap();
        assert_eq!(run_with_args(&["isis-report", "chart", broken.to_str().unwrap()]), 2);
    }

    #[test]
    fn init_error_paths_and_readme_notes() {
        let directory = tempfile::tempdir().unwrap();
        let empty = directory.path().join("empty.csv");
        std::fs::write(&empty, "name,total\n").unwrap();
        let target = directory.path().join("empty-project");
        assert_eq!(
            run_with_args(&["isis-report", "init", target.to_str().unwrap(), "--from", empty.to_str().unwrap()]),
            2
        );
        let unsupported = directory.path().join("data.txt");
        std::fs::write(&unsupported, "a\n1\n").unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "init",
                target.to_str().unwrap(),
                "--from",
                unsupported.to_str().unwrap()
            ]),
            2
        );
        let csv = directory.path().join("rows.csv");
        std::fs::write(&csv, "name,total\nA,1\n").unwrap();
        let sample_target = directory.path().join("sample-project");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "init",
                sample_target.to_str().unwrap(),
                "--from",
                csv.to_str().unwrap(),
                "--sample-rows",
                "0"
            ]),
            0
        );
        let readme = std::fs::read_to_string(sample_target.join("README.md")).unwrap();
        assert!(readme.contains("layout inferred; no sample rows included"), "{readme}");
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn cli_covers_dispatch_and_pdf_option_errors() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("payload.json");
        std::fs::write(
            &input,
            r#"{"meta":{"title":"T","locale":"en-US"},"layout":{"a":{"label":"A","format_mask":"int"}},"data":[{"a":1}]}"#,
        )
        .unwrap();
        let input_path = input.to_str().unwrap();
        let output = directory.path().join("report.pdf");
        let output_path = output.to_str().unwrap();

        assert_eq!(run_attachments_from(["isis-report", "attachments", "--help"]), 0);
        assert_eq!(run_attachments_from(["isis-report", "attachments", "bogus"]), 2);
        assert_eq!(
            run_attachments_from(["isis-report", "attachments", "extract", "missing.pdf", "--name", "x"]),
            1
        );

        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input_path,
                "--format",
                "pdf",
                "--factur-x-level",
                "basic",
                "-o",
                output_path
            ]),
            2
        );
        let invoice = directory.path().join("invoice.xml");
        std::fs::write(&invoice, "<rsm:CrossIndustryInvoice/>").unwrap();
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input_path,
                "--format",
                "pdf",
                "--pdf-a",
                "2b",
                "--factur-x",
                invoice.to_str().unwrap(),
                "-o",
                output_path
            ]),
            2
        );
        let password_var = "ISIS_REPORT_CLI_EDGE_ENCRYPT_PASSWORD";
        std::env::set_var(password_var, "secret");
        assert_eq!(
            run_with_args(&[
                "isis-report",
                "generate",
                input_path,
                "--format",
                "pdf",
                "--pdf-a",
                "2b",
                "--user-password-env",
                password_var,
                "-o",
                output_path
            ]),
            2
        );
        std::env::remove_var(password_var);

        let pdf = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/assets/gallery/board_pack-ua.pdf");
        let pdf_password = "ISIS_REPORT_CLI_EDGE_PDF_PASSWORD";
        std::env::set_var(pdf_password, "secret");
        assert_eq!(run_with_args(&["isis-report", "structure", pdf]), 0);
        assert_eq!(
            run_with_args(&["isis-report", "structure", pdf, "--json", "--password-env", pdf_password]),
            0
        );
        assert_eq!(run_with_args(&["isis-report", "inspect", pdf]), 0);
        assert_eq!(
            run_with_args(&["isis-report", "inspect", pdf, "--json", "--password-env", pdf_password]),
            0
        );
        std::env::remove_var(pdf_password);

        assert_eq!(
            run_with_args(&["isis-report", "serve", input_path, "--host", "256.256.256.256", "--port", "0"]),
            2
        );
        assert_eq!(run_with_args(&["isis-report", "man"]), 0);
        assert_eq!(run_attachments_from(["isis-report", "attachments"]), 2);
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn read_env_password_rejects_non_unicode() {
        use std::ffi::OsString;

        let variable = "ISIS_REPORT_CLI_EDGE_NON_UNICODE_PASSWORD";
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            std::env::set_var(variable, OsString::from_vec(vec![0xff]));
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            std::env::set_var(variable, OsString::from_wide(&[0xD800]));
        }
        #[cfg(any(unix, windows))]
        {
            let error = read_env_password(variable, "PDF").unwrap_err();
            assert!(error.to_string().contains("not valid Unicode"), "{error}");
            std::env::remove_var(variable);
        }
    }

    #[test]
    fn init_helpers_cover_empty_layouts_and_dates() {
        assert_eq!(infer_init_layout(&[]).as_object().unwrap().len(), 0);
        let rows = vec![Value::Object(IndexMap::from([(
            "when".to_string(),
            Value::Date(chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap()),
        )]))];
        let layout = infer_init_layout(&rows);
        assert_eq!(
            layout
                .get("when")
                .and_then(|field| field.get("format_mask"))
                .and_then(Value::as_str),
            Some("date")
        );
        assert_eq!(init_title(Path::new("---.csv")), "Report");
    }
}
