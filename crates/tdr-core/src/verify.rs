//! Finite verification of explicit Boolean domain constraints.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::document::{CandidateEntry, SCHEMA_VERSION, ScanDocument};
use crate::review::ReviewDocument;
use crate::validate::{Validation, validate};

/// The largest group enumerated: 2^10 = 1024 combinations, so a result lists at most
/// 1024 counterexamples. Larger groups are reported [`Outcome::Unknown`].
pub const MAX_GROUP_FIELDS: usize = 10;

/// A domain constraint over fields of one scanned model.
///
/// Unknown keys are rejected: a constraint read partially would verify a different
/// contract than the one written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    /// Qualified name of the model, as the scan reports it.
    pub model_ref: String,
    /// The constraint over the model's fields.
    pub expr: Expr,
}

/// An operator applied to a group of Boolean fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expr {
    /// The operator.
    pub op: Op,
    /// The group's fields, as the adapter extracted them.
    pub fields: Vec<String>,
}

/// The supported constraint operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// Exactly one field of the group is true.
    ExactlyOne,
    /// At most one field of the group is true.
    AtMostOne,
}

/// The verifier's result for one constrained group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupResult {
    /// The group's fields, in the constraint's order.
    pub fields: Vec<String>,
    /// What the verifier could establish.
    #[serde(flatten)]
    pub outcome: Outcome,
}

/// One combination of a group's fields: each field's value.
pub type Assignment = BTreeMap<String, bool>;

/// What the verifier established for a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// Every combination of the group's fields was enumerated.
    Verified {
        /// Number of structural combinations of the group's fields.
        total_combinations: u64,
        /// Number of those combinations the constraint forbids.
        invalid_combinations: u64,
        /// Every forbidden combination, naming only the group's fields.
        counterexamples: Vec<BTreeMap<String, bool>>,
    },
    /// Nothing was decided.
    Unknown {
        /// Why the group was not decided.
        reason: String,
    },
}

impl Outcome {
    /// `(total_combinations, invalid_combinations, counterexamples)` when verified.
    #[must_use]
    pub fn as_verified(&self) -> Option<(u64, u64, &[Assignment])> {
        match self {
            Self::Verified {
                total_combinations,
                invalid_combinations,
                counterexamples,
            } => Some((*total_combinations, *invalid_combinations, counterexamples)),
            Self::Unknown { .. } => None,
        }
    }
}

/// What every verified result assumes.
pub const ASSUMPTIONS: [&str; 3] = [
    "the constraint is the stated domain contract; the verifier does not establish that it is true",
    "structural: every combination of the group's fields is assumed representable; reachability through constructors or mutation is not analyzed",
    "fields outside the group are unconstrained and not enumerated",
];

/// The verification document: results for one scan, as serialized to JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationDocument {
    /// Version of this document's schema.
    pub schema_version: String,
    /// The scan the constraints were verified against.
    pub scan_id: String,
    /// One result per constraint, in input order.
    pub results: Vec<VerificationResult>,
}

/// One constraint and the verifier's result for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationResult {
    /// The candidate whose fields were constrained.
    pub candidate_id: String,
    /// The constrained model.
    pub model_ref: String,
    /// The constraint as given.
    pub expr: Expr,
    /// The verifier's result.
    #[serde(flatten)]
    pub group: GroupResult,
    /// What the result assumes.
    pub assumptions: Vec<String>,
}

impl VerificationDocument {
    /// The document for `results` against `scan`.
    fn new(scan: &ScanDocument, results: Vec<VerificationResult>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION.to_owned(),
            scan_id: scan.scan_id.clone(),
            results,
        }
    }

    /// The document as pretty-printed JSON with a trailing newline.
    ///
    /// # Panics
    ///
    /// Never in practice: the document has only string keys and integer numbers, which
    /// always serialize.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self)
            .expect("a verification document has string keys and integer numbers");
        json.push('\n');
        json
    }

    /// Whether any result is [`Outcome::Unknown`].
    #[must_use]
    pub fn has_unknown(&self) -> bool {
        self.results
            .iter()
            .any(|result| matches!(result.group.outcome, Outcome::Unknown { .. }))
    }
}

