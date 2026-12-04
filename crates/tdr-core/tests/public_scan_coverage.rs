//! What a scan reports about its own coverage: which files it read, how they parsed,
//! and what it could not analyze.

use std::fs;
use std::path::PathBuf;

use tdr_core::document::{Completeness, ScanDocument};
use tdr_core::{FileStatus, Language, scan};

#[test]
fn lists_each_source_file_relative_to_the_scan_root() {
    let dir = project("listing", "lib.rs", "pub mod parcel;\n");
    fs::remove_file(dir.join("lib.rs")).expect("removable");
    fs::create_dir_all(dir.join("src")).expect("creatable");
    fs::write(dir.join("src/lib.rs"), "pub mod parcel;\n").expect("writable");
    fs::write(
        dir.join("src/parcel.rs"),
        "pub struct Parcel {\n    pub in_transit: bool,\n    pub is_fragile: bool,\n}\n",
    )
    .expect("writable");
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("removable");

    let files: Vec<(&str, Language, &FileStatus)> = report
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.language, &file.status))
        .collect();
    assert_eq!(
        files,
        [
            ("src/lib.rs", Language::Rust, &FileStatus::Parsed),
            ("src/parcel.rs", Language::Rust, &FileStatus::Parsed),
        ]
    );
}

#[test]
fn reports_kotlin_scripts_as_unsupported_instead_of_skipping_them() {
    let dir = project(
        "kotlin-script",
        "Models.kts",
        "class Parcel(val inTransit: Boolean, val isFragile: Boolean)\n",
    );
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("removable");

    assert_eq!(report.files.len(), 1, "{:?}", report.files);
    assert_eq!(report.files[0].path, "Models.kts");
    assert!(
        matches!(report.files[0].status, FileStatus::Unsupported { .. }),
        "{:?}",
        report.files[0].status
    );
    assert!(report.candidates.is_empty());
}

/// A fresh directory holding one source file, unique to the calling test.
fn project(test: &str, file: &str, source: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tdr-{}-{test}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("stale test directory is removable");
    }
    fs::create_dir_all(&dir).expect("test directory is creatable");
    fs::write(dir.join(file), source).expect("source file is writable");
    dir
}

#[test]
fn reports_a_parse_failure_and_extracts_nothing_from_the_broken_model() {
    let source = "
struct Broken {
    let isOpen: Bool
    let isClosed: Bool
    let = = =
}

struct Fine {
    let isRed: Bool
    let isBlue: Bool
}
";
    let dir = project("parse-error", "Models.swift", source);
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");

    let FileStatus::ParseError { error_lines } = &report.files[0].status else {
        panic!("expected a parse error, got {:?}", report.files[0].status);
    };
    // Line 1 is empty; the broken declaration `let = = =` is on line 5.
    assert_eq!(error_lines, &[5]);
    let models: Vec<&str> = report
        .candidates
        .iter()
        .map(|candidate| candidate.model.as_str())
        .collect();
    assert_eq!(models, ["Fine"]);
}

#[test]
fn skips_build_output_and_hidden_directories_and_records_them() {
    let dir = project("exclusions", "keep.rs", "struct Keep { a: bool, b: bool }");
    for skipped in [".git", "target", "build", ".build"] {
        fs::create_dir_all(dir.join(skipped)).expect("directory is creatable");
        fs::write(
            dir.join(skipped).join("copy.rs"),
            "struct Copy { a: bool, b: bool }",
        )
        .expect("source file is writable");
    }
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");

    let files: Vec<&str> = report.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(files, ["keep.rs"]);
    assert_eq!(report.excluded, [".build", ".git", "build", "target"]);
}

/// A file's path and status, with its unsupported syntax as `(line, reason)`.
type FileSyntax<'a> = (&'a str, &'a FileStatus, Vec<(usize, &'a str)>);

