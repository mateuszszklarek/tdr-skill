//! Mechanical validation of a review against the scan it decides.
//!
//! Validation checks identity, coverage, evidence shape and constraint syntax. It does
//! not and cannot check that the cited text supports the conclusion.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Span;
use crate::document::{CandidateEntry, SCHEMA_VERSION, ScanDocument};
use crate::review::{
    Classification, Decision, DecisionConstraint, Evidence, EvidenceKind, Impact, ReviewDocument,
    Verdict,
};
use crate::verify::{GroupError, verify_candidate};

/// The result of validating a review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Validation {
    /// Whether the review may be verified and reported.
    pub valid: bool,
    /// Candidate accounting.
    pub coverage: Coverage,
    /// Every problem found: identity first, then coverage, then each decision's
    /// problems in review order.
    pub issues: Vec<Issue>,
}

impl Validation {
    /// Whether some issue makes the review unusable, beyond missing or repeated
    /// decisions.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.issues
            .iter()
            .any(|issue| !issue.code.is_coverage_gap())
    }

    /// The validation as pretty-printed JSON with a trailing newline.
    ///
    /// # Panics
    ///
    /// Never in practice: the document has only string keys and integer numbers.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self)
            .expect("a validation has string keys and integer numbers");
        json.push('\n');
        json
    }
}

/// How the review's decisions account for the scan's candidates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    /// Candidates in the scan.
    pub candidates: usize,
    /// Candidates with exactly one decision.
    pub decided: usize,
    /// Candidates without a decision, in scan order.
    pub missing: Vec<String>,
    /// Candidates with more than one decision, in scan order.
    pub duplicates: Vec<String>,
    /// Decided IDs that are not scan candidates, in review order.
    pub unknown: Vec<String>,
}

/// One validation problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// What kind of problem.
    pub code: IssueCode,
    /// Where in the review, as a JSON path such as `decisions[2].evidence`.
    pub location: String,
    /// What is wrong.
    pub message: String,
}

/// Kinds of validation problems.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueCode {
    /// The review's schema has a different major version.
    IncompatibleSchema,
    /// The review is about a different scan.
    ScanIdMismatch,
    /// A decision names an ID that is not a scan candidate.
    UnknownCandidate,
    /// A candidate has more than one decision.
    DuplicateDecision,
    /// A candidate has no decision.
    MissingDecision,
    /// A decision has an empty rationale.
    MissingRationale,
    /// A `confirmed` or `dismissed` decision cites no evidence.
    MissingEvidence,
    /// A `confirmed` or `uncertain` decision has no classification.
    MissingClassification,
    /// A `confirmed` or `uncertain` decision has no impact.
    MissingImpact,
    /// A `dismissed` or `not_applicable` decision has a classification.
    UnexpectedClassification,
    /// A `dismissed` or `not_applicable` decision has an impact.
    UnexpectedImpact,
    /// An `uncertain` decision does not say what information is missing.
    MissingInformation,
    /// An `invariant_enforced` decision has impact `defect`.
    EnforcedInvariantAsDefect,
    /// A `reachable_invalid_state` decision cites no construction or mutation path.
    UnsupportedReachability,
    /// An evidence span is not a well-formed location relative to the project.
    InvalidSpan,
    /// A constraint names a model other than the decided candidate's.
    ConstraintModelMismatch,
    /// A constraint names no fields.
    EmptyGroup,
    /// A constraint names a field more than once.
    DuplicateField,
    /// A constraint names a field the candidate does not have.
    UnknownField,
}

impl IssueCode {
    /// Whether the issue is only a gap in coverage (a missing or repeated decision),
    /// which makes the review incomplete rather than invalid input.
    #[must_use]
    pub fn is_coverage_gap(self) -> bool {
        matches!(self, Self::MissingDecision | Self::DuplicateDecision)
    }
}

