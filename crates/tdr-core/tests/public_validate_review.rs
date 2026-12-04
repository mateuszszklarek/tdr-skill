//! Mechanical validation of the semantic review a reviewer submits for a scan.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use tdr_core::document::ScanDocument;
use tdr_core::review::ReviewDocument;
use tdr_core::scan;
use tdr_core::validate::{IssueCode, validate};

/// A Rust model with two Boolean fields: one candidate.
const PARCEL: (&str, &str) = (
    "src/parcel.rs",
    "pub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n}\n",
);

/// Two Swift models with two Boolean fields each: two candidates.
const TWO_MODELS: (&str, &str) = (
    "Models.swift",
    "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n}\n\nstruct Pallet {\n    let isStacked: Bool\n    let isWrapped: Bool\n}\n",
);

/// The scan document of a project holding one `(path, source)` file.
fn document((file, source): (&str, &str)) -> ScanDocument {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("tdr-validate-{}-{unique}", std::process::id()));
    let path = dir.join(file);
    fs::create_dir_all(path.parent().expect("a parent")).expect("creatable");
    fs::write(&path, source).expect("writable");
    let document = ScanDocument::new(&scan(&dir).expect("project scans"));
    fs::remove_dir_all(&dir).expect("removable");
    document
}

fn review(value: Value) -> ReviewDocument {
    serde_json::from_value(value).expect("review document parses")
}

/// A well-formed `dismissed` decision for `candidate_id`.
fn dismissed(candidate_id: &str) -> Value {
    json!({
        "candidate_id": candidate_id,
        "verdict": "dismissed",
        "rationale": "domain.md states that the two flags are independent",
        "evidence": [{"kind": "domain_contract", "span": {
            "path": "domain.md", "start_byte": 0, "end_byte": 10,
            "start_line": 1, "start_column": 1, "end_line": 1, "end_column": 11}}]
    })
}

fn codes(scan: &ScanDocument, review: &ReviewDocument) -> Vec<IssueCode> {
    validate(scan, review)
        .issues
        .into_iter()
        .map(|issue| issue.code)
        .collect()
}

#[test]
fn one_well_formed_decision_per_candidate_is_valid() {
    let scan = document(PARCEL);
    let id = scan.candidates[0].candidate_id.clone();
    let review = review(json!({
        "schema_version": "0.1", "scan_id": scan.scan_id,
        "decisions": [dismissed(&id)], "agent_findings": []
    }));

    let validation = validate(&scan, &review);
    assert!(validation.valid, "{:?}", validation.issues);
    assert_eq!(validation.coverage.candidates, 1);
    assert_eq!(validation.coverage.decided, 1);
}

#[test]
fn a_review_of_a_different_scan_is_invalid() {
    let scan = document(PARCEL);
    let id = scan.candidates[0].candidate_id.clone();
    let review = review(json!({
        "schema_version": "0.1", "scan_id": "sha256:0000",
        "decisions": [dismissed(&id)], "agent_findings": []
    }));

    assert_eq!(codes(&scan, &review), [IssueCode::ScanIdMismatch]);
}

#[test]
fn missing_duplicate_and_unknown_decisions_are_each_reported() {
    let scan = document(TWO_MODELS);
    let ids: Vec<String> = scan
        .candidates
        .iter()
        .map(|candidate| candidate.candidate_id.clone())
        .collect();
    assert_eq!(ids.len(), 2, "Parcel and Pallet");
    let review = review(json!({
        "schema_version": "0.1", "scan_id": scan.scan_id,
        "decisions": [dismissed(&ids[0]), dismissed(&ids[0]), dismissed("TDR001-ffffffffffffffff")],
        "agent_findings": []
    }));

    let validation = validate(&scan, &review);
    assert!(!validation.valid);
    assert_eq!(validation.coverage.missing, [ids[1].clone()]);
    assert_eq!(validation.coverage.duplicates, [ids[0].clone()]);
    assert_eq!(validation.coverage.unknown, ["TDR001-ffffffffffffffff"]);
}

/// The codes `validate` reports for a single `decision` about the Rust parcel.
fn decision_codes(edit: impl FnOnce(&mut Value)) -> Vec<IssueCode> {
    let scan = document(PARCEL);
    let mut decision = dismissed(&scan.candidates[0].candidate_id);
    edit(&mut decision);
    let review = review(json!({
        "schema_version": "0.1", "scan_id": scan.scan_id,
        "decisions": [decision], "agent_findings": []
    }));
    codes(&scan, &review)
}

