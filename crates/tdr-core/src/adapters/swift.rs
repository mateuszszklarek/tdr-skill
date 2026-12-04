//! Swift adapter: extracts structs and classes from Swift source.

use tree_sitter::Node;

use crate::UnsupportedSyntax;
use crate::adapters::{range, text};
use crate::model::{Field, FieldType, Model};

/// Declaration kinds whose stored properties exist together.
const PRODUCT_KINDS: [&str; 2] = ["struct", "class"];

/// Why a stored property bound by a pattern, such as a tuple, is listed but not analyzed.
const PATTERN_UNSUPPORTED: &str =
    "Swift property declared by a pattern other than a single name is not analyzed";

/// Spellings of the standard library Boolean type.
const BOOLEAN_TYPES: [&str; 2] = ["Bool", "Swift.Bool"];

/// Extracts the error-free models declared in one parsed Swift source file.
pub(crate) fn models(root: Node<'_>, source: &str) -> Vec<Model> {
    let mut models = Vec::new();
    collect(root, source, &mut Vec::new(), &mut models);
    models
}

/// Walks `node`, tracking the names of enclosing type declarations in `scope`.
fn collect(node: Node<'_>, source: &str, scope: &mut Vec<String>, models: &mut Vec<Model>) {
    let name = (node.kind() == "class_declaration")
        .then(|| node.child_by_field_name("name"))
        .flatten()
        .map(|name| text(name, source));
    if let Some(name) = &name {
        scope.push(name.clone());
        if !node.has_error()
            && let Some(model) = product_model(node, source, scope)
        {
            models.push(model);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect(child, source, scope, models);
    }
    if name.is_some() {
        scope.pop();
    }
}

fn product_model(node: Node<'_>, source: &str, scope: &[String]) -> Option<Model> {
    let kind = text(node.child_by_field_name("declaration_kind")?, source);
    if !PRODUCT_KINDS.contains(&kind.as_str()) {
        return None;
    }
    let name = scope.join(".");
    // The grammar gives every error-free struct and class a body, braces included.
    let body = node.child_by_field_name("body")?;
    let mut model = Model {
        name,
        range: range(node, source),
        fields: Vec::new(),
        unsupported: Vec::new(),
    };
    let mut cursor = body.walk();
    for property in body.named_children(&mut cursor) {
        // Computed and type-level (`static`, `class`) properties are not instance state.
        let is_stored = property.kind() == "property_declaration"
            && property.child_by_field_name("computed_value").is_none()
            && !is_type_level(property);
        if !is_stored {
            continue;
        }
        // Decision 0005: a pattern that is not a single name is listed, not analyzed.
        match property
            .child_by_field_name("name")
            .and_then(|pattern| pattern.child_by_field_name("bound_identifier"))
        {
            Some(name) => model.fields.extend(stored_property(property, name, source)),
            None => model.unsupported.push(UnsupportedSyntax {
                line: property.start_position().row + 1,
                reason: PATTERN_UNSUPPORTED.to_owned(),
            }),
        }
    }
    Some(model)
}

/// The stored property `node`, bound to `name`, as a field when its type is known.
fn stored_property(node: Node<'_>, name: Node<'_>, source: &str) -> Option<Field> {
    let annotation = node
        .named_children(&mut node.walk())
        .find(|child| child.kind() == "type_annotation");
    let ty = match annotation {
        Some(annotation) => field_type(annotation.child_by_field_name("name")?, source),
        // Decision 0004: a `true` or `false` initializer makes an undeclared type Boolean.
        None => node
            .child_by_field_name("value")
            .filter(|value| value.kind() == "boolean_literal")
            .map(|_| FieldType::Boolean)?,
    };
    Some(Field {
        name: text(name, source),
        range: range(node, source),
        ty,
    })
}

fn field_type(node: Node<'_>, source: &str) -> FieldType {
    let written = text(node, source);
    if node.kind() == "user_type" && BOOLEAN_TYPES.contains(&written.as_str()) {
        FieldType::Boolean
    } else {
        FieldType::Other(written)
    }
}

fn is_type_level(property: Node<'_>) -> bool {
    property
        .named_children(&mut property.walk())
        .filter(|child| child.kind() == "modifiers")
        .flat_map(|modifiers| {
            let mut cursor = modifiers.walk();
            modifiers.named_children(&mut cursor).collect::<Vec<_>>()
        })
        .filter(|modifier| modifier.kind() == "property_modifier")
        .any(|modifier| {
            let mut cursor = modifier.walk();
            modifier
                .children(&mut cursor)
                .any(|keyword| matches!(keyword.kind(), "static" | "class"))
        })
}