/// Validates `review` against `scan`.
#[must_use]
pub fn validate(scan: &ScanDocument, review: &ReviewDocument) -> Validation {
    let mut issues = Vec::new();
    if major(&review.schema_version) != major(SCHEMA_VERSION) {
        issues.push(Issue {
            code: IssueCode::IncompatibleSchema,
            location: "schema_version".to_owned(),
            message: format!(
                "review schema {} is incompatible with {SCHEMA_VERSION}",
                review.schema_version
            ),
        });
    }
    if review.scan_id != scan.scan_id {
        issues.push(Issue {
            code: IssueCode::ScanIdMismatch,
            location: "scan_id".to_owned(),
            message: format!(
                "the review is for scan {}, not {}",
                review.scan_id, scan.scan_id
            ),
        });
    }
    let candidates = scan.candidates_by_id();
    let coverage = coverage(scan, &candidates, review, &mut issues);
    for (index, decision) in review.decisions.iter().enumerate() {
        let location = format!("decisions[{index}]");
        check_decision(&location, decision, &mut issues);
        let candidate = candidates.get(decision.candidate_id.as_str());
        if let (Some(candidate), Some(constraint)) = (candidate, &decision.constraint) {
            check_constraint(&location, candidate, constraint, &mut issues);
        }
    }
    Validation {
        valid: issues.is_empty(),
        coverage,
        issues,
    }
}

/// Accounts for every candidate, adding an issue for each gap.
fn coverage(
    scan: &ScanDocument,
    candidates: &BTreeMap<&str, &CandidateEntry>,
    review: &ReviewDocument,
    issues: &mut Vec<Issue>,
) -> Coverage {
    let mut coverage = Coverage {
        candidates: scan.candidates.len(),
        ..Coverage::default()
    };
    let mut decisions: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, decision) in review.decisions.iter().enumerate() {
        *decisions.entry(decision.candidate_id.as_str()).or_default() += 1;
        if !candidates.contains_key(decision.candidate_id.as_str()) {
            coverage.unknown.push(decision.candidate_id.clone());
            issues.push(Issue {
                code: IssueCode::UnknownCandidate,
                location: format!("decisions[{index}].candidate_id"),
                message: format!("{} is not a candidate of the scan", decision.candidate_id),
            });
        }
    }
    for candidate in &scan.candidates {
        let id = &candidate.candidate_id;
        match decisions.get(id.as_str()).copied().unwrap_or_default() {
            0 => {
                coverage.missing.push(id.clone());
                issues.push(Issue {
                    code: IssueCode::MissingDecision,
                    location: "decisions".to_owned(),
                    message: format!("candidate {id} ({}) has no decision", candidate.model),
                });
            }
            1 => coverage.decided += 1,
            count => {
                coverage.duplicates.push(id.clone());
                issues.push(Issue {
                    code: IssueCode::DuplicateDecision,
                    location: "decisions".to_owned(),
                    message: format!(
                        "candidate {id} has {count} decisions; exactly one is required"
                    ),
                });
            }
        }
    }
    coverage
}

