//! How a scan reports inputs it cannot read, and how rules are named.

use std::error::Error;
use std::io;
use std::path::Path;

use tdr_core::{RuleId, scan};

#[test]
fn an_unreadable_input_names_the_path_and_keeps_the_io_cause() {
    let dangling = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/no-such-file.rs");

    let error = scan(&dangling).expect_err("a missing file cannot be scanned");

    assert_eq!(
        error.to_string(),
        format!("cannot read {}", dangling.display())
    );
    let cause = error
        .source()
        .and_then(|source| source.downcast_ref::<io::Error>())
        .expect("the cause is an io::Error");
    assert_eq!(cause.kind(), io::ErrorKind::NotFound);
}

#[test]
fn rules_are_named_by_their_stable_registry_id() {
    assert_eq!(RuleId::Tdr001.to_string(), "TDR001");
}

/// A fresh directory for one test.
fn workdir(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("tdr-scan-errors-{}-{test}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("stale directory is removable");
    }
    std::fs::create_dir_all(&dir).expect("creatable");
    dir
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
}

#[test]
fn an_unreadable_directory_below_the_root_stops_the_scan_and_is_named() {
    let dir = workdir("dir");
    let locked = dir.join("locked");
    std::fs::create_dir(&locked).expect("creatable");
    set_mode(&locked, 0o000);

    let error = scan(&dir).expect_err("a directory cannot be listed");
    set_mode(&locked, 0o755);
    std::fs::remove_dir_all(&dir).expect("removable");

    assert_eq!(
        error.to_string(),
        format!("cannot read {}", locked.display())
    );
}

#[test]
fn an_unreadable_source_file_stops_the_scan_and_is_named() {
    let dir = workdir("file");
    let file = dir.join("Flags.swift");
    std::fs::write(&file, "struct Flags { let a: Bool; let b: Bool }").expect("writable");
    set_mode(&file, 0o000);

    let error = scan(&dir).expect_err("a file cannot be read");
    set_mode(&file, 0o644);
    std::fs::remove_dir_all(&dir).expect("removable");

    assert_eq!(error.to_string(), format!("cannot read {}", file.display()));
}

#[test]
fn a_single_file_can_be_scanned_and_is_named_by_its_file_name() {
    let dir = workdir("single");
    let file = dir.join("Parcel.swift");
    std::fs::write(
        &file,
        "struct Parcel { let inTransit: Bool; let isFragile: Bool }",
    )
    .expect("writable");
    let report = scan(&file).expect("the file scans");
    std::fs::remove_dir_all(&dir).expect("removable");
    let paths: Vec<&str> = report.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["Parcel.swift"]);
    assert_eq!(report.candidates.len(), 1);
    assert_eq!(report.candidates[0].span.path, "Parcel.swift");
}

#[test]
fn a_single_file_in_no_supported_language_yields_an_empty_scan() {
    let report =
        scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).expect("the file scans");
    assert!(report.files.is_empty() && report.candidates.is_empty());
}
