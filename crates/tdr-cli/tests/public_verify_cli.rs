//! Acceptance tests for `tdr verify --constraint`, run against the compiled binary.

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

const PARCEL_SWIFT: &str = "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n}\n";
const PARCEL_RS: &str =
    "pub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n}\n";
const PARCEL_KT: &str = "data class Parcel(val inTransit: Boolean, val isFragile: Boolean)\n";
const PARCEL_MIXED_SWIFT: &str = "struct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n    let isInsured: Bool\n    let isExpress: Bool\n}\n";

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
    let dir = std::env::temp_dir().join(format!("tdr-verify-{}-{test}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    fs::create_dir_all(&dir).expect("directory is creatable");
    dir
}

/// Scans `source` into `dir/scan.json` and returns its path.
fn scan_into(dir: &Path, source: &Path) -> PathBuf {
    let scan = dir.join("scan.json");
    let output = tdr(&[
        "scan",
        path(source),
        "--format",
        "json",
        "--output",
        path(&scan),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    scan
}

fn write_json(file: &Path, value: &Value) {
    fs::write(file, serde_json::to_vec_pretty(value).expect("serializes")).expect("writable");
}

#[test]
fn verify_reports_the_structural_counterexamples_of_a_constraint() {
    let dir = workdir("counterexamples");
    let scan = scan_into(&dir, &project_in(&dir, "Parcel.swift", PARCEL_SWIFT));
    let constraint = dir.join("constraint.json");
    write_json(
        &constraint,
        &json!({"model_ref": "Parcel", "expr": {"op": "exactly_one", "fields": ["inTransit", "isFragile"]}}),
    );

    let output = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
        "--format",
        "json",
    ]);
    let scanned: Value =
        serde_json::from_slice(&fs::read(&scan).expect("scan exists")).expect("scan is JSON");
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let verification: Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(verification["schema_version"], "0.1");
    assert_eq!(verification["scan_id"], scanned["scan_id"]);
    let result = &verification["results"][0];
    assert_eq!(
        result["candidate_id"],
        scanned["candidates"][0]["candidate_id"]
    );
    assert_eq!(result["model_ref"], "Parcel");
    assert_eq!(result["status"], "verified");
    assert_eq!(result["total_combinations"], 4);
    assert_eq!(result["invalid_combinations"], 2);
    assert_eq!(
        result["counterexamples"],
        json!([{"inTransit": false, "isFragile": false}, {"inTransit": true, "isFragile": true}])
    );
    assert!(
        result["assumptions"]
            .as_array()
            .is_some_and(|list| !list.is_empty()),
        "{result}"
    );
}

#[test]
fn a_scan_edited_after_it_was_written_is_rejected() {
    let dir = workdir("tampered");
    let scan = scan_into(&dir, &project_in(&dir, "Parcel.swift", PARCEL_SWIFT));
    let mut document: Value =
        serde_json::from_slice(&fs::read(&scan).expect("scan exists")).expect("scan is JSON");
    document["candidates"][0]["facts"]["boolean_fields"][1]["name"] = json!("isSealed");
    write_json(&scan, &document);
    let constraint = dir.join("constraint.json");
    write_json(
        &constraint,
        &json!({"model_ref": "Parcel", "expr": {"op": "exactly_one", "fields": ["inTransit", "isSealed"]}}),
    );

    let output = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
    ]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("scan_id"), "{stderr}");
}

#[test]
fn a_constraint_naming_an_unknown_field_exits_2_and_names_it() {
    let dir = workdir("unknown-field");
    let scan = scan_into(&dir, &project_in(&dir, "parcel.rs", PARCEL_RS));
    let constraint = dir.join("constraint.json");
    write_json(
        &constraint,
        &json!({"model_ref": "Parcel", "expr": {"op": "exactly_one", "fields": ["in_transit", "isFragile"]}}),
    );

    let output = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
    ]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.matches("isFragile").count(),
        1,
        "named once: {stderr}"
    );
}

#[test]
fn an_unknown_result_exits_0_by_default_and_3_with_strict() {
    let dir = workdir("unknown");
    let project = dir.join("project");
    fs::create_dir_all(&project).expect("project directory is creatable");
    let fields: Vec<String> = (0..11).map(|i| format!("f{i}")).collect();
    let declarations: Vec<String> = fields.iter().map(|f| format!("{f}: bool")).collect();
    fs::write(
        project.join("flags.rs"),
        format!("struct Flags {{ {} }}", declarations.join(", ")),
    )
    .expect("source is writable");
    let scan = scan_into(&dir, &project);
    let constraint = dir.join("constraint.json");
    write_json(
        &constraint,
        &json!({"model_ref": "Flags", "expr": {"op": "at_most_one", "fields": fields}}),
    );

    let lenient = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
    ]);
    let strict = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
        "--strict",
    ]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(lenient.status.code(), Some(0), "{lenient:?}");
    assert_eq!(strict.status.code(), Some(3), "{strict:?}");
    let verification: Value = serde_json::from_slice(&strict.stdout).expect("stdout is JSON");
    let result = &verification["results"][0];
    assert_eq!(result["status"], "unknown");
    assert!(
        result["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("11")),
        "{result}"
    );
    assert!(result.get("counterexamples").is_none(), "{result}");
}

#[test]
fn a_constraint_with_an_unknown_key_is_rejected_rather_than_half_read() {
    let dir = workdir("unknown-key");
    let scan = scan_into(&dir, &project_in(&dir, "parcel.rs", PARCEL_RS));
    let constraint = dir.join("constraint.json");
    write_json(
        &constraint,
        &json!({"model_ref": "Parcel",
                "expr": {"op": "exactly_one", "fields": ["in_transit", "is_fragile"], "negate": true}}),
    );

    let output = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
    ]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("negate"), "{stderr}");
}

