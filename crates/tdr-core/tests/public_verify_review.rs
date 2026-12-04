//! Verifying the constraints a validated review attaches to its decisions.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use tdr_core::document::ScanDocument;
use tdr_core::review::ReviewDocument;
use tdr_core::scan;
use tdr_core::validate::IssueCode;
use tdr_core::verify::{Outcome, verify_review};

/// The scan document of a project holding one `file` with `source`.
fn document(file: &str, source: &str) -> ScanDocument {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("tdr-verify-{}-{unique}", std::process::id()));
    fs::create_dir_all(&dir).expect("creatable");
    fs::write(dir.join(file), source).expect("writable");
    let document = ScanDocument::new(&scan(&dir).expect("project scans"));
    fs::remove_dir_all(&dir).expect("removable");
    document
}

/// Two models with two Boolean fields each, in Swift and in Rust.
const TWO_MODELS_SWIFT: &str = "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n}\n\nstruct Pallet {\n    let isStacked: Bool\n    let isWrapped: Bool\n}\n";
const TWO_MODELS_RS: &str = "pub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n}\n\npub struct Pallet {\n    pub is_stacked: bool,\n    pub is_wrapped: bool,\n}\n";

fn evidence() -> Value {
    json!([{"kind": "domain_contract", "span": {
        "path": "domain.md", "start_byte": 0, "end_byte": 10,
        "start_line": 1, "start_column": 1, "end_line": 1, "end_column": 11}}])
}

fn confirmed(candidate_id: &str, model: &str, fields: &[&str]) -> Value {
    json!({
        "candidate_id": candidate_id, "verdict": "confirmed",
        "classification": "structural_weakness", "impact": "defect",
        "rationale": "a parcel is in transit or fragile, never both", "evidence": evidence(),
        "constraint": {"model_ref": model, "expr": {"op": "exactly_one", "fields": fields}}
    })
}

fn dismissed(candidate_id: &str) -> Value {
    json!({"candidate_id": candidate_id, "verdict": "dismissed",
           "rationale": "the flags are independent", "evidence": evidence()})
}

fn review(scan: &ScanDocument, decisions: Vec<Value>) -> ReviewDocument {
    serde_json::from_value(json!({"schema_version": "0.1", "scan_id": scan.scan_id,
        "decisions": decisions, "agent_findings": []}))
    .expect("review document parses")
}

#[test]
fn each_decision_constraint_is_verified_against_its_own_candidate() {
    let scan = document("Models.swift", TWO_MODELS_SWIFT);
    let parcel = &scan.candidates[0];
    let pallet = &scan.candidates[1];
    let fields: Vec<&str> = pallet
        .facts
        .boolean_fields
        .iter()
        .take(2)
        .map(|field| field.name.as_str())
        .collect();
    let review = review(
        &scan,
        vec![
            dismissed(&parcel.candidate_id),
            confirmed(&pallet.candidate_id, &pallet.model, &fields),
        ],
    );

    let verification = verify_review(&scan, &review)
        .expect("the review is valid")
        .verification;

    assert_eq!(verification.scan_id, scan.scan_id);
    let [result] = verification.results.as_slice() else {
        panic!("one constrained decision, got {:?}", verification.results);
    };
    assert_eq!(result.candidate_id, pallet.candidate_id);
    assert_eq!(result.model_ref, pallet.model);
    let Outcome::Verified {
        total_combinations,
        invalid_combinations,
        ..
    } = result.group.outcome
    else {
        panic!("expected verified, got {:?}", result.group.outcome);
    };
    assert_eq!((total_combinations, invalid_combinations), (4, 2));
}

#[test]
fn an_invalid_review_is_not_verified() {
    let scan = document(
        "parcel.rs",
        "pub struct Parcel { in_transit: bool, is_fragile: bool }\n",
    );
    let id = scan.candidates[0].candidate_id.clone();
    let review = review(
        &scan,
        vec![confirmed(&id, "Parcel", &["in_transit", "isFragile"])],
    );

    let invalid = verify_review(&scan, &review).expect_err("isFragile is not a Rust field");

    let codes: Vec<IssueCode> = invalid
        .validation
        .issues
        .iter()
        .map(|issue| issue.code)
        .collect();
    assert_eq!(codes, [IssueCode::UnknownField]);
}

#[test]
fn a_review_with_only_coverage_gaps_still_verifies_its_constraints() {
    let scan = document("models.rs", TWO_MODELS_RS);
    let pallet = &scan.candidates[0];
    let fields: Vec<&str> = pallet
        .facts
        .boolean_fields
        .iter()
        .take(2)
        .map(|field| field.name.as_str())
        .collect();
    let review = review(
        &scan,
        vec![confirmed(&pallet.candidate_id, &pallet.model, &fields)],
    );

    let verified = verify_review(&scan, &review).expect("gaps are not errors");
    assert_eq!(verified.verification.results.len(), 1);
    assert!(!verified.validation.valid, "a candidate has no decision");
}
