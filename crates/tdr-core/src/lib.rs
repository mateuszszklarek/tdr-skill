//! Deterministic extraction, candidate rules and verification for TDR (Type-Driven Review).

mod adapters;
pub mod document;
mod model;
pub mod review;
mod rules;
pub mod validate;
pub mod verify;

use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use serde::{Deserialize, Serialize};

/// A supported source language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Kotlin (`.kt`).
    Kotlin,
    /// Rust (`.rs`).
    Rust,
    /// Swift (`.swift`).
    Swift,
}

impl Language {
    /// The language of a file, from its extension.
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "kt" => Some(Self::Kotlin),
            "rs" => Some(Self::Rust),
            "swift" => Some(Self::Swift),
            _ => None,
        }
    }
}

/// A deterministic rule in the TDR registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuleId {
    /// Independent Boolean flags that may represent exclusive states.
    Tdr001,
}

impl RuleId {
    /// The goals (plan §3) the rule maps to.
    #[must_use]
    pub fn goal_ids(self) -> &'static [&'static str] {
        match self {
            Self::Tdr001 => &["G02", "G05", "G07"],
        }
    }

    /// Why a candidate of this rule is worth reviewing.
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::Tdr001 => {
                "Several stored Boolean fields may encode exclusive alternatives; \
                 whether they do depends on the domain contract"
            }
        }
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Tdr001 => "TDR001",
        })
    }
}

/// A structure worth reviewing. A candidate is not a defect by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Content-based identifier, stable for identical scan input.
    pub candidate_id: String,
    /// The rule that emitted the candidate.
    pub rule_id: RuleId,
    /// The model's language.
    pub language: Language,
    /// Qualified name of the model the candidate is about.
    pub model: String,
    /// Where the model is declared.
    pub span: Span,
    /// The model's stored Boolean fields, in declaration order.
    pub boolean_fields: Vec<FieldFact>,
}

/// A location in a file: one span shape for every fact, candidate and witness.
///
/// Bytes are a half-open UTF-8 range. Lines and columns are 1-based; columns count
/// Unicode scalar values, and the end position is the one just past the last character.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Span {
    /// Path relative to the scan root, with `/` separators.
    pub path: String,
    /// First byte of the range.
    pub start_byte: usize,
    /// One past the last byte of the range.
    pub end_byte: usize,
    /// Line of the first character.
    pub start_line: usize,
    /// Column of the first character.
    pub start_column: usize,
    /// Line of the end position.
    pub end_line: usize,
    /// Column of the end position.
    pub end_column: usize,
}

/// A field named by a candidate, with its location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldFact {
    /// The identifier as written in source.
    pub name: String,
    /// Where the field is declared.
    pub span: Span,
}

/// The outcome of a scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    /// Every source file the scan found, in path order.
    pub files: Vec<FileReport>,
    /// Directories skipped by the exclusion policy, relative to the scan root, in order.
    pub excluded: Vec<String>,
    /// Every candidate emitted, in canonical order.
    pub candidates: Vec<Candidate>,
}

/// How the scan handled one source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReport {
    /// Path relative to the scan root, with `/` separators.
    pub path: String,
    /// The file's language.
    pub language: Language,
    /// Whether the file was analyzed.
    pub status: FileStatus,
    /// Declarations in analyzed models that this version of TDR cannot analyze, in
    /// source order.
    pub unsupported_syntax: Vec<UnsupportedSyntax>,
}

/// A declaration the scan found but could not analyze.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsupportedSyntax {
    /// 1-based line where the declaration starts.
    pub line: usize,
    /// Why the declaration is not analyzed.
    pub reason: String,
}

/// Whether a source file was analyzed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum FileStatus {
    /// Parsed without syntax errors; every model was analyzed.
    Parsed,
    /// The parser reported syntax errors. Models that contain an error are not analyzed.
    ParseError {
        /// 1-based lines where errors start, ascending.
        error_lines: Vec<usize>,
    },
    /// The file was found but this version of TDR cannot analyze it.
    Unsupported {
        /// Why the file is not analyzed.
        reason: String,
    },
}

/// An error that stops a scan.
#[derive(Debug)]
pub struct ScanError {
    path: PathBuf,
    source: io::Error,
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot read {}", self.path.display())
    }
}

impl std::error::Error for ScanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Every identifier written in `source` of `language`: names of types, fields,
/// functions and variables, without keywords, comments or string contents.
#[must_use]
pub fn identifiers(language: Language, source: &str) -> std::collections::BTreeSet<String> {
    adapters::identifiers(language, source)
}