#[test]
fn a_decided_constraint_exits_0_even_with_strict() {
    let dir = workdir("strict-verified");
    let scan = scan_into(&dir, &project_in(&dir, "Parcel.kt", PARCEL_KT));
    let constraint = dir.join("constraint.json");
    write_json(
        &constraint,
        &json!({"model_ref": "Parcel", "expr": {"op": "exactly_one", "fields": ["inTransit", "isFragile"]}}),
    );

    let output = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
        "--strict",
    ]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Writes a review of `scan` to `dir/review.json` with one confirmed decision per
/// candidate, each constraining `fields` with `exactly_one`.
fn review_into(dir: &Path, scan: &Path, fields: &[&str]) -> PathBuf {
    let scanned: Value =
        serde_json::from_slice(&fs::read(scan).expect("scan exists")).expect("scan is JSON");
    let decisions: Vec<Value> = scanned["candidates"]
        .as_array()
        .expect("candidates is a list")
        .iter()
        .map(|candidate| {
            json!({
                "candidate_id": candidate["candidate_id"], "verdict": "confirmed",
                "classification": "structural_weakness", "impact": "defect",
                "rationale": "a parcel is in transit or fragile, never both",
                "evidence": [{"kind": "domain_contract", "span": {
                    "path": "domain.md", "start_byte": 0, "end_byte": 10,
                    "start_line": 1, "start_column": 1, "end_line": 1, "end_column": 11}}],
                "constraint": {"model_ref": candidate["model"],
                               "expr": {"op": "exactly_one", "fields": fields}}
            })
        })
        .collect();
    let review = dir.join("review.json");
    write_json(
        &review,
        &json!({"schema_version": "0.1", "scan_id": scanned["scan_id"],
                "decisions": decisions, "agent_findings": []}),
    );
    review
}

#[test]
fn verify_review_reports_each_decision_constraint_with_its_candidate() {
    let dir = workdir("review");
    let scan = scan_into(&dir, &project_in(&dir, "Parcel.swift", PARCEL_MIXED_SWIFT));
    let review = review_into(&dir, &scan, &["inTransit", "isFragile"]);

    let output = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--review",
        path(&review),
        "--strict",
    ]);
    let scanned: Value =
        serde_json::from_slice(&fs::read(&scan).expect("scan exists")).expect("scan is JSON");
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let verification: Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    let result = &verification["results"][0];
    assert_eq!(
        result["candidate_id"],
        scanned["candidates"][0]["candidate_id"]
    );
    assert_eq!(result["total_combinations"], 4);
    assert_eq!(result["invalid_combinations"], 2);
}

#[test]
fn verify_refuses_a_review_that_does_not_validate() {
    let dir = workdir("invalid-review");
    let scan = scan_into(&dir, &project_in(&dir, "parcel.rs", PARCEL_RS));
    let review = review_into(&dir, &scan, &["in_transit", "isFragile"]);

    let output = tdr(&["verify", "--scan", path(&scan), "--review", path(&review)]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("tdr validate"), "{stderr}");
}

#[test]
fn verify_takes_exactly_one_of_a_review_and_a_constraint() {
    let dir = workdir("one-input");
    let scan = scan_into(&dir, &project_in(&dir, "parcel.rs", PARCEL_RS));
    let review = review_into(&dir, &scan, &["in_transit", "is_fragile"]);

    let neither = tdr(&["verify", "--scan", path(&scan)]);
    let both = tdr(&[
        "verify",
        "--scan",
        path(&scan),
        "--review",
        path(&review),
        "--constraint",
        path(&review),
    ]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert_eq!(neither.status.code(), Some(2), "{neither:?}");
    assert_eq!(both.status.code(), Some(2), "{both:?}");
}

#[test]
fn unreadable_inputs_and_an_unwritable_output_exit_2_naming_the_file() {
    let dir = workdir("io-diagnostics");
    let scan = scan_into(&dir, &project_in(&dir, "parcel.rs", PARCEL_RS));
    let not_json = dir.join("not-json.txt");
    fs::write(&not_json, "not JSON").expect("writable");
    let missing = dir.join("missing.json");
    let stderr = |args: &[&str]| {
        let output = tdr(args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    };

    let no_scan = stderr(&[
        "verify",
        "--scan",
        path(&missing),
        "--review",
        path(&not_json),
    ]);
    let bad_review = stderr(&["verify", "--scan", path(&scan), "--review", path(&not_json)]);
    let bad_constraint = stderr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&not_json),
    ]);
    let constraint = dir.join("constraint.json");
    write_json(
        &constraint,
        &json!({"model_ref": "Parcel", "expr": {"op": "exactly_one", "fields": ["in_transit", "is_fragile"]}}),
    );
    let unwritable = dir.join("no-such-dir/verification.json");
    let no_output = stderr(&[
        "verify",
        "--scan",
        path(&scan),
        "--constraint",
        path(&constraint),
        "--output",
        path(&unwritable),
    ]);
    fs::remove_dir_all(&dir).expect("directory is removable");

    assert!(
        no_scan.starts_with(&format!("tdr: cannot read {}", missing.display())),
        "{no_scan}"
    );
    assert!(
        bad_review.starts_with(&format!(
            "tdr: {}: not a review document",
            not_json.display()
        )),
        "{bad_review}"
    );
    assert!(
        bad_constraint.starts_with(&format!(
            "tdr: {}: not a constraint document",
            not_json.display()
        )),
        "{bad_constraint}"
    );
    assert!(
        no_output.starts_with(&format!("tdr: cannot write {}", unwritable.display())),
        "{no_output}"
    );
}