fn source_evidence(kind: &str) -> Value {
    json!({"kind": kind, "span": {
        "path": "src/parcel.rs", "start_byte": 0, "end_byte": 10,
        "start_line": 1, "start_column": 1, "end_line": 1, "end_column": 11}})
}

#[test]
fn a_confirmed_decision_needs_a_classification_and_an_impact() {
    let codes = decision_codes(|decision| decision["verdict"] = json!("confirmed"));
    assert_eq!(
        codes,
        [IssueCode::MissingClassification, IssueCode::MissingImpact]
    );
}

#[test]
fn a_confirmed_decision_needs_evidence() {
    let codes = decision_codes(|decision| {
        decision["verdict"] = json!("confirmed");
        decision["classification"] = json!("structural_weakness");
        decision["impact"] = json!("defect");
        decision["evidence"] = json!([]);
    });
    assert_eq!(codes, [IssueCode::MissingEvidence]);
}

#[test]
fn a_dismissed_decision_needs_evidence() {
    let codes = decision_codes(|decision| decision["evidence"] = json!([]));
    assert_eq!(codes, [IssueCode::MissingEvidence]);
}

#[test]
fn a_not_applicable_decision_needs_only_its_rationale() {
    let codes = decision_codes(|decision| {
        decision["verdict"] = json!("not_applicable");
        decision["evidence"] = json!([]);
    });
    assert_eq!(codes, []);
}

#[test]
fn every_decision_needs_a_rationale() {
    let codes = decision_codes(|decision| decision["rationale"] = json!("  "));
    assert_eq!(codes, [IssueCode::MissingRationale]);
}

#[test]
fn an_uncertain_decision_names_the_missing_information() {
    let codes = decision_codes(|decision| {
        decision["verdict"] = json!("uncertain");
        decision["classification"] = json!("unknown");
        decision["impact"] = json!("none");
        decision["evidence"] = json!([]);
    });
    assert_eq!(codes, [IssueCode::MissingInformation]);
}

#[test]
fn blank_missing_information_does_not_count_but_a_named_item_does() {
    let uncertain = |items: Value| {
        decision_codes(|decision| {
            decision["verdict"] = json!("uncertain");
            decision["classification"] = json!("unknown");
            decision["impact"] = json!("none");
            decision["missing_information"] = items;
        })
    };
    assert_eq!(uncertain(json!(["  "])), [IssueCode::MissingInformation]);
    assert_eq!(uncertain(json!(["who marks a parcel fragile"])), []);
}

#[test]
fn classification_and_impact_belong_only_to_confirmed_and_uncertain() {
    let codes = decision_codes(|decision| {
        decision["classification"] = json!("structural_weakness");
        decision["impact"] = json!("none");
    });
    assert_eq!(
        codes,
        [
            IssueCode::UnexpectedClassification,
            IssueCode::UnexpectedImpact
        ]
    );
}

#[test]
fn an_enforced_invariant_is_never_a_defect() {
    let codes = decision_codes(|decision| {
        decision["verdict"] = json!("confirmed");
        decision["classification"] = json!("invariant_enforced");
        decision["impact"] = json!("defect");
    });
    assert_eq!(codes, [IssueCode::EnforcedInvariantAsDefect]);
}

#[test]
fn a_reachable_invalid_state_cites_a_construction_or_mutation_path() {
    let without_path = decision_codes(|decision| {
        decision["verdict"] = json!("confirmed");
        decision["classification"] = json!("reachable_invalid_state");
        decision["impact"] = json!("defect");
        decision["evidence"]
            .as_array_mut()
            .expect("evidence is a list")
            .push(source_evidence("source"));
    });
    let with_path = decision_codes(|decision| {
        decision["verdict"] = json!("confirmed");
        decision["classification"] = json!("reachable_invalid_state");
        decision["impact"] = json!("defect");
        decision["evidence"]
            .as_array_mut()
            .expect("evidence is a list")
            .push(source_evidence("mutation_path"));
    });

    assert_eq!(without_path, [IssueCode::UnsupportedReachability]);
    assert_eq!(with_path, []);
}