#[test]
fn reports_destructuring_and_tuple_pattern_properties_as_unsupported_syntax() {
    let dir = project(
        "unsupported-patterns",
        "Parcel.swift",
        "struct Parcel {
    let (inTransit, isDelivered): (Bool, Bool)
    static let (isA, isB) = (true, false)
    let isFragile: Bool
    let isInsured: Bool
}
",
    );
    fs::write(
        dir.join("Shipment.kt"),
        "class Shipment {
    class Inner {
        val (x, y) = Pair(1, 2)
    }
    val isFragile: Boolean = false
    val (inTransit, isDelivered) = Pair(true, false)
    val isInsured = true
}
",
    )
    .expect("source file is writable");
    fs::write(
        dir.join("Plain.kt"),
        "class Plain(val a: Boolean, val b: Boolean)\n",
    )
    .expect("source file is writable");
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");
    let document = ScanDocument::new(&report);

    let unsupported: Vec<FileSyntax<'_>> = document
        .files
        .iter()
        .map(|file| {
            let syntax = file
                .unsupported_syntax
                .iter()
                .map(|syntax| (syntax.line, syntax.reason.as_str()))
                .collect();
            (file.path.as_str(), &file.status, syntax)
        })
        .collect();
    assert_eq!(
        unsupported,
        [
            (
                "Parcel.swift",
                &FileStatus::Parsed,
                vec![(
                    2,
                    "Swift property declared by a pattern other than a single name is not analyzed"
                )]
            ),
            ("Plain.kt", &FileStatus::Parsed, vec![]),
            (
                "Shipment.kt",
                &FileStatus::Parsed,
                vec![
                    (
                        3,
                        "Kotlin destructuring property declaration is not analyzed"
                    ),
                    (
                        6,
                        "Kotlin destructuring property declaration is not analyzed"
                    ),
                ]
            ),
        ]
    );
    assert_eq!(document.completeness, Completeness::Incomplete);
    let fields: Vec<(&str, Vec<&str>)> = document
        .candidates
        .iter()
        .map(|candidate| {
            let names = candidate.facts.boolean_fields.iter();
            (
                candidate.model.as_str(),
                names.map(|f| f.name.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            ("Parcel", vec!["isFragile", "isInsured"]),
            ("Plain", vec!["a", "b"]),
            ("Shipment", vec!["isFragile", "isInsured"]),
        ]
    );
    let plain = serde_json::to_value(&document.files[1]).expect("serializes");
    assert!(plain.get("unsupported_syntax").is_none(), "{plain}");
}

#[test]
fn reports_a_syntax_error_the_parser_hides_as_a_parse_error() {
    // kotlin-ng hides a MISSING separator before the `}`; with no blank before it,
    // decision 0007's workaround cannot supply one.
    let source = "class Route {
    class Inner { val x: Int = 1}
    val inTransit: Boolean = false
    val isDelivered: Boolean = true
}
";
    let dir = project("hidden-error", "Route.kt", source);
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");

    assert_eq!(
        report.files[0].status,
        FileStatus::ParseError {
            error_lines: vec![2]
        }
    );
    assert_eq!(
        ScanDocument::new(&report).completeness,
        Completeness::Incomplete
    );
    assert!(report.candidates.is_empty(), "{:?}", report.candidates);
}

#[test]
fn an_error_that_holds_another_is_reported_where_the_outer_one_starts() {
    let source = "pub struct Parcel {
    pub in_transit: bool,
    pub label: &'static str,

/// Example: `is_delivered: bool`.
pub const LABEL: &str = \"is_delivered: bool\";
";
    let dir = project("nested-error", "lib.rs", source);
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");

    assert_eq!(
        report.files[0].status,
        FileStatus::ParseError {
            error_lines: vec![1]
        }
    );
}

#[test]
fn analyzes_kotlin_class_bodies_whose_last_member_shares_the_closing_brace_line() {
    let source = "class Route {
    class Inner { val x: Int = 1 }
    val inTransit: Boolean = false
    val isDelivered: Boolean = true
}
interface Named { fun name() = \"route ${id }\" }
class Both { val a: Boolean = true; val b: Boolean = false }
class Pair2(val a: Boolean) { val b: Boolean = true }
fun doubled() = listOf(1).map {it * 2}
";
    let dir = project("one-line-bodies", "Route.kt", source);
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");

    assert_eq!(report.files[0].status, FileStatus::Parsed);
    assert_eq!(
        ScanDocument::new(&report).completeness,
        Completeness::Complete
    );
    let models: Vec<&str> = report
        .candidates
        .iter()
        .map(|candidate| candidate.model.as_str())
        .collect();
    assert_eq!(models, ["Route", "Both", "Pair2"]);
}
