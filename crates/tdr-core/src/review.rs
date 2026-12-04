//! The review document: one semantic decision per scan candidate, as a reviewer submits
//! it for validation and verification.
//!
//! Unknown keys are rejected everywhere, so a misspelled field fails loudly instead of
//! being read as absent.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Span;
use crate::verify::Expr;

/// A reviewer's decisions for one scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewDocument {
    /// Version of the review schema.
    pub schema_version: String,
    /// The `scan_id` of the scan the decisions are about.
    pub scan_id: String,
    /// Exactly one decision per scan candidate.
    pub decisions: Vec<Decision>,
    /// Issues the reviewer found outside the scan's candidates.
    pub agent_findings: Vec<AgentFinding>,
}

/// The decision about one candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// The candidate decided.
    pub candidate_id: String,
    /// The verdict.
    pub verdict: Verdict,
    /// What kind of weakness, for `confirmed` and `uncertain`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<Classification>,
    /// How much it matters, for `confirmed` and `uncertain`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<Impact>,
    /// Why the verdict follows from the evidence.
    pub rationale: String,
    /// Where the verdict's support is.
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    /// What would settle an `uncertain` verdict.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_information: Vec<String>,
    /// The domain constraint the verdict relies on, over the candidate's fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint: Option<DecisionConstraint>,
    /// The proposed representation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<String>,
}

/// A candidate verdict (plan §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The structure violates or weakly expresses a domain requirement.
    Confirmed,
    /// The representation fits the domain.
    Dismissed,
    /// The evidence cannot settle it.
    Uncertain,
    /// The candidate is a detection error.
    NotApplicable,
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Confirmed => "confirmed",
            Self::Dismissed => "dismissed",
            Self::Uncertain => "uncertain",
            Self::NotApplicable => "not_applicable",
        })
    }
}

/// What kind of modeling weakness a decision describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    /// The representation permits invalid states; no construction path is shown.
    StructuralWeakness,
    /// A construction or mutation path to an invalid state is shown.
    ReachableInvalidState,
    /// A legitimate domain state cannot be represented.
    MissingValidState,
    /// Meaningful cases are not handled.
    IncompleteHandling,
    /// The invariant holds through enforced construction or mutation.
    InvariantEnforced,
    /// The kind cannot be determined.
    Unknown,
}

/// How much a decision matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    /// A real modeling bug, eligible to block under policy.
    Defect,
    /// A non-blocking design suggestion.
    Improvement,
    /// No change is needed.
    None,
}

/// One piece of evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    /// What the evidence is.
    pub kind: EvidenceKind,
    /// Where it is.
    pub span: Span,
}

/// Kinds of evidence a decision can cite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    /// A stated domain rule (requirements, domain documentation).
    DomainContract,
    /// Other documentation.
    Documentation,
    /// The declaration or other source code.
    Source,
    /// A test.
    Test,
    /// Code that uses the model.
    Caller,
    /// A constructor, factory or decoder that builds the model.
    ConstructionPath,
    /// A setter or other code that changes the model.
    MutationPath,
}

/// A constraint attached to a decision; the model is the decided candidate's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionConstraint {
    /// The candidate's model, as the scan names it.
    pub model_ref: String,
    /// The constraint over the candidate's fields.
    pub expr: Expr,
}

/// An issue the reviewer found that no candidate covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentFinding {
    /// One-line statement of the issue.
    pub summary: String,
    /// Why it is an issue.
    pub rationale: String,
    /// How much it matters.
    pub impact: Impact,
    /// Where its support is.
    pub evidence: Vec<Evidence>,
}
