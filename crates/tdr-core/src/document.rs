//! The versioned JSON scan document: the canonical, machine-readable form of a scan.
//!
//! Field order is fixed by the struct definitions and every collection is already in a
//! canonical order, so identical input yields identical bytes. The document holds no
//! volatile run metadata (timestamps, durations, absolute paths).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Candidate, FileStatus, Language, RuleId, ScanReport, Span, UnsupportedSyntax};

/// The schema version written to, and required of, scan documents.
pub const SCHEMA_VERSION: &str = "0.1";

/// The scan report as serialized to JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanDocument {
    /// Version of this document's schema.
    pub schema_version: String,
    /// The tool that produced the document.
    pub tool: Tool,
    /// The parser library and grammars, with their versions.
    pub parsers: Vec<Parser>,
    /// `sha256:` fingerprint of the document's canonical body without this field.
    pub scan_id: String,
    /// `complete` when every discovered file was analyzed, otherwise `incomplete`.
    pub completeness: Completeness,
    /// Every rule and whether it ran.
    pub rules: Vec<RuleCoverage>,
    /// Every discovered source file and its status.
    pub files: Vec<FileEntry>,
    /// Directories skipped by the exclusion policy.
    pub excluded: Vec<String>,
    /// Every candidate, in canonical order.
    pub candidates: Vec<CandidateEntry>,
}

/// The tool that produced a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    /// Always `tdr`.
    pub name: String,
    /// The tool version.
    pub version: String,
}

/// A parser library or grammar used by the scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parser {
    /// Crate name.
    pub name: String,
    /// Crate version.
    pub version: String,
}

/// Whether a scan analyzed everything it found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    /// Every discovered file parsed and every rule ran.
    Complete,
    /// Some file was unsupported, had syntax errors or held unsupported syntax.
    Incomplete,
}

/// Whether a rule ran, and for which languages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleCoverage {
    /// The rule's registry ID.
    pub rule_id: String,
    /// The goals the rule maps to.
    pub goal_ids: Vec<String>,
    /// `executed`.
    pub status: String,
    /// Languages the rule analyzes.
    pub languages: Vec<Language>,
}

/// One discovered source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Path relative to the scan root, with `/` separators.
    pub path: String,
    /// The file's language.
    pub language: Language,
    /// Whether the file was analyzed.
    #[serde(flatten)]
    pub status: FileStatus,
    /// Declarations the scan could not analyze; omitted when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported_syntax: Vec<UnsupportedSyntax>,
}

/// One candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateEntry {
    /// Content-based identifier, stable for identical scan input.
    pub candidate_id: String,
    /// The rule that emitted the candidate.
    pub rule_id: String,
    /// The goals the rule maps to.
    pub goal_ids: Vec<String>,
    /// The model's language.
    pub language: Language,
    /// Qualified name of the model.
    pub model: String,
    /// Where the model is declared.
    pub span: Span,
    /// The structural facts behind the candidate.
    pub facts: CandidateFacts,
    /// Why the structure is worth reviewing.
    pub reason: String,
    /// Always `unknown`: a scan never knows the domain contract.
    pub domain_constraint_status: String,
}

/// The structural facts behind a TDR001 candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateFacts {
    /// The model's stored Boolean fields, in declaration order.
    pub boolean_fields: Vec<FieldEntry>,
}

/// A field named by a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldEntry {
    /// The identifier as written in source.
    pub name: String,
    /// Where the field is declared.
    pub span: Span,
}

impl ScanDocument {
    /// Each candidate by its ID; for an ID listed twice, the first, as a search in
    /// order would find it.
    pub(crate) fn candidates_by_id(&self) -> BTreeMap<&str, &CandidateEntry> {
        let mut index = BTreeMap::new();
        for candidate in &self.candidates {
            index
                .entry(candidate.candidate_id.as_str())
                .or_insert(candidate);
        }
        index
    }

