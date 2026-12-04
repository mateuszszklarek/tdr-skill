//! Kotlin adapter: extracts classes from Kotlin source.

use tree_sitter::{Language as Grammar, Node, Tree};

use crate::UnsupportedSyntax;
use crate::adapters::{parse, range, text};
use crate::model::{Field, FieldType, Model};

/// Why a destructuring declaration in a class body is listed but not analyzed.
const DESTRUCTURING_UNSUPPORTED: &str = "Kotlin destructuring property declaration is not analyzed";

/// Spellings of the standard library Boolean type.
const BOOLEAN_TYPES: [&str; 2] = ["Boolean", "kotlin.Boolean"];

/// Extracts the error-free models declared in one parsed Kotlin source file.
pub(crate) fn models(root: Node<'_>, source: &str) -> Vec<Model> {
    let mut models = Vec::new();
    collect(root, source, &mut Vec::new(), &mut models);
    models
}

/// Walks `node`, tracking the names of enclosing classes and objects in `scope`.
fn collect(node: Node<'_>, source: &str, scope: &mut Vec<String>, models: &mut Vec<Model>) {
    let name = matches!(node.kind(), "class_declaration" | "object_declaration")
        .then(|| node.child_by_field_name("name"))
        .flatten()
        .map(|name| text(name, source));
    if let Some(name) = &name {
        scope.push(name.clone());
        if node.kind() == "class_declaration" && !node.has_error() && is_product(node) {
            models.push(class_model(node, source, scope));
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

/// Whether a `class_declaration` is a class whose properties exist together: interfaces
/// declare no state, and an enum class's states are its entries.
fn is_product(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let is_interface = node
        .children(&mut cursor)
        .any(|child| child.kind() == "interface");
    let is_enum = node
        .named_children(&mut node.walk())
        .filter(|child| child.kind() == "modifiers")
        .any(|modifiers| {
            let mut cursor = modifiers.walk();
            modifiers
                .named_children(&mut cursor)
                .any(|modifier| modifier.kind() == "class_modifier" && has_child(modifier, "enum"))
        });
    !is_interface && !is_enum
}

fn has_child(node: Node<'_>, kind: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|child| child.kind() == kind)
}

fn class_model(node: Node<'_>, source: &str, scope: &[String]) -> Model {
    let name = scope.join(".");
    let mut model = Model {
        name,
        range: range(node, source),
        fields: Vec::new(),
        unsupported: Vec::new(),
    };
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "primary_constructor" => model.fields.extend(constructor_properties(child, source)),
            "class_body" => body_properties(child, source, &mut model),
            _ => {}
        }
    }
    model
}

/// Adds the properties declared in the class body that have a backing field to `model`:
/// a property with a getter and no initializer is derived. A destructuring declaration
/// is listed as unsupported (decision 0005).
fn body_properties(body: Node<'_>, source: &str, model: &mut Model) {
    let mut cursor = body.walk();
    let properties = body
        .named_children(&mut cursor)
        .filter(|child| child.kind() == "property_declaration")
        .filter(|property| !has_child(*property, "getter") || has_child(*property, "="));
    for property in properties {
        let mut inner = property.walk();
        for declaration in property.named_children(&mut inner) {
            match declaration.kind() {
                "variable_declaration" => model.fields.extend(
                    typed_name(declaration, source)
                        .or_else(|| literal_boolean(property, declaration, source)),
                ),
                "multi_variable_declaration" => model.unsupported.push(UnsupportedSyntax {
                    line: property.start_position().row + 1,
                    reason: DESTRUCTURING_UNSUPPORTED.to_owned(),
                }),
                _ => {}
            }
        }
    }
}

/// The property as a Boolean field when its type is not declared and its initializer is
/// `true` or `false` (decision 0004). Both are hard keywords, so an `identifier` node with
/// that text is the literal.
fn literal_boolean(property: Node<'_>, declaration: Node<'_>, source: &str) -> Option<Field> {
    let mut cursor = property.walk();
    let initializer = property
        .children(&mut cursor)
        .skip_while(|child| child.kind() != "=")
        .find(Node::is_named)?;
    let is_literal = initializer.kind() == "identifier"
        && matches!(text(initializer, source).as_str(), "true" | "false");
    let name = identifier(declaration)?;
    is_literal.then(|| Field {
        name: text(name, source),
        range: range(declaration, source),
        ty: FieldType::Boolean,
    })
}

/// Primary-constructor parameters declared `val` or `var`; plain parameters are not
/// properties.
fn constructor_properties(constructor: Node<'_>, source: &str) -> Vec<Field> {
    let mut fields = Vec::new();
    let mut cursor = constructor.walk();
    for parameters in constructor.named_children(&mut cursor) {
        let mut inner = parameters.walk();
        for parameter in parameters.named_children(&mut inner) {
            if parameter.kind() == "class_parameter"
                && let Some(field) = constructor_property(parameter, source)
            {
                fields.push(field);
            }
        }
    }
    fields
}

fn constructor_property(parameter: Node<'_>, source: &str) -> Option<Field> {
    let is_property = has_child(parameter, "val") || has_child(parameter, "var");
    is_property.then(|| typed_name(parameter, source)).flatten()
}

/// The first identifier and type among `node`'s children, as a field.
fn typed_name(node: Node<'_>, source: &str) -> Option<Field> {
    let name = identifier(node)?;
    let ty = node
        .named_children(&mut node.walk())
        .find(|child| matches!(child.kind(), "user_type" | "nullable_type"))?;
    Some(Field {
        name: text(name, source),
        range: range(node, source),
        ty: field_type(ty, source),
    })
}

/// The first `identifier` child of `node`: the name of a declaration or parameter.
fn identifier(node: Node<'_>) -> Option<Node<'_>> {
    node.named_children(&mut node.walk())
        .find(|child| child.kind() == "identifier")
}

fn field_type(node: Node<'_>, source: &str) -> FieldType {
    let written = text(node, source);
    if node.kind() == "user_type" && BOOLEAN_TYPES.contains(&written.as_str()) {
        FieldType::Boolean
    } else {
        FieldType::Other(written)
    }
}

/// Works around kotlin-ng 1.1.0, which wants a member separator before a closing `}`
/// that shares a line with an expression (`class A { val x: Int = 1 }`), and otherwise
/// hides a `MISSING` node or collapses the file into an error (decision 0007).
///
/// While `tree` has an error, each such `}` gets the separator it wants: the space or
/// tab before it becomes `;`, and the source is parsed again. Byte offsets and lines are
/// unchanged, so the returned tree describes `source`. Each pass turns at least one
/// blank into `;` and never back, so the loop ends.
pub(super) fn with_closing_separators(grammar: &Grammar, source: &str, tree: Tree) -> Tree {
    let mut tree = tree;
    let mut separated = source.to_owned();
    while tree.root_node().has_error() {
        let mut braces = Vec::new();
        closing_braces(tree.root_node(), "", &mut braces);
        let blanks: Vec<usize> = braces
            .into_iter()
            .filter_map(|brace| blank_before(&separated, brace))
            .filter(|&blank| matches!(separated.as_bytes()[blank], b' ' | b'\t'))
            .collect();
        if blanks.is_empty() {
            break;
        }
        for blank in blanks {
            separated.replace_range(blank..=blank, ";");
        }
        tree = parse(grammar, &separated);
    }
    tree
}

/// The start bytes of the `}` tokens below `node` that close a block, not a string
/// interpolation.
fn closing_braces(node: Node<'_>, parent: &str, braces: &mut Vec<usize>) {
    if node.kind() == "}" && parent != "interpolation" {
        braces.push(node.start_byte());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        closing_braces(child, node.kind(), braces);
    }
}

/// The byte right before the `}` at `brace`, when code that may lack a separator
/// precedes the `}` on its line. The caller replaces it only if it is a blank.
fn blank_before(source: &str, brace: usize) -> Option<usize> {
    let code = source[..brace].trim_end_matches([' ', '\t']);
    let before = brace.checked_sub(1)?;
    (!code.ends_with(['\n', '{', ';', ','])).then_some(before)
}
