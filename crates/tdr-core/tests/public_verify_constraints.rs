//! Verifying an explicit Boolean domain constraint against the scanned model.

use std::collections::BTreeMap;

use tdr_core::document::ScanDocument;
use tdr_core::scan;
use tdr_core::verify::{
    Constraint, Expr, GroupError, GroupResult, Op, Outcome, VerifyError, verify,
};

/// A Rust model with two Boolean fields.
const PARCEL_RS: &str =
    "pub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n}\n";

/// A Rust model whose state is an enum: no Boolean fields, no candidate.
const PARCEL_STATUS_RS: &str = "pub enum Status {\n    InTransit,\n    Delivered,\n}\n\npub struct Parcel {\n    pub status: Status,\n}\n\nimpl Parcel {\n    pub fn is_delivered(&self) -> bool {\n        matches!(self.status, Status::Delivered)\n    }\n}\n";

fn constraint(model: &str, op: Op, fields: &[&str]) -> Constraint {
    Constraint {
        model_ref: model.to_owned(),
        expr: Expr {
            op,
            fields: fields.iter().map(|&field| field.to_owned()).collect(),
        },
    }
}

/// `(total, invalid, counterexamples)` of a verified result.
fn verified(result: GroupResult) -> (u64, u64, Vec<BTreeMap<String, bool>>) {
    match result.outcome {
        Outcome::Verified {
            total_combinations,
            invalid_combinations,
            counterexamples,
        } => (total_combinations, invalid_combinations, counterexamples),
        Outcome::Unknown { reason } => panic!("expected a verified result, got unknown: {reason}"),
    }
}

fn assignment(pairs: &[(&str, bool)]) -> BTreeMap<String, bool> {
    pairs
        .iter()
        .map(|&(field, value)| (field.to_owned(), value))
        .collect()
}

#[test]
fn exactly_one_of_two_flags_has_two_structural_counterexamples() {
    let scan = rust_project("doc-0", &[("parcel.rs", PARCEL_RS)]);
    let result = verify(
        &scan,
        &constraint("Parcel", Op::ExactlyOne, &["in_transit", "is_fragile"]),
    )
    .expect("constraint verifies");

    assert_eq!(result.fields, ["in_transit", "is_fragile"]);
    let (total, invalid, counterexamples) = verified(result);
    assert_eq!((total, invalid), (4, 2));
    assert_eq!(
        counterexamples,
        [
            assignment(&[("in_transit", false), ("is_fragile", false)]),
            assignment(&[("in_transit", true), ("is_fragile", true)]),
        ]
    );
}

#[test]
fn at_most_one_allows_neither_flag() {
    let scan = rust_project(
        "doc-4",
        &[(
            "Parcel.swift",
            "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n}\n",
        )],
    );
    let result = verify(
        &scan,
        &constraint("Parcel", Op::AtMostOne, &["inTransit", "isFragile"]),
    )
    .expect("constraint verifies");

    let (_, invalid, counterexamples) = verified(result);
    assert_eq!(invalid, 1);
    assert_eq!(
        counterexamples,
        [assignment(&[("inTransit", true), ("isFragile", true)])]
    );
}

#[test]
fn a_group_is_counted_alone_and_names_only_its_own_fields() {
    let scan = rust_project(
        "doc-5",
        &[(
            "Parcel.kt",
            "data class Parcel(val inTransit: Boolean, val isFragile: Boolean, val isInsured: Boolean, val isExpress: Boolean)\n",
        )],
    );
    let result = verify(
        &scan,
        &constraint("Parcel", Op::ExactlyOne, &["inTransit", "isFragile"]),
    )
    .expect("constraint verifies");

    let (total, invalid, counterexamples) = verified(result);
    assert_eq!((total, invalid), (4, 2));
    assert!(
        counterexamples
            .iter()
            .all(|witness| witness.keys().eq(["inTransit", "isFragile"])),
        "{counterexamples:?}"
    );
}

#[test]
fn a_field_the_model_does_not_have_is_rejected() {
    let scan = rust_project("doc-1", &[("parcel.rs", PARCEL_RS)]);
    let error = verify(
        &scan,
        &constraint("Parcel", Op::ExactlyOne, &["in_transit", "isFragile"]),
    )
    .expect_err("isFragile is the Swift spelling, not a Rust field");

    assert_eq!(
        error,
        VerifyError::Group(GroupError::UnknownField {
            model: "Parcel".to_owned(),
            field: "isFragile".to_owned(),
        })
    );
}

