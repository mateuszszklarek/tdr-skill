//! Rust adapter: extracts structs from Rust source.

use tree_sitter::Node;

use crate::adapters::{range, text};
use crate::model::{Field, FieldType, Model};

/// Extracts the error-free models declared in one parsed Rust source file.
pub(crate) fn models(root: Node<'_>, source: &str) -> Vec<Model> {
    let mut models = Vec::new();
    collect(root, source, &mut Vec::new(), &mut models);
    models
}

/// Walks `node`, tracking the names of enclosing inline modules in `scope`.
///
/// Modules declared in other files are not resolved, so a struct in `src/a.rs` is named
/// as if it were at the crate root.
fn collect(node: Node<'_>, source: &str, scope: &mut Vec<String>, models: &mut Vec<Model>) {
    if node.kind() == "struct_item"
        && !node.has_error()
        && let Some(model) = struct_model(node, source, scope)
    {
        models.push(model);
    }
    let module = (node.kind() == "mod_item")
        .then(|| node.child_by_field_name("name"))
        .flatten()
        .map(|name| text(name, source));
    if let Some(module) = &module {
        scope.push(module.clone());
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect(child, source, scope, models);
    }
    if module.is_some() {
        scope.pop();
    }
}

fn struct_model(node: Node<'_>, source: &str, scope: &[String]) -> Option<Model> {
    let name = text(node.child_by_field_name("name")?, source);
    let name = scope
        .iter()
        .map(String::as_str)
        .chain([name.as_str()])
        .collect::<Vec<_>>()
        .join("::");
    let mut fields = Vec::new();
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for declaration in body.named_children(&mut cursor) {
            // An error-free `field_declaration` always has a name and a type.
            if declaration.kind() == "field_declaration"
                && let (Some(field_name), Some(ty)) = (
                    declaration.child_by_field_name("name"),
                    declaration.child_by_field_name("type"),
                )
            {
                fields.push(Field {
                    name: text(field_name, source),
                    range: range(declaration, source),
                    ty: field_type(ty, source),
                });
            }
        }
    }
    Some(Model {
        name,
        range: range(node, source),
        fields,
        unsupported: Vec::new(),
    })
}

fn field_type(node: Node<'_>, source: &str) -> FieldType {
    let written = text(node, source);
    if node.kind() == "primitive_type" && written == "bool" {
        FieldType::Boolean
    } else {
        FieldType::Other(written)
    }
}
