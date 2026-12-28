use h1c::ast::{StmtKind, TypeRef};
use h1c::parser::Parser;
use h1c::tokenizer::Tokenizer;

mod common;
use common::load_fixture;

fn parse(src: &str) -> h1c::ast::Program {
    let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
    Parser::new(tokens).parse().expect("parse")
}

#[test]
fn hello_fixture_parses() {
    let p = parse(&load_fixture("hello.h1"));
    assert!(p.functions.is_empty());
    assert_eq!(p.statements.len(), 4);
    // 2 つの VarDecl と 2 つの Output
    let var_decls = p
        .statements
        .iter()
        .filter(|s| matches!(s.kind, StmtKind::VarDecl { .. }))
        .count();
    let outputs = p
        .statements
        .iter()
        .filter(|s| matches!(s.kind, StmtKind::Output(_)))
        .count();
    assert_eq!(var_decls, 2);
    assert_eq!(outputs, 2);
}

#[test]
fn factorial_fixture_parses() {
    let p = parse(&load_fixture("factorial.h1"));
    assert_eq!(p.functions.len(), 2);
    assert!(p.statements.is_empty());

    let f = &p.functions[0];
    assert_eq!(f.name, "f");
    assert_eq!(f.return_type, TypeRef::Int);
    assert_eq!(f.params.len(), 1);

    let m = &p.functions[1];
    assert_eq!(m.name, "m");
    assert_eq!(m.return_type, TypeRef::Void);
    assert_eq!(m.params.len(), 0);
    assert_eq!(m.body.len(), 2);
}

#[test]
fn while_loop_fixture_parses() {
    let p = parse(&load_fixture("while_loop.h1"));
    assert_eq!(p.functions.len(), 1);
    let m = &p.functions[0];
    assert_eq!(m.name, "m");
    assert_eq!(m.body.len(), 3);
    assert!(matches!(m.body[0].kind, StmtKind::Get { .. }));
    assert!(matches!(m.body[1].kind, StmtKind::VarDecl { .. }));
    assert!(matches!(m.body[2].kind, StmtKind::While { .. }));
}

#[test]
fn strings_fixture_parses() {
    let p = parse(&load_fixture("strings.h1"));
    assert_eq!(p.functions.len(), 2);
    let g = &p.functions[0];
    assert_eq!(g.return_type, TypeRef::Str);
    assert_eq!(g.params[0].ty, TypeRef::Str);
    let m = &p.functions[1];
    assert!(m.body.iter().any(|s| matches!(
        s.kind,
        StmtKind::Get {
            ty: TypeRef::Str,
            ..
        }
    )));
}
