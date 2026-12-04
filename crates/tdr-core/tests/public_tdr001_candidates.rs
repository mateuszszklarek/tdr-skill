//! TDR001 candidate discovery through the public scan API, on inline sources.

use std::fs;
use std::path::PathBuf;

use tdr_core::{RuleId, scan};

/// A fresh directory holding `files`, unique to the calling test.
fn project(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tdr-candidates-{}-{test}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    fs::create_dir_all(&dir).expect("creatable");
    for (file, source) in files {
        fs::write(dir.join(file), source).expect("writable");
    }
    dir
}

/// The models and Boolean field names of every TDR001 candidate for `files`.
fn candidates(test: &str, files: &[(&str, &str)]) -> Vec<(String, Vec<String>)> {
    let dir = project(test, files);
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("removable");
    report
        .candidates
        .iter()
        .filter(|candidate| candidate.rule_id == RuleId::Tdr001)
        .map(|candidate| {
            let names = candidate
                .boolean_fields
                .iter()
                .map(|field| field.name.clone());
            (candidate.model.clone(), names.collect())
        })
        .collect()
}

fn one(model: &str, fields: &[&str]) -> Vec<(String, Vec<String>)> {
    vec![(
        model.to_owned(),
        fields.iter().map(|&field| field.to_owned()).collect(),
    )]
}

#[test]
fn flags_a_rust_struct_with_two_boolean_fields_for_review() {
    let source = "/// A parcel.\npub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n    pub weight: u32,\n}\n";
    assert_eq!(
        candidates("rust", &[("parcel.rs", source)]),
        one("Parcel", &["in_transit", "is_fragile"])
    );
}

#[test]
fn flags_a_swift_struct_with_two_boolean_fields_for_review() {
    let source = "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n    let weight: Int\n}\n";
    assert_eq!(
        candidates("swift", &[("Parcel.swift", source)]),
        one("Parcel", &["inTransit", "isFragile"])
    );
}

#[test]
fn flags_a_kotlin_class_with_two_boolean_properties_for_review() {
    let source =
        "data class Parcel(val inTransit: Boolean, val isFragile: Boolean, val weight: Int)\n";
    assert_eq!(
        candidates("kotlin", &[("Parcel.kt", source)]),
        one("Parcel", &["inTransit", "isFragile"])
    );
}

#[test]
fn qualifies_nested_models_by_their_enclosing_scopes() {
    let swift = "struct Parcel { let inTransit: Bool; let isFragile: Bool }\nenum Archive {\n    struct Parcel { let inTransit: Bool; let isFragile: Bool }\n}\n";
    let kotlin = "class Parcel(val inTransit: Boolean, val isFragile: Boolean)\nobject Archive {\n    class Parcel(val inTransit: Boolean, val isFragile: Boolean)\n}\n";
    let rust = "pub struct Parcel { in_transit: bool, is_fragile: bool }\nmod archive {\n    pub struct Parcel { in_transit: bool, is_fragile: bool }\n}\n";
    for (file, source, nested) in [
        ("Parcel.swift", swift, "Archive.Parcel"),
        ("Parcel.kt", kotlin, "Archive.Parcel"),
        ("parcel.rs", rust, "archive::Parcel"),
    ] {
        let mut models: Vec<String> = candidates(file, &[(file, source)])
            .into_iter()
            .map(|(model, _)| model)
            .collect();
        models.sort();
        let mut expected = ["Parcel", nested];
        expected.sort_unstable();
        assert_eq!(models, expected, "{file}");
    }
}

#[test]
fn declarations_without_a_body_have_no_fields_and_no_candidate() {
    let dir = std::env::temp_dir().join(format!("tdr-bodyless-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    std::fs::create_dir_all(&dir).expect("creatable");
    std::fs::write(
        dir.join("marker.rs"),
        "pub struct Marker;\npub struct Pair(bool, bool);\n",
    )
    .expect("writable");
    std::fs::write(dir.join("Marker.kt"), "class Marker\n").expect("writable");

    let report = tdr_core::scan(&dir).expect("scans");
    std::fs::remove_dir_all(&dir).expect("removable");

    assert!(
        report
            .files
            .iter()
            .all(|file| file.status == tdr_core::FileStatus::Parsed),
        "{:?}",
        report.files
    );
    assert!(report.candidates.is_empty(), "{:?}", report.candidates);
}

#[test]
fn a_property_initialized_with_a_boolean_literal_is_a_boolean_field() {
    let dir = std::env::temp_dir().join(format!("tdr-inferred-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    std::fs::create_dir_all(&dir).expect("creatable");
    std::fs::write(
        dir.join("Parcel.swift"),
        "struct Parcel {\n    let inTransit = true\n    var isSealed = !true\n    let count = 0\n    \
         let isReturned = isDefault()\n    let isInsured = defaultFlag\n    var isDelivered: Bool\n    var isFragile = false\n}\n",
    )
    .expect("writable");
    std::fs::write(
        dir.join("Shipment.kt"),
        "class Shipment {\n    val inTransit = true\n    var isSealed = !true\n    val count = 0\n    \
         val isReturned = isDefault()\n    val isInsured = defaultFlag\n    val isReady by lazy { true }\n    \
         var isDelivered: Boolean = false\n    var isFragile = false\n}\n",
    )
    .expect("writable");

    let report = scan(&dir).expect("scans");
    std::fs::remove_dir_all(&dir).expect("removable");

    let fields: Vec<(String, Vec<String>)> = report
        .candidates
        .iter()
        .map(|candidate| {
            let names = candidate
                .boolean_fields
                .iter()
                .map(|field| field.name.clone())
                .collect();
            (candidate.model.clone(), names)
        })
        .collect();
    let expected = |model: &str| {
        (
            model.to_owned(),
            vec![
                "inTransit".to_owned(),
                "isDelivered".to_owned(),
                "isFragile".to_owned(),
            ],
        )
    };
    assert_eq!(fields, [expected("Parcel"), expected("Shipment")]);
}
