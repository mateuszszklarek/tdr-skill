//! Acceptance tests for `tdr scan`, run against the compiled binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// A fresh directory holding `files`, unique to the calling test.
fn project(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tdr-scan-cli-{}-{test}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    for (file, source) in files {
        let file = dir.join(file);
        fs::create_dir_all(file.parent().expect("a parent")).expect("creatable");
        fs::write(file, source).expect("writable");
    }
    dir
}

const PARCEL_SWIFT: &str =
    "/// A parcel.\nstruct Parcel {\n    let inTransit: Bool\n    let isFragile: Bool\n}\n";
const PARCEL_RS: &str =
    "pub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n}\n";

fn tdr(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tdr"))
        .args(args)
        .output()
        .expect("tdr runs")
}

fn path(path: &Path) -> &str {
    path.to_str().expect("test paths are UTF-8")
}

#[test]
fn scan_prints_a_json_report_with_the_candidate_and_full_coverage() {
    let fixture = project("report", &[("Parcel.swift", PARCEL_SWIFT)]);
    let output = tdr(&["scan", path(&fixture), "--format", "json"]);
    fs::remove_dir_all(&fixture).expect("removable");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(report["schema_version"], "0.1");
    assert_eq!(report["tool"]["name"], "tdr");
    assert!(
        report["scan_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("sha256:")),
        "{}",
        report["scan_id"]
    );
    assert_eq!(report["completeness"], "complete");
    assert_eq!(report["rules"][0]["rule_id"], "TDR001");
    assert_eq!(report["rules"][0]["status"], "executed");
    assert_eq!(report["files"][0]["path"], "Parcel.swift");
    assert_eq!(report["files"][0]["status"], "parsed");

    let candidates = report["candidates"]
        .as_array()
        .expect("candidates is an array");
    assert_eq!(candidates.len(), 1);
    let candidate = &candidates[0];
    assert_eq!(candidate["rule_id"], "TDR001");
    assert_eq!(
        candidate["goal_ids"],
        serde_json::json!(["G02", "G05", "G07"])
    );
    assert_eq!(candidate["language"], "swift");
    assert_eq!(candidate["model"], "Parcel");
    assert_eq!(candidate["span"]["path"], "Parcel.swift");
    assert_eq!(candidate["domain_constraint_status"], "unknown");
    let fields: Vec<&str> = candidate["facts"]["boolean_fields"]
        .as_array()
        .expect("boolean_fields is an array")
        .iter()
        .map(|field| field["name"].as_str().expect("field name is a string"))
        .collect();
    assert_eq!(fields, ["inTransit", "isFragile"]);
}

#[test]
fn repeated_scans_print_identical_bytes() {
    let fixture = project(
        "repeat",
        &[
            ("swift/Parcel.swift", PARCEL_SWIFT),
            ("rust/src/parcel.rs", PARCEL_RS),
            (
                "kotlin/Parcel.kt",
                "data class Parcel(val inTransit: Boolean, val isFragile: Boolean, val weight: Int)\n",
            ),
        ],
    );
    let first = tdr(&["scan", path(&fixture), "--format", "json"]);
    let second = tdr(&["scan", path(&fixture), "--format", "json"]);
    fs::remove_dir_all(&fixture).expect("removable");

    assert_eq!(first.status.code(), Some(0));
    assert!(!first.stdout.is_empty());
    assert_eq!(first.stdout, second.stdout);
}

#[test]
fn an_unreadable_input_exits_2_with_a_diagnostic_on_stderr() {
    let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/no-such-file.rs");
    let output = tdr(&["scan", path(&missing), "--format", "json"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no-such-file.rs"), "{stderr}");
}

#[test]
fn incomplete_coverage_exits_0_by_default_and_3_with_strict() {
    let fixture = project(
        "strict",
        &[("Models.kts", "class Parcel(val inTransit: Boolean)\n")],
    );

    let lenient = tdr(&["scan", path(&fixture), "--format", "json"]);
    let strict = tdr(&["scan", path(&fixture), "--format", "json", "--strict"]);
    fs::remove_dir_all(&fixture).expect("removable");

    assert_eq!(lenient.status.code(), Some(0));
    assert_eq!(strict.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&strict.stdout).expect("stdout is JSON");
    assert_eq!(report["completeness"], "incomplete");
    assert_eq!(report["files"][0]["status"], "unsupported");
}

#[test]
fn output_writes_the_report_to_a_file_instead_of_stdout() {
    let fixture = project("output-input", &[("src/parcel.rs", PARCEL_RS)]);
    let out_dir = std::env::temp_dir().join(format!("tdr-cli-{}-output", std::process::id()));
    fs::create_dir_all(&out_dir).expect("output directory is creatable");
    let out_file = out_dir.join("scan.json");

    let output = tdr(&[
        "scan",
        path(&fixture),
        "--format",
        "json",
        "--output",
        path(&out_file),
    ]);
    let written = fs::read(&out_file).expect("report file exists");
    fs::remove_dir_all(&out_dir).expect("output directory is removable");
    fs::remove_dir_all(&fixture).expect("removable");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty());
    let report: Value = serde_json::from_slice(&written).expect("file is JSON");
    assert_eq!(report["candidates"][0]["model"], "Parcel");
}

#[test]
fn a_missing_directory_exits_2_instead_of_reporting_an_empty_scan() {
    let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/no-such-directory");
    let output = tdr(&["scan", path(&missing), "--format", "json"]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
}