impl VerificationResult {
    /// The result of verifying `expr` against `candidate`'s fields.
    fn new(candidate: &CandidateEntry, expr: Expr, group: GroupResult) -> Self {
        Self {
            candidate_id: candidate.candidate_id.clone(),
            model_ref: candidate.model.clone(),
            expr,
            group,
            assumptions: ASSUMPTIONS.iter().map(|&text| text.to_owned()).collect(),
        }
    }
}

/// A review's verification, with the validation that preceded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewVerification {
    /// The review's validation; it may still report missing or repeated decisions.
    pub validation: Validation,
    /// The verifier's results for the review's constraints.
    pub verification: VerificationDocument,
}

/// A review that cannot be verified because it does not validate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidReview {
    /// The validation, with every issue.
    pub validation: Validation,
}

impl fmt::Display for InvalidReview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the review does not validate ({} issue(s)); run tdr validate and fix them first",
            self.validation.issues.len()
        )
    }
}

impl std::error::Error for InvalidReview {}

/// Why a constraint cannot be verified against a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    /// No candidate in the scan is about this model.
    UnknownModel {
        /// The model the constraint names.
        model: String,
    },
    /// Several candidates have this model name.
    AmbiguousModel {
        /// The model the constraint names.
        model: String,
    },
    /// The candidate was found, but the group is not verifiable over its fields. Displays
    /// as the group error.
    Group(GroupError),
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownModel { model } => write!(f, "no candidate in the scan is about {model}"),
            Self::AmbiguousModel { model } => {
                write!(f, "several candidates in the scan are about {model}")
            }
            Self::Group(error) => error.fmt(f),
        }
    }
}

impl From<GroupError> for VerifyError {
    fn from(error: GroupError) -> Self {
        Self::Group(error)
    }
}

/// Why a group is not verifiable over a candidate's fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupError {
    /// The constraint names no fields.
    EmptyGroup {
        /// The candidate's model.
        model: String,
    },
    /// The constraint names a field more than once.
    DuplicateField {
        /// The candidate's model.
        model: String,
        /// The repeated field.
        field: String,
    },
    /// The model has no such Boolean field.
    UnknownField {
        /// The candidate's model.
        model: String,
        /// The field it does not have.
        field: String,
    },
}

impl fmt::Display for GroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyGroup { model } => write!(f, "the constraint on {model} names no fields"),
            Self::DuplicateField { model, field } => {
                write!(f, "the constraint on {model} names {field} more than once")
            }
            Self::UnknownField { model, field } => {
                write!(f, "{model} has no Boolean field {field} in the scan")
            }
        }
    }
}

impl std::error::Error for GroupError {}

/// `Group` is transparent: it displays the group error itself, so it does not also
/// return it as `source`, which would print the same message twice in an error chain.
impl std::error::Error for VerifyError {}

/// Verifies `constraint` against the Boolean fields `scan` reports for its model.
///
/// Only the group's fields are enumerated: fields the constraint does not mention are
/// unconstrained, and multiplying by their combinations would only repeat each
/// counterexample. Results are structural: every combination is assumed representable,
/// and reachability through constructors or mutation is not analyzed.
///
/// # Errors
///
/// Returns an error when the model is not in the scan or is ambiguous, or when the
/// group is empty, repeats a field, or names a field the model does not have.
pub fn verify(scan: &ScanDocument, constraint: &Constraint) -> Result<GroupResult, VerifyError> {
    Ok(verify_candidate(
        unique_candidate(scan, &constraint.model_ref)?,
        &constraint.expr,
    )?)
}

/// The verification document for one stand-alone `constraint`.
///
/// # Errors
///
/// As [`verify`].
pub fn verify_constraint(
    scan: &ScanDocument,
    constraint: Constraint,
) -> Result<VerificationDocument, VerifyError> {
    let candidate = unique_candidate(scan, &constraint.model_ref)?;
    let group = verify_candidate(candidate, &constraint.expr)?;
    Ok(VerificationDocument::new(
        scan,
        vec![VerificationResult::new(candidate, constraint.expr, group)],
    ))
}

