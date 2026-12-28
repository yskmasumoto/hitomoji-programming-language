use h1c::error::{SemanticError, SemanticErrorKind};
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
    assert!(matches!(
        err.kind,
        SemanticErrorKind::AssignTypeMismatch { .. }
    ));
}

#[test]
fn invalid_undefined_var_fixture_fails() {
    let err = analyze(&load_fixture("invalid_undefined_var.h1")).unwrap_err();
    assert!(matches!(
        err.kind,
        SemanticErrorKind::UndefinedVariable { .. }
    ));
}

#[test]
fn strings_fixture_passes_semantic() {
    assert!(analyze(&load_fixture("strings.h1")).is_ok());
}

#[test]
fn invalid_fixtures_report_position() {
    // v:b = 5 → 値 `5` の位置
    let err = analyze(&load_fixture("invalid_type_mismatch.h1")).unwrap_err();
    assert_eq!((err.span.line, err.span.col), (1, 7));
    assert!(err.to_string().ends_with(" at 1:7"), "{err}");
    // O m → `m` の位置
    let err = analyze(&load_fixture("invalid_undefined_var.h1")).unwrap_err();
    assert!(matches!(
        err.kind,
        SemanticErrorKind::UndefinedVariable { .. }
    ));
    assert_eq!((err.span.line, err.span.col), (1, 3));
}

#[test]
fn bools_fixture_passes_semantic() {
    assert!(analyze(&load_fixture("bools.h1")).is_ok());
}

#[test]
fn invalid_bool_operand_fixture_fails() {
    let err = analyze(&load_fixture("invalid_bool_operand.h1")).unwrap_err();
    assert!(matches!(
        err.kind,
        SemanticErrorKind::OperandTypeMismatch { .. }
    ));
    // t == 1 → `==` の位置
    assert_eq!((err.span.line, err.span.col), (2, 5));
}

#[test]
fn logic_fixture_passes_semantic() {
    assert!(analyze(&load_fixture("logic.h1")).is_ok());
}
