use h1c::error::SemanticError;
use h1c::parser::Parser;
use h1c::semantic::SemanticAnalyzer;
use h1c::tokenizer::Tokenizer;

mod common;
use common::load_fixture;

fn analyze(src: &str) -> Result<(), SemanticError> {
    let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
    let program = Parser::new(tokens).parse().expect("parse");
    SemanticAnalyzer::new().analyze(&program)
}

#[test]
fn hello_fixture_passes_semantic() {
    assert!(analyze(&load_fixture("hello.h1")).is_ok());
}

#[test]
fn factorial_fixture_passes_semantic() {
    assert!(analyze(&load_fixture("factorial.h1")).is_ok());
}

#[test]
fn while_loop_fixture_passes_semantic() {
    assert!(analyze(&load_fixture("while_loop.h1")).is_ok());
}

#[test]
fn invalid_type_mismatch_fixture_fails() {
    let err = analyze(&load_fixture("invalid_type_mismatch.h1")).unwrap_err();
    assert!(matches!(err, SemanticError::AssignTypeMismatch { .. }));
}

#[test]
fn invalid_undefined_var_fixture_fails() {
    let err = analyze(&load_fixture("invalid_undefined_var.h1")).unwrap_err();
    assert!(matches!(err, SemanticError::UndefinedVariable { .. }));
}

#[test]
fn strings_fixture_passes_semantic() {
    assert!(analyze(&load_fixture("strings.h1")).is_ok());
}
