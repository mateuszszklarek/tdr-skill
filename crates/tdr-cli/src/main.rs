//! The `tdr` command-line interface.
//!
//! Exit codes: 0 completed; 2 invalid input or execution error (including an invalid
//! review); 3 incomplete under `--strict`. Reports go to stdout or `--output`; diagnostics go to stderr.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{Parser, Subcommand, ValueEnum};
use tdr_core::document::{Completeness, ScanDocument};
use tdr_core::review::ReviewDocument;
use tdr_core::verify::{Constraint, verify_constraint, verify_review};

/// Exit code for invalid input or an execution error.
const EXIT_ERROR: u8 = 2;
/// Exit code for an incomplete result under `--strict`.
const EXIT_INCOMPLETE: u8 = 3;

/// TDR — Type-Driven Review. Deterministic analysis. Semantic reasoning.
#[derive(Debug, Parser)]
#[command(name = "tdr", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Scan a file or directory for modeling candidates.
    Scan {
        /// File or directory to scan.
        path: PathBuf,
        /// Output format.
        #[arg(long, value_enum, default_value_t = Format::Json)]
        format: Format,
        /// Write the report to this file instead of stdout.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Exit 3 when coverage is incomplete (unsupported files, parse errors).
        #[arg(long)]
        strict: bool,
    },
    /// Validate a review's decisions against the scan they decide.
    Validate {
        /// The scan document, as written by `tdr scan`.
        #[arg(long)]
        scan: PathBuf,
        /// The review document with one decision per candidate.
        #[arg(long)]
        review: PathBuf,
        /// Output format.
        #[arg(long, value_enum, default_value_t = Format::Json)]
        format: Format,
        /// Write the validation to this file instead of stdout.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Exit 3 when a candidate is missing a decision or has several.
        #[arg(long)]
        strict: bool,
    },
    /// Verify domain constraints (a review's, or one stand-alone) against a scan's facts.
    Verify {
        /// The scan document, as written by `tdr scan`.
        #[arg(long)]
        scan: PathBuf,
        /// A review document; verifies the constraint of each decision.
        #[arg(
            long,
            required_unless_present = "constraint",
            conflicts_with = "constraint"
        )]
        review: Option<PathBuf>,
        /// A constraint document: `{"model_ref": ..., "expr": {"op": ..., "fields": [...]}}`.
        #[arg(long)]
        constraint: Option<PathBuf>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = Format::Json)]
        format: Format,
        /// Write the result to this file instead of stdout.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Exit 3 when a group could not be decided or a review misses decisions.
        #[arg(long)]
        strict: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    /// Versioned, canonical JSON.
    Json,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("tdr: {error:#}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    match cli.command {
        Command::Scan {
            path,
            format: Format::Json,
            output,
            strict,
        } => scan(&path, output.as_deref(), strict),
        Command::Validate {
            scan,
            review,
            format: Format::Json,
            output,
            strict,
        } => validate(&scan, &review, output.as_deref(), strict),
        Command::Verify {
            scan,
            review,
            constraint,
            format: Format::Json,
            output,
            strict,
        } => verify(
            &scan,
            review.as_deref(),
            constraint.as_deref(),
            output.as_deref(),
            strict,
        ),
    }
}

fn scan(path: &Path, output: Option<&Path>, strict: bool) -> anyhow::Result<ExitCode> {
    let document = ScanDocument::new(&tdr_core::scan(path)?);
    emit(&document.to_json(), output)?;
    Ok(incomplete_if(
        strict && document.completeness == Completeness::Incomplete,
    ))
}

fn validate(
    scan: &Path,
    review: &Path,
    output: Option<&Path>,
    strict: bool,
) -> anyhow::Result<ExitCode> {
    let scan_document = read_scan(scan)?;
    let review_document = read_review(review)?;
    let validation = tdr_core::validate::validate(&scan_document, &review_document);
    emit(&validation.to_json(), output)?;
    if validation.has_errors() {
        eprintln!(
            "tdr: the review is invalid: {} issue(s); see the validation's issues",
            validation.issues.len()
        );
        return Ok(ExitCode::from(EXIT_ERROR));
    }
    Ok(incomplete_if(strict && !validation.valid))
}

fn verify(
    scan: &Path,
    review: Option<&Path>,
    constraint: Option<&Path>,
    output: Option<&Path>,
    strict: bool,
) -> anyhow::Result<ExitCode> {
    let scan_document = read_scan(scan)?;
    let (document, complete) = if let Some(review) = review {
        let verified = verify_review(&scan_document, &read_review(review)?)?;
        (verified.verification, verified.validation.valid)
    } else {
        // clap requires exactly one of --review and --constraint.
        let constraint = constraint.context("--review or --constraint is required")?;
        let constraint_document: Constraint = serde_json::from_str(&read(constraint)?)
            .with_context(|| format!("{}: not a constraint document", constraint.display()))?;
        (
            verify_constraint(&scan_document, constraint_document)?,
            true,
        )
    };
    emit(&document.to_json(), output)?;
    Ok(incomplete_if(
        strict && (!complete || document.has_unknown()),
    ))
}

/// Exit 3 when `incomplete`, otherwise 0.
fn incomplete_if(incomplete: bool) -> ExitCode {
    if incomplete {
        ExitCode::from(EXIT_INCOMPLETE)
    } else {
        ExitCode::SUCCESS
    }
}

/// Reads and checks a scan document.
fn read_scan(scan: &Path) -> anyhow::Result<ScanDocument> {
    ScanDocument::from_json(&read(scan)?).with_context(|| scan.display().to_string())
}

/// Reads a review document.
fn read_review(review: &Path) -> anyhow::Result<ReviewDocument> {
    serde_json::from_str(&read(review)?)
        .with_context(|| format!("{}: not a review document", review.display()))
}

/// Reads a UTF-8 input file.
fn read(path: &Path) -> anyhow::Result<String> {
    fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

/// Writes `text` to `output`, or to stdout when there is none.
fn emit(text: &str, output: Option<&Path>) -> anyhow::Result<()> {
    match output {
        Some(file) => {
            fs::write(file, text).with_context(|| format!("cannot write {}", file.display()))
        }
        None => {
            print!("{text}");
            Ok(())
        }
    }
}
