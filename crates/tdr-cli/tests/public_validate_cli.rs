//! Acceptance tests for `tdr validate`, run against the compiled binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

/// Writes `source` as `file` in `dir/project` and returns that project directory.
fn project_in(dir: &Path, file: &str, source: &str) -> PathBuf {
    let project = dir.join("project");
    fs::create_dir_all(&project).expect("creatable");
    fs::write(project.join(file), source).expect("writable");
    project
}

fn tdr(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tdr"))
        .args(args)
        .output()
        .expect("tdr runs")
}

fn path(path: &Path) -> &str {
    path.to_str().expect("test paths are UTF-8")
}

/// A fresh working directory for one test's artifacts.
fn workdir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tdr-validate-{}-{test}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    fs::create_dir_all(&dir).expect("directory is creatable");
    dir
}

/// Scans `source` into `dir/scan.json`; returns its path and parsed content.
fn scan_into(dir: &Path, source: &Path) -> (PathBuf, Value) {
    let scan = dir.join("scan.json");
    let output = tdr(&["scan", path(source), "--output", path(&scan)]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let document = serde_json::from_slice(&fs::read(&scan).expect("scan exists")).expect("JSON");
    (scan, document)
}

fn write_json(file: &Path, value: &Value) {
    fs::write(file, serde_json::to_vec_pretty(value).expect("serializes")).expect("writable");
}

fn dismissed(candidate_id: &Value) -> Value {
    json!({
        "candidate_id": candidate_id,
        "verdict": "dismissed",
        "rationale": "the flags are documented as independent",
        "evidence": [{"kind": "domain_contract", "span": {
            "path": "domain.md", "start_byte": 0, "end_byte": 10,
            "start_line": 1, "start_column": 1, "end_line": 1, "end_column": 11}}]
    })
}

/// Writes a review of `scan` with `decisions` to `dir/review.json` and returns its path.
fn review_into(dir: &Path, scan: &Value, decisions: &[Value]) -> PathBuf {
    let review = dir.join("review.json");
    write_json(
        &review,
        &json!({"schema_version": "0.1", "scan_id": scan["scan_id"],
                "decisions": decisions, "agent_findings": []}),
    );
    review
}

fn validate(scan: &Path, review: &Path, extra: &[&str]) -> Output {
    let mut args = vec!["validate", "--scan", path(scan), "--review", path(review)];
    args.extend_from_slice(extra);
    tdr(&args)
}

fn issue_codes(validation: &Value) -> Vec<String> {
    validation["issues"]
        .as_array()
        .expect("issues is a list")
        .iter()
        .map(|issue| issue["code"].as_str().expect("code is a string").to_owned())
        .collect()
}

#[test]
fn a_complete_well_formed_review_validates_with_exit_0() {
    let dir = workdir("valid");
    let (scan, document) = scan_into(
        &dir,
        &project_in(
            &dir,
            "Parcel.swift",
            "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n}\n",
        ),
    );
    let review = review_into(
        &dir,
        &document,
        &[dismissed(&document["candidates"][0]["candidate_id"])],
    );

    let output = validate(&scan, &review, &["--format", "json", "--strict"]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let validation: Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(validation["valid"], true);
    assert_eq!(validation["coverage"]["candidates"], 1);
    assert_eq!(validation["coverage"]["decided"], 1);
    assert_eq!(validation["issues"], json!([]));
}

#[test]
fn a_missing_decision_is_reported_and_exits_3_only_with_strict() {
    let dir = workdir("missing");
    let (scan, document) = scan_into(
        &dir,
        &project_in(
            &dir,
            "Parcel.kt",
            "data class Parcel(val inTransit: Boolean, val isFragile: Boolean)\n",
        ),
    );
    let review = review_into(&dir, &document, &[]);

    let lenient = validate(&scan, &review, &[]);
    let strict = validate(&scan, &review, &["--strict"]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(lenient.status.code(), Some(0), "{lenient:?}");
    assert_eq!(strict.status.code(), Some(3), "{strict:?}");
    let validation: Value = serde_json::from_slice(&strict.stdout).expect("stdout is JSON");
    assert_eq!(validation["valid"], false);
    assert_eq!(issue_codes(&validation), ["missing_decision"]);
}

#[test]
fn an_unknown_candidate_exits_2_and_still_reports_every_issue() {
    let dir = workdir("unknown");
    let (scan, document) = scan_into(
        &dir,
        &project_in(
            &dir,
            "parcel.rs",
            "pub struct Parcel { in_transit: bool, is_fragile: bool }\n",
        ),
    );
    let review = review_into(
        &dir,
        &document,
        &[dismissed(&json!("TDR001-ffffffffffffffff"))],
    );
    let validation_file = dir.join("validation.json");

    let output = validate(&scan, &review, &["--output", path(&validation_file)]);
    let validation: Value =
        serde_json::from_slice(&fs::read(&validation_file).expect("validation is written"))
            .expect("validation is JSON");
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        issue_codes(&validation),
        ["unknown_candidate", "missing_decision"]
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("invalid"), "{stderr}");
}

#[test]
fn a_review_with_an_unknown_key_is_rejected_and_names_it() {
    let dir = workdir("unknown-key");
    let (scan, document) = scan_into(
        &dir,
        &project_in(
            &dir,
            "parcel.rs",
            "pub struct Parcel { in_transit: bool, is_fragile: bool }\n",
        ),
    );
    let mut decision = dismissed(&document["candidates"][0]["candidate_id"]);
    decision["severity"] = json!("high");
    let review = review_into(&dir, &document, &[decision]);

    let output = validate(&scan, &review, &[]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("severity"), "{stderr}");
}
