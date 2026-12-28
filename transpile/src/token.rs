use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Instruction(char), // F I E W R O G C
    Ident(char),       // 小文字 a-z（H1仕様により1文字）
    TypeChar(char),    // i s f b v
    Int(i64),
    Float(f64),
    Str(String), // エスケープ解決済みの文字列リテラル
    Bool(bool),  // Y (true) / N (false)

    Plus,
    Minus,
    Star,
    Slash,
    Lt,
    Gt,
    Eq,
    EqEq,
    Amp,  // &
    Pipe, // |
    Bang, // !

    LParen,
    RParen,
    LBrace,
    RBrace,
    Colon,
    Comma,

    Newline,
    Eof,
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenKind::Instruction(c) => write!(f, "INSTRUCTION({c})"),
            TokenKind::Ident(c) => write!(f, "IDENT({c})"),
            TokenKind::TypeChar(c) => write!(f, "TYPE({c})"),
            TokenKind::Int(v) => write!(f, "INT({v})"),
            TokenKind::Float(v) => write!(f, "FLOAT({v})"),
            TokenKind::Str(s) => write!(f, "STR({s:?})"),
            TokenKind::Bool(b) => write!(f, "BOOL({b})"),
            TokenKind::Plus => write!(f, "+"),
            TokenKind::Minus => write!(f, "-"),
            TokenKind::Star => write!(f, "*"),
            TokenKind::Slash => write!(f, "/"),
            TokenKind::Lt => write!(f, "<"),
            TokenKind::Gt => write!(f, ">"),
            TokenKind::Eq => write!(f, "="),
            TokenKind::EqEq => write!(f, "=="),
            TokenKind::Amp => write!(f, "&"),
            TokenKind::Pipe => write!(f, "|"),
            TokenKind::Bang => write!(f, "!"),
            TokenKind::LParen => write!(f, "("),
            TokenKind::RParen => write!(f, ")"),
            TokenKind::LBrace => write!(f, "{{"),
            TokenKind::RBrace => write!(f, "}}"),
            TokenKind::Colon => write!(f, ":"),
            TokenKind::Comma => write!(f, ","),
            TokenKind::Newline => write!(f, "NEWLINE"),
            TokenKind::Eof => write!(f, "EOF"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, line: usize, col: usize) -> Self {
        Self {
            kind,
            span: Span::new(line, col),
        }
    }
}
