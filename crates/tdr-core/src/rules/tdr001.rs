//! TDR001: independent Boolean flags that may represent exclusive states.
//!
//! The predicate is deliberately broad: a product model with two or more stored Boolean
//! fields is a candidate. Whether any of those fields form an exclusive group is a
//! semantic judgment made from domain evidence, never from names.

use sha2::{Digest, Sha256};

use crate::model::{FieldType, Model};
use crate::{Candidate, FieldFact, Language, RuleId};

/// The fewest stored Boolean fields that can encode alternatives between flags.
const MIN_BOOLEAN_FIELDS: usize = 2;

/// Hex digits of the content fingerprint kept in a candidate ID.
const ID_HEX_DIGITS: usize = 16;

/// Returns the TDR001 candidate for `model`, declared in the `language` file at `path`,
/// if the predicate holds.
pub(crate) fn check(model: &Model, language: Language, path: &str) -> Option<Candidate> {
    let boolean_fields: Vec<FieldFact> = model
        .fields
        .iter()
        .filter(|field| field.ty == FieldType::Boolean)
        .map(|field| FieldFact {
            name: field.name.clone(),
            span: field.range.in_file(path),
        })
        .collect();
    (boolean_fields.len() >= MIN_BOOLEAN_FIELDS).then(|| Candidate {
        candidate_id: candidate_id(model, path),
        rule_id: RuleId::Tdr001,
        language,
        model: model.name.clone(),
        span: model.range.in_file(path),
        boolean_fields,
    })
}

/// A content-based ID: the rule, file, model and declaration offset, hashed.
fn candidate_id(model: &Model, path: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [
        RuleId::Tdr001.to_string().as_bytes(),
        path.as_bytes(),
        model.name.as_bytes(),
        model.range.start_byte.to_string().as_bytes(),
    ] {
        hasher.update(part);
        hasher.update([0]);
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{}-{}", RuleId::Tdr001, &digest[..ID_HEX_DIGITS])
}
