use thiserror::Error;

use crate::token::Span;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LexError {
    #[error("unknown instruction '{ch}' at {line}:{col}")]
    UnknownInstruction { ch: char, line: usize, col: usize },

    #[error("unexpected character '{ch}' at {line}:{col}")]
    UnexpectedChar { ch: char, line: usize, col: usize },

    #[error("invalid number literal '{text}' at {line}:{col}")]
    InvalidNumber {
        text: String,
        line: usize,
        col: usize,
    },

    #[error("unterminated string literal starting at {line}:{col}")]
    UnterminatedString { line: usize, col: usize },

    #[error("invalid escape sequence '\\{ch}' at {line}:{col}")]
    InvalidEscape { ch: char, line: usize, col: usize },
}

#[derive(Debug, Error, PartialEq)]
pub enum ParseError {
    #[error("unexpected token at {line}:{col}: {msg}")]
    UnexpectedToken {
        msg: String,
        line: usize,
        col: usize,
    },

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