/// Verifies every decision constraint in `review`, each against the candidate its
/// decision is about, in review order. Decisions without a constraint have no result.
///
/// The review is validated first. Missing or repeated decisions do not stop
/// verification; any other issue does.
///
/// # Errors
///
/// Returns the validation when it has issues beyond coverage gaps.
///
/// # Panics
///
/// Never in practice: validation has already checked every candidate ID and constraint.
pub fn verify_review(
    scan: &ScanDocument,
    review: &ReviewDocument,
) -> Result<ReviewVerification, InvalidReview> {
    let validation = validate(scan, review);
    if validation.has_errors() {
        return Err(InvalidReview { validation });
    }
    let results = review
        .decisions
        .iter()
        .filter_map(|decision| {
            let constraint = decision.constraint.as_ref()?;
            let candidate = scan
                .candidates
                .iter()
                .find(|candidate| candidate.candidate_id == decision.candidate_id)
                .expect("validation checked every candidate ID");
            let group = verify_candidate(candidate, &constraint.expr)
                .expect("validation checked every constraint");
            Some(VerificationResult::new(
                candidate,
                constraint.expr.clone(),
                group,
            ))
        })
        .collect();
    Ok(ReviewVerification {
        validation,
        verification: VerificationDocument::new(scan, results),
    })
}

/// Verifies `expr` against the Boolean fields of `candidate`, as [`verify`] does once it
/// has found the candidate.
///
/// # Errors
///
/// Returns an error when the group is empty, repeats a field, or names a field the
/// candidate does not have.
///
/// # Panics
///
/// Never in practice: a group has at most [`MAX_GROUP_FIELDS`] fields when it is
/// enumerated, so its counterexample count fits in a `u64`.
pub fn verify_candidate(
    candidate: &CandidateEntry,
    expr: &Expr,
) -> Result<GroupResult, GroupError> {
    let model = || candidate.model.clone();
    let fields = &expr.fields;
    if fields.is_empty() {
        return Err(GroupError::EmptyGroup { model: model() });
    }
    for (index, field) in fields.iter().enumerate() {
        if fields[..index].contains(field) {
            return Err(GroupError::DuplicateField {
                model: model(),
                field: field.clone(),
            });
        }
        if !candidate
            .facts
            .boolean_fields
            .iter()
            .any(|known| &known.name == field)
        {
            return Err(GroupError::UnknownField {
                model: model(),
                field: field.clone(),
            });
        }
    }
    if fields.len() > MAX_GROUP_FIELDS {
        return Ok(GroupResult {
            fields: fields.clone(),
            outcome: Outcome::Unknown {
                reason: format!(
                    "the group has {} fields; at most {MAX_GROUP_FIELDS} are enumerated",
                    fields.len()
                ),
            },
        });
    }
    let combinations = 1_u64 << fields.len();
    let counterexamples: Vec<BTreeMap<String, bool>> = (0..combinations)
        .filter(|&mask| !expr.op.holds(mask.count_ones()))
        .map(|mask| {
            fields
                .iter()
                .enumerate()
                .map(|(bit, field)| (field.clone(), mask & (1 << bit) != 0))
                .collect()
        })
        .collect();
    Ok(GroupResult {
        fields: fields.clone(),
        outcome: Outcome::Verified {
            total_combinations: combinations,
            invalid_combinations: u64::try_from(counterexamples.len())
                .expect("at most `combinations` counterexamples"),
            counterexamples,
        },
    })
}

/// The only candidate about `model`.
fn unique_candidate<'scan>(
    scan: &'scan ScanDocument,
    model: &str,
) -> Result<&'scan CandidateEntry, VerifyError> {
    let mut matching = scan
        .candidates
        .iter()
        .filter(|candidate| candidate.model == model);
    let candidate = matching.next().ok_or_else(|| VerifyError::UnknownModel {
        model: model.to_owned(),
    })?;
    if matching.next().is_some() {
        return Err(VerifyError::AmbiguousModel {
            model: model.to_owned(),
        });
    }
    Ok(candidate)
}

impl Op {
    /// Whether a combination with `true_count` true fields satisfies the operator.
    fn holds(self, true_count: u32) -> bool {
        match self {
            Self::ExactlyOne => true_count == 1,
            Self::AtMostOne => true_count <= 1,
        }
    }
}
