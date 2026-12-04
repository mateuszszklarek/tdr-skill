//! The scan document names the exact parsers that produced it.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use tdr_core::document::ScanDocument;
use tdr_core::scan;

/// The version `Cargo.lock` pins for `package`.
fn locked_version(package: &str) -> String {
    let lock = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"))
        .expect("Cargo.lock is readable");
    let header = format!("name = \"{package}\"\nversion = \"");
    let start = lock.find(&header).expect("package is locked") + header.len();
    lock[start..]
        .split('"')
        .next()
        .expect("version is quoted")
        .to_owned()
}

#[test]
fn names_every_parser_at_its_locked_version() {
    let report =
        scan(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path()).expect("sources scan");
    let document = ScanDocument::new(&report);

    let parsers: Vec<(String, String)> = document
        .parsers
        .into_iter()
        .map(|parser| (parser.name, parser.version))
        .collect();
    let expected: Vec<(String, String)> = [
        "tree-sitter",
        "tree-sitter-kotlin-ng",
        "tree-sitter-rust",
        "tree-sitter-swift",
    ]
    .into_iter()
    .map(|name| (name.to_owned(), locked_version(name)))
    .collect();
    assert_eq!(parsers, expected);
}

/// A Kotlin class with two Boolean properties.
const PARCEL_KT: &str = "class Parcel(val inTransit: Boolean, val isFragile: Boolean)\n";

/// The scan document of a one-file project holding `source`, unique to the calling test.
fn document(test: &str, file: &str, source: &str) -> ScanDocument {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("tdr-document-{}-{test}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    fs::create_dir_all(&dir).expect("creatable");
    fs::write(dir.join(file), source).expect("writable");
    let document = ScanDocument::new(&scan(&dir).expect("project scans"));
    fs::remove_dir_all(&dir).expect("removable");
    document
}

#[test]
fn the_scan_id_is_the_sha256_of_the_document_without_it() {
    let document = document("scan-id", "Parcel.kt", PARCEL_KT);

    let mut body = document.clone();
    body.scan_id = String::new();
    let digest = Sha256::digest(body.to_json().as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(document.scan_id, format!("sha256:{hex}"));
}

#[test]
fn different_inputs_have_different_scan_ids() {
    let one = document("ids-one", "Parcel.kt", PARCEL_KT).scan_id;
    let other = document(
        "ids-other",
        "Parcel.kt",
        "class Parcel(val inTransit: Boolean, val isFragile: Boolean, val isInsured: Boolean)\n",
    )
    .scan_id;
    assert_ne!(one, other);
}

#[test]
fn a_candidate_says_its_verdict_depends_on_the_domain_contract() {
    let document = document("reason", "Parcel.kt", PARCEL_KT);
    let reason = &document.candidates[0].reason;
    assert!(reason.contains("Boolean"), "{reason}");
    assert!(reason.contains("domain contract"), "{reason}");
}

#[test]
fn the_json_form_round_trips_to_the_same_document() {
    let document = document(
        "round-trip",
        "parcel.rs",
        "pub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n    pub weight: u32,\n}\n",
    );
    let parsed: ScanDocument = serde_json::from_str(&document.to_json()).expect("JSON parses");
    assert_eq!(parsed, document);
}

#[test]
fn a_scan_from_another_schema_major_version_is_rejected() {
    let document = document("schema", "Parcel.kt", PARCEL_KT);
    let json = document.to_json().replacen(
        "\"schema_version\": \"0.1\"",
        "\"schema_version\": \"1.0\"",
        1,
    );

    assert_eq!(
        ScanDocument::from_json(&json),
        Err(tdr_core::document::DocumentError::IncompatibleSchema {
            found: "1.0".to_owned()
        })
    );
}

#[test]
fn an_unmodified_scan_reads_back_unchanged() {
    let document = document(
        "unchanged",
        "Parcel.swift",
        "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n}\n",
    );
    assert_eq!(ScanDocument::from_json(&document.to_json()), Ok(document));
}

#[test]
fn text_that_is_not_a_scan_document_is_malformed_and_says_so() {
    use tdr_core::document::DocumentError;
    for text in ["not json", r#"{"schema_version": "0.1"}"#] {
        let error = ScanDocument::from_json(text).expect_err("not a scan");
        assert!(
            matches!(error, DocumentError::Malformed(_)),
            "{text}: {error:?}"
        );
        assert!(
            error.to_string().starts_with("not a scan document: "),
            "{error}"
        );
    }
    let incompatible = DocumentError::IncompatibleSchema {
        found: "1.0".to_owned(),
    };
    assert_eq!(
        incompatible.to_string(),
        "scan schema 1.0 is incompatible with this tool's schema 0.1"
    );
}
