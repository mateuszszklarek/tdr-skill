//! Source locations and candidate identity: stable for identical input, distinct for
//! distinct models.

use std::fs;
use std::path::PathBuf;

use tdr_core::{Span, scan};

/// A fresh directory holding `file` with `source`, unique to the calling test.
fn project(test: &str, file: &str, source: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tdr-spans-{}-{test}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    fs::create_dir_all(dir.join("src")).expect("test directory is creatable");
    fs::write(dir.join(file), source).expect("source file is writable");
    dir
}

#[test]
fn locates_the_model_and_each_flag_in_the_source() {
    let dir = project(
        "locations",
        "src/parcel.rs",
        "/// A parcel in a shipment.\npub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n}\n",
    );
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("removable");
    let candidate = &report.candidates[0];

    // src/parcel.rs: line 1 is a doc comment, the struct spans lines 2-5.
    assert_eq!(
        candidate.span,
        Span {
            path: "src/parcel.rs".to_owned(),
            start_byte: 28,
            end_byte: 101,
            start_line: 2,
            start_column: 1,
            end_line: 5,
            end_column: 2,
        }
    );
    let flags: Vec<(&str, usize, usize)> = candidate
        .boolean_fields
        .iter()
        .map(|field| {
            (
                field.name.as_str(),
                field.span.start_line,
                field.span.start_column,
            )
        })
        .collect();
    // A field span covers the whole declaration, from `pub`.
    assert_eq!(flags, [("in_transit", 3, 5), ("is_fragile", 4, 5)]);
}

#[test]
fn counts_columns_in_unicode_scalar_values() {
    let dir = std::env::temp_dir().join(format!("tdr-{}-columns", std::process::id()));
    fs::create_dir_all(&dir).expect("test directory is creatable");
    fs::write(
        dir.join("Café.swift"),
        "struct Café { let ä: Bool; let ö: Bool }\n",
    )
    .expect("source file is writable");
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");

    let columns: Vec<(usize, usize)> = report.candidates[0]
        .boolean_fields
        .iter()
        .map(|field| (field.span.start_column, field.span.start_byte))
        .collect();
    // Two-byte `é` and `ä` precede `let ö`: column 28, but 0-based byte offset 29.
    assert_eq!(columns, [(15, 15), (28, 29)]);
}

#[test]
fn candidate_ids_are_stable_across_scans_and_distinct_per_model() {
    let fixture = project(
        "ids",
        "Parcel.swift",
        "struct Parcel { let inTransit: Bool; let isFragile: Bool }\n\nenum Archive {\n    struct Parcel { let inTransit: Bool; let isFragile: Bool }\n}\n",
    );
    let ids = |report: tdr_core::ScanReport| -> Vec<String> {
        report
            .candidates
            .into_iter()
            .map(|c| c.candidate_id)
            .collect()
    };
    let first = ids(scan(&fixture).expect("fixture scans"));
    let second = ids(scan(&fixture).expect("fixture scans"));
    fs::remove_dir_all(&fixture).expect("removable");

    assert_eq!(first, second);
    assert_eq!(first.len(), 2);
    assert_ne!(first[0], first[1]);
    assert!(
        first.iter().all(|id| id.starts_with("TDR001-")),
        "{first:?}"
    );
}