/// Scans a file or directory.
///
/// # Errors
///
/// Returns an error when the input or a file under it cannot be read.
pub fn scan(root: &Path) -> Result<ScanReport, ScanError> {
    let mut files = Vec::new();
    let mut candidates = Vec::new();
    let discovery = discover(root)?;
    for source_file in discovery.files {
        let path = relative_path(root, &source_file.path);
        let mut unsupported_syntax = Vec::new();
        let status = if let Some(reason) = source_file.unsupported {
            FileStatus::Unsupported {
                reason: reason.to_owned(),
            }
        } else {
            let source = read(&source_file.path)?;
            let extraction = adapters::extract(source_file.language, &source);
            candidates.extend(
                extraction
                    .models
                    .iter()
                    .filter_map(|model| rules::tdr001::check(model, source_file.language, &path)),
            );
            unsupported_syntax = extraction
                .models
                .iter()
                .flat_map(|model| model.unsupported.iter().cloned())
                .collect();
            // Nested models are extracted after their parent; list declarations by line.
            unsupported_syntax.sort_by_key(|syntax: &UnsupportedSyntax| syntax.line);
            if extraction.error_lines.is_empty() {
                FileStatus::Parsed
            } else {
                FileStatus::ParseError {
                    error_lines: extraction.error_lines,
                }
            }
        };
        files.push(FileReport {
            path,
            language: source_file.language,
            status,
            unsupported_syntax,
        });
    }
    let mut excluded: Vec<String> = discovery
        .excluded
        .iter()
        .map(|dir| relative_path(root, dir))
        .collect();
    excluded.sort();
    Ok(ScanReport {
        files,
        excluded,
        candidates,
    })
}

/// Why `.kts` files are listed but not analyzed.
const KOTLIN_SCRIPT_UNSUPPORTED: &str = "Kotlin script (.kts) analysis is not implemented";

/// A source file found under the scan root.
struct SourceFile {
    path: PathBuf,
    language: Language,
    /// Why this version of TDR cannot analyze the file, if it cannot.
    unsupported: Option<&'static str>,
}

impl SourceFile {
    fn classify(path: PathBuf) -> Option<Self> {
        let (language, unsupported) = match path.extension()?.to_str()? {
            "kts" => (Language::Kotlin, Some(KOTLIN_SCRIPT_UNSUPPORTED)),
            _ => (Language::from_path(&path)?, None),
        };
        Some(Self {
            path,
            language,
            unsupported,
        })
    }
}

/// `path` relative to `root` with `/` separators; a file root is named by its file name.
fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let relative = if relative.as_os_str().is_empty() {
        path.file_name().map_or(relative, Path::new)
    } else {
        relative
    };
    relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Directory names skipped below the scan root: build output of Cargo and Gradle. Hidden
/// directories (`.git`, `.build`, ...) are skipped as well.
const EXCLUDED_DIRECTORIES: [&str; 2] = ["build", "target"];

/// The source files found under a scan root, and the directories skipped.
struct Discovery {
    /// In path order.
    files: Vec<SourceFile>,
    /// In no particular order.
    excluded: Vec<PathBuf>,
}

fn is_excluded(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.') || EXCLUDED_DIRECTORIES.contains(&name))
}

/// Lists the source files under `root` in a deterministic order.
///
/// Symbolic links below `root` are not followed, so link cycles cannot repeat files.
/// Directories matching the exclusion policy are recorded instead of entered.
fn discover(root: &Path) -> Result<Discovery, ScanError> {
    let mut files = Vec::new();
    let mut excluded = Vec::new();
    let mut pending = Vec::new();
    let metadata = fs::metadata(root).map_err(|source| ScanError {
        path: root.to_path_buf(),
        source,
    })?;
    if metadata.is_dir() {
        pending.push(root.to_path_buf());
    } else if let Some(file) = SourceFile::classify(root.to_path_buf()) {
        files.push(file);
    }
    while let Some(dir) = pending.pop() {
        let error = |source| ScanError {
            path: dir.clone(),
            source,
        };
        for entry in fs::read_dir(&dir).map_err(error)? {
            let entry = entry.map_err(error)?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(error)?;
            if file_type.is_dir() {
                if is_excluded(&path) {
                    excluded.push(path);
                } else {
                    pending.push(path);
                }
            } else if file_type.is_file()
                && let Some(file) = SourceFile::classify(path)
            {
                files.push(file);
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Discovery { files, excluded })
}

fn read(path: &Path) -> Result<String, ScanError> {
    fs::read_to_string(path).map_err(|source| ScanError {
        path: path.to_path_buf(),
        source,
    })
}
