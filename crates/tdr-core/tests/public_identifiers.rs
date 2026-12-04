//! Source identifiers, as the evaluation harness uses them to detect fixture leakage.

use tdr_core::{Language, identifiers};

#[test]
fn identifiers_are_names_without_keywords_comments_or_string_contents() {
    let swift = r#"
/// A Note about Parcels.
struct Parcel {
    let inTransit: Bool
    var label = "Fragile Goods"
}
"#;
    let names: Vec<String> = identifiers(Language::Swift, swift).into_iter().collect();
    assert_eq!(names, ["Bool", "Parcel", "inTransit", "label"]);
}

#[test]
fn identifiers_are_found_in_every_language() {
    let rust = "pub struct Parcel { in_transit: bool } // Shipping Note";
    let kotlin = "class Parcel(val inTransit: Boolean) /* Shipping Note */";
    assert!(identifiers(Language::Rust, rust).contains("in_transit"));
    assert!(!identifiers(Language::Rust, rust).contains("Note"));
    assert!(identifiers(Language::Kotlin, kotlin).contains("inTransit"));
    assert!(!identifiers(Language::Kotlin, kotlin).contains("Note"));
}