    /// Builds the document for `report`, computing its `scan_id`.
    #[must_use]
    pub fn new(report: &ScanReport) -> Self {
        let complete = report
            .files
            .iter()
            .all(|file| file.status == FileStatus::Parsed && file.unsupported_syntax.is_empty());
        let mut document = Self {
            schema_version: SCHEMA_VERSION.to_owned(),
            tool: Tool {
                name: "tdr".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            parsers: crate::adapters::PARSERS
                .iter()
                .map(|&(name, version)| Parser {
                    name: name.to_owned(),
                    version: version.to_owned(),
                })
                .collect(),
            scan_id: String::new(),
            completeness: if complete {
                Completeness::Complete
            } else {
                Completeness::Incomplete
            },
            rules: vec![RuleCoverage {
                rule_id: RuleId::Tdr001.to_string(),
                goal_ids: goal_ids(RuleId::Tdr001),
                status: "executed".to_owned(),
                languages: vec![Language::Kotlin, Language::Rust, Language::Swift],
            }],
            files: report
                .files
                .iter()
                .map(|file| FileEntry {
                    path: file.path.clone(),
                    language: file.language,
                    status: file.status.clone(),
                    unsupported_syntax: file.unsupported_syntax.clone(),
                })
                .collect(),
            excluded: report.excluded.clone(),
            candidates: report.candidates.iter().map(candidate_entry).collect(),
        };
        // `scan_id` is still empty, so this JSON is exactly the fingerprinted body.
        document.scan_id = fingerprint(&document.to_json());
        document
    }

    /// Reads a scan document written by [`ScanDocument::to_json`].
    ///
    /// # Errors
    ///
    /// Returns an error when `json` is not a scan document, has a different schema major
    /// version, or was changed after it was written (its `scan_id` no longer matches).
    pub fn from_json(json: &str) -> Result<Self, DocumentError> {
        let version: Versioned = serde_json::from_str(json)
            .map_err(|error| DocumentError::Malformed(error.to_string()))?;
        if major(&version.schema_version) != major(SCHEMA_VERSION) {
            return Err(DocumentError::IncompatibleSchema {
                found: version.schema_version,
            });
        }
        let document: Self = serde_json::from_str(json)
            .map_err(|error| DocumentError::Malformed(error.to_string()))?;
        let body = Self {
            scan_id: String::new(),
            ..document.clone()
        };
        let computed = fingerprint(&body.to_json());
        if computed != document.scan_id {
            return Err(DocumentError::ScanIdMismatch {
                recorded: document.scan_id,
                computed,
            });
        }
        Ok(document)
    }

    /// The document as canonical, pretty-printed JSON with a trailing newline.
    ///
    /// # Panics
    ///
    /// Never in practice: the document has only string keys and integer numbers, which
    /// always serialize.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self)
            .expect("a scan document has string keys and no non-finite numbers");
        json.push('\n');
        json
    }
}

/// Why a scan document cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentError {
    /// The text is not a scan document.
    Malformed(String),
    /// The document's schema has a different major version.
    IncompatibleSchema {
        /// The document's `schema_version`.
        found: String,
    },
    /// The document's content does not match its `scan_id`.
    ScanIdMismatch {
        /// The `scan_id` in the document.
        recorded: String,
        /// The fingerprint of its content.
        computed: String,
    },
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(reason) => write!(f, "not a scan document: {reason}"),
            Self::IncompatibleSchema { found } => write!(
                f,
                "scan schema {found} is incompatible with this tool's schema {SCHEMA_VERSION}"
            ),
            Self::ScanIdMismatch { recorded, computed } => write!(
                f,
                "scan_id {recorded} does not match the scan's content ({computed}); \
                 the scan was modified after it was written"
            ),
        }
    }
}

impl std::error::Error for DocumentError {}

/// Just enough of a document to check its version before reading the rest.
#[derive(Deserialize)]
struct Versioned {
    schema_version: String,
}

/// The major component of a `MAJOR.MINOR` version.
fn major(version: &str) -> &str {
    version.split('.').next().unwrap_or(version)
}

/// `sha256:` and the hex digest of `body`.
fn fingerprint(body: &str) -> String {
    let digest = Sha256::digest(body.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

fn goal_ids(rule: RuleId) -> Vec<String> {
    rule.goal_ids()
        .iter()
        .map(|&goal| goal.to_owned())
        .collect()
}

fn candidate_entry(candidate: &Candidate) -> CandidateEntry {
    CandidateEntry {
        candidate_id: candidate.candidate_id.clone(),
        rule_id: candidate.rule_id.to_string(),
        goal_ids: goal_ids(candidate.rule_id),
        language: candidate.language,
        model: candidate.model.clone(),
        span: candidate.span.clone(),
        facts: CandidateFacts {
            boolean_fields: candidate
                .boolean_fields
                .iter()
                .map(|field| FieldEntry {
                    name: field.name.clone(),
                    span: field.span.clone(),
                })
                .collect(),
        },
        reason: candidate.rule_id.reason().to_owned(),
        domain_constraint_status: "unknown".to_owned(),
    }
}
