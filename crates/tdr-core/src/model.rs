//! The language-independent intermediate representation (IR) of extracted models.

/// A product data model declared in source (struct or class).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Qualified name, using the enclosing scopes the adapter could see.
    pub name: String,
    /// Where the declaration is.
    pub range: SourceRange,
    /// Stored fields in declaration order. Derived accessors are not fields.
    pub fields: Vec<Field>,
    /// Stored-property declarations the adapter cannot analyze, in declaration order.
    pub unsupported: Vec<crate::UnsupportedSyntax>,
}

/// A stored field of a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The identifier as written in source.
    pub name: String,
    /// Where the field is declared.
    pub range: SourceRange,
    /// The declared type, as far as syntax establishes it.
    pub ty: FieldType,
}

/// A field type, as far as syntax establishes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType {
    /// The language's built-in Boolean type.
    Boolean,
    /// Any other type, kept as written.
    Other(String),
}

/// A location within one source file; see [`crate::Span`] for the conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceRange {
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl SourceRange {
    /// The range as a [`crate::Span`] in the file at `path`.
    pub fn in_file(self, path: &str) -> crate::Span {
        crate::Span {
            path: path.to_owned(),
            start_byte: self.start_byte,
            end_byte: self.end_byte,
            start_line: self.start_line,
            start_column: self.start_column,
            end_line: self.end_line,
            end_column: self.end_column,
        }
    }
}