#[test]
fn an_evidence_span_must_be_a_well_formed_relative_location() {
    for (field, value) in [
        ("path", json!("/etc/passwd")),
        ("path", json!("../outside.md")),
        ("path", json!("")),
        ("start_line", json!(0)),
        ("start_column", json!(0)),
        ("start_byte", json!(20)),
        ("end_column", json!(0)),
        ("end_line", json!(0)),
    ] {
        let codes = decision_codes(|decision| {
            decision["evidence"][0]["span"][field] = value.clone();
        });
        assert_eq!(codes, [IssueCode::InvalidSpan], "{field} = {value}");
    }
}

/// The codes for a confirmed decision about the Rust parcel with `constraint`.
fn constraint_codes(constraint: Value) -> Vec<IssueCode> {
    decision_codes(|decision| {
        decision["verdict"] = json!("confirmed");
        decision["classification"] = json!("structural_weakness");
        decision["impact"] = json!("defect");
        decision["constraint"] = constraint;
    })
}

#[test]
fn a_constraint_over_the_candidates_own_fields_is_valid() {
    let codes = constraint_codes(json!({"model_ref": "Parcel",
        "expr": {"op": "exactly_one", "fields": ["in_transit", "is_fragile"]}}));
    assert_eq!(codes, []);
}

#[test]
fn a_constraint_must_name_the_decided_candidates_model() {
    let codes = constraint_codes(json!({"model_ref": "Shipment",
        "expr": {"op": "exactly_one", "fields": ["in_transit", "is_fragile"]}}));
    assert_eq!(codes, [IssueCode::ConstraintModelMismatch]);
}

#[test]
fn a_constraint_group_is_non_empty_distinct_and_known() {
    let group = |fields: Value| {
        constraint_codes(json!({"model_ref": "Parcel",
            "expr": {"op": "exactly_one", "fields": fields}}))
    };
    assert_eq!(group(json!([])), [IssueCode::EmptyGroup]);
    assert_eq!(
        group(json!(["in_transit", "in_transit"])),
        [IssueCode::DuplicateField]
    );
    assert_eq!(
        group(json!(["in_transit", "isFragile"])),
        [IssueCode::UnknownField]
    );
}

#[test]
fn a_constraint_on_an_unknown_candidate_is_reported_once() {
    let scan = document(PARCEL);
    let mut decision = dismissed("TDR001-ffffffffffffffff");
    decision["constraint"] = json!({"model_ref": "Parcel",
        "expr": {"op": "exactly_one", "fields": ["in_transit", "is_fragile"]}});
    let review = review(json!({
        "schema_version": "0.1", "scan_id": scan.scan_id,
        "decisions": [dismissed(&scan.candidates[0].candidate_id), decision],
        "agent_findings": []
    }));
    assert_eq!(codes(&scan, &review), [IssueCode::UnknownCandidate]);
}

#[test]
fn a_zero_width_evidence_span_is_valid() {
    let codes = decision_codes(|decision| {
        let span = &mut decision["evidence"][0]["span"];
        span["end_byte"] = span["start_byte"].clone();
        span["end_line"] = span["start_line"].clone();
        span["end_column"] = span["start_column"].clone();
    });
    assert_eq!(codes, []);
}

#[test]
fn a_review_of_another_schema_major_is_incompatible_and_a_minor_is_not() {
    let scan = document(PARCEL);
    let id = scan.candidates[0].candidate_id.clone();
    let with_schema = |version: &str| {
        review(json!({
            "schema_version": version, "scan_id": scan.scan_id,
            "decisions": [dismissed(&id)], "agent_findings": []
        }))
    };
    assert_eq!(
        codes(&scan, &with_schema("1.0")),
        [IssueCode::IncompatibleSchema]
    );
    assert_eq!(codes(&scan, &with_schema("0.9")), []);
}

#[test]
fn issue_messages_name_the_verdict_as_the_review_spells_it() {
    let scan = document(PARCEL);
    for (verdict, spelled) in [
        ("dismissed", "a dismissed decision"),
        ("not_applicable", "a not_applicable decision"),
        ("uncertain", "a uncertain decision"),
    ] {
        let mut decision = dismissed(&scan.candidates[0].candidate_id);
        decision["verdict"] = json!(verdict);
        decision["impact"] = json!("none");
        let review = review(json!({
            "schema_version": "0.1", "scan_id": scan.scan_id,
            "decisions": [decision], "agent_findings": []
        }));
        let validation = validate(&scan, &review);
        assert!(
            validation
                .issues
                .iter()
                .any(|issue| issue.message.contains(spelled)),
            "{spelled}: {:?}",
            validation.issues
        );
    }
}
