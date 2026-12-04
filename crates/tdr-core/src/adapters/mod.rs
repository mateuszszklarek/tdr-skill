//! Language adapters: parse source and normalize it into the shared IR.

mod kotlin;
mod rust;
mod swift;

use std::collections::BTreeSet;

use tree_sitter::{Language as Grammar, Node, Parser, Tree};

use crate::Language;
use crate::model::{Model, SourceRange};

/// The parser library and grammar crates, with the versions `Cargo.lock` pins. A test
/// fails when these drift from the lockfile.
pub(crate) const PARSERS: [(&str, &str); 4] = [
    ("tree-sitter", "0.25.10"),
    ("tree-sitter-kotlin-ng", "1.1.0"),
    ("tree-sitter-rust", "0.24.2"),
    ("tree-sitter-swift", "0.7.4"),
];

/// What one source file yielded.
pub(crate) struct Extraction {
    /// Models free of syntax errors, in source order.
    pub(crate) models: Vec<Model>,
    /// 1-based lines where syntax errors start, ascending and unique.
    pub(crate) error_lines: Vec<usize>,
}

/// The grammar for `language`.
fn grammar(language: Language) -> Grammar {
    match language {
        Language::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
        Language::Rust => tree_sitter_rust::LANGUAGE.into(),
        Language::Swift => tree_sitter_swift::LANGUAGE.into(),
    }
}

/// Every identifier written in `source`: names of types, fields, functions, variables
/// and labels, but no keywords, comments or string contents.
pub(crate) fn identifiers(language: Language, source: &str) -> BTreeSet<String> {
    let tree = parse(&grammar(language), source);
    let mut names = BTreeSet::new();
    collect_identifiers(tree.root_node(), source, &mut names);
    names
}

fn collect_identifiers(node: Node<'_>, source: &str, names: &mut BTreeSet<String>) {
    if node.child_count() == 0 {
        if node.kind().ends_with("identifier") {
            names.insert(text(node, source));
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_identifiers(child, source, names);
    }
}

/// Parses one source file of `language` and extracts its models.
///
/// A model whose declaration contains a syntax error is left out: its facts cannot be
/// trusted. The error is reported through [`Extraction::error_lines`] instead.
pub(crate) fn extract(language: Language, source: &str) -> Extraction {
    let grammar = grammar(language);
    let mut tree = parse(&grammar, source);
    if language == Language::Kotlin {
        tree = kotlin::with_closing_separators(&grammar, source, tree);
    }
    let root = tree.root_node();
    let models = match language {
        Language::Kotlin => kotlin::models(root, source),
        Language::Rust => rust::models(root, source),
        Language::Swift => swift::models(root, source),
    };
    let mut error_lines = Vec::new();
    collect_errors(root, &mut error_lines);
    error_lines.sort_unstable();
    error_lines.dedup();
    Extraction {
        models,
        error_lines,
    }
}

/// Adds the line of each syntax error below `node` to `lines`. When `node` holds an error
/// that none of its children shows, the error is a hidden node the API does not return,
/// and `node`'s own line is reported instead (decision 0006).
fn collect_errors(node: Node<'_>, lines: &mut Vec<usize>) {
    if !node.has_error() {
        return;
    }
    let found = lines.len();
    if !node.is_error() && !node.is_missing() {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_errors(child, lines);
        }
    }
    if lines.len() == found {
        lines.push(node.start_position().row + 1);
    }
}

pub(super) fn parse(grammar: &Grammar, source: &str) -> Tree {
    let mut parser = Parser::new();
    parser
        .set_language(grammar)
        .expect("the pinned grammars are ABI-compatible with tree-sitter");
    parser
        .parse(source, None)
        .expect("parsing without a timeout or cancellation flag always yields a tree")
}

fn text(node: Node<'_>, source: &str) -> String {
    source[node.byte_range()].to_owned()
}

/// The location of `node`, with columns counted in Unicode scalar values.
fn range(node: Node<'_>, source: &str) -> SourceRange {
    let column =
        |byte: usize, byte_column: usize| source[byte - byte_column..byte].chars().count() + 1;
    let (start, end) = (node.start_position(), node.end_position());
    SourceRange {
        start_byte: node.start_byte(),
        end_byte: node.end_byte(),
        start_line: start.row + 1,
        start_column: column(node.start_byte(), start.column),
        end_line: end.row + 1,
        end_column: column(node.end_byte(), end.column),
    }
}
