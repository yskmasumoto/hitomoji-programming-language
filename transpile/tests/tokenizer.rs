use h1c::token::TokenKind;
use h1c::tokenizer::Tokenizer;

mod common;
use common::load_fixture;

fn tokenize(src: &str) -> Vec<TokenKind> {
    Tokenizer::new(src)
        .tokenize()
        .unwrap()
        .into_iter()
        .map(|t| t.kind)
        .collect()
}

#[test]
fn hello_fixture_tokenizes() {
    let kinds = tokenize(&load_fixture("hello.h1"));
    // 各行: ident, colon, type, eq, int, newline ... ; 最後の行末改行 + EOF
    assert!(kinds.contains(&TokenKind::Instruction('O')));
    assert!(kinds.contains(&TokenKind::TypeChar('i')));
    assert!(kinds.contains(&TokenKind::Int(5)));
    assert!(kinds.contains(&TokenKind::Int(2)));
    assert_eq!(kinds.last(), Some(&TokenKind::Eof));
}

#[test]
fn factorial_fixture_tokenizes() {
    let kinds = tokenize(&load_fixture("factorial.h1"));
    assert!(kinds.contains(&TokenKind::Instruction('F')));
    assert!(kinds.contains(&TokenKind::Instruction('I')));
    assert!(kinds.contains(&TokenKind::Instruction('E')));
    assert!(kinds.contains(&TokenKind::Instruction('R')));
    assert!(kinds.contains(&TokenKind::Star));
    assert!(kinds.contains(&TokenKind::Minus));
    assert!(kinds.contains(&TokenKind::Lt));
    assert_eq!(kinds.last(), Some(&TokenKind::Eof));
}

#[test]
fn while_loop_fixture_tokenizes() {
    let kinds = tokenize(&load_fixture("while_loop.h1"));
    assert!(kinds.contains(&TokenKind::Instruction('W')));
    assert!(kinds.contains(&TokenKind::Instruction('G')));
    assert!(kinds.contains(&TokenKind::Plus));
    assert_eq!(kinds.last(), Some(&TokenKind::Eof));
}

#[test]
fn strings_fixture_tokenizes() {
    let kinds = tokenize(&load_fixture("strings.h1"));
    assert!(kinds.contains(&TokenKind::Str("こんにちは".into())));
    assert!(kinds.contains(&TokenKind::Str("tab:\t\"quoted\" ??=".into())));
    assert!(kinds.contains(&TokenKind::TypeChar('s')));
    assert!(kinds.contains(&TokenKind::EqEq));
    assert_eq!(kinds.last(), Some(&TokenKind::Eof));
}

#[test]
fn bools_fixture_tokenizes() {
    let kinds = tokenize(&load_fixture("bools.h1"));
    assert!(kinds.contains(&TokenKind::Bool(true)));
    assert!(kinds.contains(&TokenKind::Bool(false)));
    assert!(kinds.contains(&TokenKind::TypeChar('b')));
    assert_eq!(kinds.last(), Some(&TokenKind::Eof));
}

#[test]
fn logic_fixture_tokenizes() {
    let kinds = tokenize(&load_fixture("logic.h1"));
    assert!(kinds.contains(&TokenKind::Amp));
    assert!(kinds.contains(&TokenKind::Pipe));
    assert!(kinds.contains(&TokenKind::Bang));
    assert_eq!(kinds.last(), Some(&TokenKind::Eof));
}