/// Checks that `decision` carries what its verdict requires and nothing it forbids.
fn check_decision(location: &str, decision: &Decision, issues: &mut Vec<Issue>) {
    let mut report = |code, field: &str, message: String| {
        issues.push(Issue {
            code,
            location: format!("{location}.{field}"),
            message,
        });
    };
    let verdict = decision.verdict;
    if decision.rationale.trim().is_empty() {
        report(
            IssueCode::MissingRationale,
            "rationale",
            "the rationale is empty".to_owned(),
        );
    }
    let assessed = matches!(verdict, Verdict::Confirmed | Verdict::Uncertain);
    if matches!(verdict, Verdict::Confirmed | Verdict::Dismissed) && decision.evidence.is_empty() {
        report(
            IssueCode::MissingEvidence,
            "evidence",
            format!("a {verdict} decision needs evidence"),
        );
    }
    match (assessed, decision.classification) {
        (true, None) => report(
            IssueCode::MissingClassification,
            "classification",
            format!("a {verdict} decision needs a classification"),
        ),
        (false, Some(_)) => report(
            IssueCode::UnexpectedClassification,
            "classification",
            format!("a {verdict} decision must not have a classification"),
        ),
        _ => {}
    }
    match (assessed, decision.impact) {
        (true, None) => report(
            IssueCode::MissingImpact,
            "impact",
            format!("a {verdict} decision needs an impact"),
        ),
        (false, Some(_)) => report(
            IssueCode::UnexpectedImpact,
            "impact",
            format!("a {verdict} decision must not have an impact"),
        ),
        _ => {}
    }
    if verdict == Verdict::Uncertain
        && decision
            .missing_information
            .iter()
            .all(|item| item.trim().is_empty())
    {
        report(
            IssueCode::MissingInformation,
            "missing_information",
            "an uncertain decision needs the information that would settle it".to_owned(),
        );
    }
    if decision.classification == Some(Classification::InvariantEnforced)
        && decision.impact == Some(Impact::Defect)
    {
        report(
            IssueCode::EnforcedInvariantAsDefect,
            "impact",
            "an enforced invariant is not a defect; use improvement or none".to_owned(),
        );
    }
    if decision.classification == Some(Classification::ReachableInvalidState)
        && !decision.evidence.iter().any(|evidence| {
            matches!(
                evidence.kind,
                EvidenceKind::ConstructionPath | EvidenceKind::MutationPath
            )
        })
    {
        report(
            IssueCode::UnsupportedReachability,
            "evidence",
            "a reachable invalid state needs construction_path or mutation_path evidence"
                .to_owned(),
        );
    }
    for (index, evidence) in decision.evidence.iter().enumerate() {
        if let Some(problem) = span_problem(evidence) {
            report(
                IssueCode::InvalidSpan,
                &format!("evidence[{index}].span"),
                problem,
            );
        }
    }
}

/// Checks that `constraint` is about `candidate`'s model and is verifiable over its fields.
fn check_constraint(
    location: &str,
    candidate: &CandidateEntry,
    constraint: &DecisionConstraint,
    issues: &mut Vec<Issue>,
) {
    if constraint.model_ref != candidate.model {
        issues.push(Issue {
            code: IssueCode::ConstraintModelMismatch,
            location: format!("{location}.constraint.model_ref"),
            message: format!(
                "the constraint names {}, but the decided candidate is {}",
                constraint.model_ref, candidate.model
            ),
        });
        return;
    }
    if let Err(error) = verify_candidate(candidate, &constraint.expr) {
        let code = match error {
            GroupError::EmptyGroup { .. } => IssueCode::EmptyGroup,
            GroupError::DuplicateField { .. } => IssueCode::DuplicateField,
            GroupError::UnknownField { .. } => IssueCode::UnknownField,
        };
        issues.push(Issue {
            code,
            location: format!("{location}.constraint.expr.fields"),
            message: error.to_string(),
        });
    }
}

/// Why `evidence`'s span is not a well-formed project-relative location, if it is not.
fn span_problem(evidence: &Evidence) -> Option<String> {
    let Span {
        path,
        start_byte,
        end_byte,
        start_line,
        start_column,
        end_line,
        end_column,
    } = &evidence.span;
    if path.is_empty() {
        return Some("the path is empty".to_owned());
    }
    if path.starts_with('/') || path.contains('\\') || path.split('/').any(|part| part == "..") {
        return Some(format!(
            "{path} is not a `/`-separated path inside the project"
        ));
    }
    // An end before a 1-based start is caught below, so only the start is checked here.
    if *start_line == 0 || *start_column == 0 {
        return Some("lines and columns start at 1".to_owned());
    }
    if start_byte > end_byte || (start_line, start_column) > (end_line, end_column) {
        return Some("the span ends before it starts".to_owned());
    }
    None
}

/// The major component of a `MAJOR.MINOR` version.
fn major(version: &str) -> &str {
    version.split('.').next().unwrap_or(version)
}