#[test]
fn a_model_without_a_candidate_is_rejected() {
    let scan = rust_project("doc-6", &[("parcel.rs", PARCEL_STATUS_RS)]);
    let error = verify(&scan, &constraint("Parcel", Op::ExactlyOne, &["a", "b"]))
        .expect_err("a model without Boolean fields has no candidate");

    assert_eq!(
        error,
        VerifyError::UnknownModel {
            model: "Parcel".to_owned()
        }
    );
}

/// A scan of a fresh project holding the given files, unique to the calling test.
fn rust_project(test: &str, files: &[(&str, &str)]) -> ScanDocument {
    let dir = std::env::temp_dir().join(format!("tdr-{}-{test}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("stale test directory is removable");
    }
    std::fs::create_dir_all(&dir).expect("test directory is creatable");
    for (name, source) in files {
        std::fs::write(dir.join(name), source).expect("source file is writable");
    }
    let document = ScanDocument::new(&scan(&dir).expect("project scans"));
    std::fs::remove_dir_all(&dir).expect("test directory is removable");
    document
}

/// A Rust struct `Flags` with `count` Boolean fields `f0`, `f1`, ...
fn flags(count: usize) -> String {
    let fields: Vec<String> = (0..count).map(|i| format!("f{i}: bool")).collect();
    format!("struct Flags {{ {} }}", fields.join(", "))
}

fn field_names(count: usize) -> Vec<String> {
    (0..count).map(|i| format!("f{i}")).collect()
}

#[test]
fn groups_up_to_the_enumeration_limit_are_verified_exhaustively() {
    let scan = rust_project("limit-ok", &[("flags.rs", &flags(10))]);
    let names = field_names(10);
    let fields: Vec<&str> = names.iter().map(String::as_str).collect();
    let result = verify(&scan, &constraint("Flags", Op::ExactlyOne, &fields)).expect("verifies");

    let (total, invalid, witnesses) = result.outcome.as_verified().expect("verified");
    assert_eq!(
        (total, invalid, witnesses.len()),
        (1024, 1024 - 10, 1024 - 10)
    );
}

#[test]
fn larger_groups_are_reported_unknown_instead_of_enumerated() {
    let scan = rust_project("limit-exceeded", &[("flags.rs", &flags(11))]);
    let names = field_names(11);
    let fields: Vec<&str> = names.iter().map(String::as_str).collect();
    let result = verify(&scan, &constraint("Flags", Op::ExactlyOne, &fields)).expect("verifies");

    assert_eq!(result.outcome.as_verified(), None);
    let Outcome::Unknown { reason } = result.outcome else {
        panic!("expected unknown, got {:?}", result.outcome);
    };
    assert!(reason.contains("11") && reason.contains("10"), "{reason}");
}

#[test]
fn an_empty_group_is_rejected() {
    let scan = rust_project("doc-2", &[("parcel.rs", PARCEL_RS)]);
    let error = verify(&scan, &constraint("Parcel", Op::ExactlyOne, &[])).expect_err("empty");
    assert_eq!(
        error,
        VerifyError::Group(GroupError::EmptyGroup {
            model: "Parcel".to_owned()
        })
    );
}

#[test]
fn a_field_named_twice_is_rejected() {
    let scan = rust_project("doc-3", &[("parcel.rs", PARCEL_RS)]);
    let error = verify(
        &scan,
        &constraint("Parcel", Op::ExactlyOne, &["in_transit", "in_transit"]),
    )
    .expect_err("duplicate");
    assert_eq!(
        error,
        VerifyError::Group(GroupError::DuplicateField {
            model: "Parcel".to_owned(),
            field: "in_transit".to_owned(),
        })
    );
}

#[test]
fn a_model_name_shared_by_two_candidates_is_rejected_as_ambiguous() {
    let source = "struct Parcel { a: bool, b: bool }";
    let scan = rust_project("ambiguous", &[("one.rs", source), ("two.rs", source)]);
    let error = verify(&scan, &constraint("Parcel", Op::ExactlyOne, &["a", "b"]))
        .expect_err("two files declare Parcel");
    assert_eq!(
        error,
        VerifyError::AmbiguousModel {
            model: "Parcel".to_owned()
        }
    );
}

#[test]
fn verify_errors_name_the_model_and_a_group_error_displays_as_itself() {
    let group = GroupError::UnknownField {
        model: "Parcel".to_owned(),
        field: "isFragile".to_owned(),
    };
    assert_eq!(
        VerifyError::Group(group.clone()).to_string(),
        group.to_string()
    );
    assert!(group.to_string().contains("isFragile"));
    for error in [
        VerifyError::UnknownModel {
            model: "Parcel".to_owned(),
        },
        VerifyError::AmbiguousModel {
            model: "Parcel".to_owned(),
        },
    ] {
        assert!(error.to_string().contains("Parcel"), "{error}");
    }
}
