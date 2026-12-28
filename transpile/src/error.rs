use thiserror::Error;

use crate::token::Span;

/// 位置付きの字句エラー。種類は `kind`、発生位置は `span`。
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{kind} at {}:{}", span.line, span.col)]
pub struct LexError {
    pub kind: LexErrorKind,
    pub span: Span,
}

impl LexError {
    pub fn new(kind: LexErrorKind, line: usize, col: usize) -> Self {
        Self {
            kind,
            span: Span::new(line, col),
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LexErrorKind {
    #[error("unknown instruction '{ch}'")]
    UnknownInstruction { ch: char },

    #[error("unexpected character '{ch}'")]
    UnexpectedChar { ch: char },

    #[error("invalid number literal '{text}'")]
    InvalidNumber { text: String },

    /// span は開き `"` の位置
    #[error("unterminated string literal")]
    UnterminatedString,

    /// span は `\` の位置
    #[error("invalid escape sequence '\\{ch}'")]
    InvalidEscape { ch: char },
}

/// 位置付きの構文エラー。種類は `kind`、発生位置は `span` (問題のトークン)。
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{kind} at {}:{}", span.line, span.col)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub span: Span,
}

impl ParseError {
    pub fn new(kind: ParseErrorKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseErrorKind {
    #[error("unexpected token: {msg}")]
    UnexpectedToken { msg: String },

    /// span は EOF トークンの位置
    #[error("unexpected end of input")]
    UnexpectedEof,
}

/// 位置付きの意味解析エラー。種類は `kind`、発生位置は `span` (規約は `ast.rs` 参照)。
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{kind} at {}:{}", span.line, span.col)]
pub struct SemanticError {
    pub kind: SemanticErrorKind,
    pub span: Span,
}

impl SemanticError {
    pub fn new(kind: SemanticErrorKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SemanticErrorKind {
    #[error("variable '{name}' is already declared")]
    DuplicateVariable { name: String },

    #[error("variable '{name}' is not declared")]
    UndefinedVariable { name: String },

    #[error("function '{name}' is already declared")]
    DuplicateFunction { name: String },

    #[error("function '{name}' is not declared")]
    UndefinedFunction { name: String },

    #[error("unknown type '{name}'")]
    UnknownType { name: String },

    #[error("expected numeric type, got {got}")]
    ExpectedNumeric { got: String },

    #[error("expected boolean type, got {got}")]
    ExpectedBool { got: String },

    #[error("cannot assign {value_type} to '{name}' of type {target_type}")]
    AssignTypeMismatch {
        name: String,
        value_type: String,
        target_type: String,
    },

    #[error("if/while condition must be boolean, got {got}")]
    NonBooleanCondition { got: String },

    #[error("return is only allowed inside a function")]
    ReturnOutsideFunction,

    #[error("return type mismatch: expected {expected}, got {got}")]
    ReturnTypeMismatch { expected: String, got: String },

    #[error("cannot output a void value")]
    OutputVoid,

    #[error("function '{name}' expects {expected} args, got {got}")]
    ArgCountMismatch {
        name: String,
        expected: usize,
        got: usize,
    },

    #[error("argument type mismatch in call to '{name}': expected {expected}, got {got}")]
    ArgTypeMismatch {
        name: String,
        expected: String,
        got: String,
    },

    #[error("unknown binary operator '{op}'")]
    UnknownOperator { op: String },

    #[error("operand types of '{op}' do not match: {lhs} and {rhs}")]
    OperandTypeMismatch {
        op: String,
        lhs: String,
        rhs: String,
    },

    #[error("cannot cast {from} to {to}")]
    InvalidCast { from: String, to: String },
}
