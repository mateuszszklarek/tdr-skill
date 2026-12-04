//! Only stored instance fields count as model state; derived, static and abstract
//! properties do not.

use std::fs;
use std::path::PathBuf;

use tdr_core::scan;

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

/// `(model, boolean fields)` for every candidate in a one-file project.
fn candidates(test: &str, file: &str, source: &str) -> Vec<(String, Vec<String>)> {
    let dir = project(test, file, source);
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");
    report
        .candidates
        .into_iter()
        .map(|candidate| {
            let names = candidate
                .boolean_fields
                .into_iter()
                .map(|field| field.name)
                .collect();
            (candidate.model, names)
        })
        .collect()
}

#[test]
fn swift_computed_and_static_properties_are_not_stored_fields() {
    let source = "
struct Depot {
    let isActive: Bool
    var isInactive: Bool { !isActive }
    static let isEnabledByDefault: Bool = true
}
";
    assert_eq!(candidates("swift-derived", "Depot.swift", source), []);
}

#[test]
fn kotlin_body_properties_with_backing_fields_are_stored() {
    let source = "
class Depot(val isActive: Boolean) {
    var isLocked: Boolean = false
    val isInactive: Boolean
        get() = !isActive
    companion object {
        val isEnabledByDefault: Boolean = true
    }
}
";
    assert_eq!(
        candidates("kotlin-body", "Depot.kt", source),
        [(
            "Depot".to_owned(),
            vec!["isActive".to_owned(), "isLocked".to_owned()]
        )]
    );
}

#[test]
fn kotlin_constructor_parameters_without_val_or_var_are_not_properties() {
    let source = "class Parcel private constructor(val inTransit: Boolean, isFragile: Boolean, var isInsured: Boolean)\n";
    assert_eq!(
        candidates("kotlin-plain-parameter", "Parcel.kt", source),
        [(
            "Parcel".to_owned(),
            vec!["inTransit".to_owned(), "isInsured".to_owned()]
        )]
    );
}

#[test]
fn kotlin_interfaces_and_enum_classes_are_not_products() {
    let source = "
interface Flags {
    val isActive: Boolean
    val isLocked: Boolean
}

enum class Mode(val isFast: Boolean, val isQuiet: Boolean) {
    TURBO(true, false),
    SILENT(false, true),
}
";
    assert_eq!(candidates("kotlin-kinds", "Flags.kt", source), []);
}

#[cfg(unix)]
#[test]
fn a_symlink_cycle_does_not_stop_the_scan() {
    let dir = project("symlink-cycle", "flags.rs", "struct F { a: bool, b: bool }");
    std::os::unix::fs::symlink(&dir, dir.join("loop")).expect("symlink is creatable");
    let report = scan(&dir).expect("project scans");
    fs::remove_dir_all(&dir).expect("test directory is removable");
    assert_eq!(report.candidates.len(), 1, "{:?}", report.candidates);
}

#[test]
fn kotlin_body_properties_initialized_later_or_with_a_custom_getter_are_stored() {
    let source = "
class Panel {
    var isVisible: Boolean
    var isLocked: Boolean = false
        get() = field
    init {
        isVisible = true
    }
}
";
    assert_eq!(
        candidates("kotlin-backing", "Panel.kt", source),
        [(
            "Panel".to_owned(),
            vec!["isVisible".to_owned(), "isLocked".to_owned()]
        )]
    );
}

#[test]
fn rust_non_boolean_primitives_are_not_flags() {
    let source = "struct Counter { is_running: bool, count: u32 }";
    assert_eq!(candidates("rust-primitives", "counter.rs", source), []);
}
