use std::collections::HashMap;

use crate::ast::{BinOp, Expr, ExprKind, Function, Program, Span, Stmt, StmtKind, TypeRef};
use crate::error::{SemanticError, SemanticErrorKind};

#[derive(Debug, Clone, PartialEq, Eq)]
struct FunctionSig {
    params: Vec<TypeRef>,
    return_type: TypeRef,
}

#[derive(Default)]
pub struct SemanticAnalyzer {
    functions: HashMap<String, FunctionSig>,
}

fn err(kind: SemanticErrorKind, span: Span) -> SemanticError {
    SemanticError::new(kind, span)
}

/// 入れ子スコープをスタックで管理する単純な実装。
/// `enter()` で push、`leave()` で pop。`lookup` は先頭から探索。
#[derive(Default)]
struct ScopeStack {
    scopes: Vec<HashMap<String, TypeRef>>,
}

impl ScopeStack {
    fn enter(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn leave(&mut self) {
        self.scopes.pop();
    }

    fn declare(&mut self, name: &str, ty: TypeRef, span: Span) -> Result<(), SemanticError> {
        let top = self
            .scopes
            .last_mut()
            .expect("declare called with empty scope stack");
        if top.contains_key(name) {
            return Err(err(
                SemanticErrorKind::DuplicateVariable {
                    name: name.to_string(),
                },
                span,
            ));
        }
        top.insert(name.to_string(), ty);
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<TypeRef> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(*t);
            }
        }
        None
    }
}

impl SemanticAnalyzer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn analyze(&mut self, program: &Program) -> Result<(), SemanticError> {
        // 関数シグネチャを先に登録（相互再帰のため）
        for fn_def in &program.functions {
            self.declare_function(fn_def)?;
        }

        // トップレベル文
        let mut scope = ScopeStack::default();
        scope.enter();
        for stmt in &program.statements {
            self.analyze_stmt(stmt, &mut scope, None)?;
        }
        scope.leave();

        // 関数本体
        for fn_def in &program.functions {
            self.analyze_function_body(fn_def)?;
        }

        Ok(())
    }

    fn declare_function(&mut self, fn_def: &Function) -> Result<(), SemanticError> {
        if self.functions.contains_key(&fn_def.name) {
            return Err(err(
                SemanticErrorKind::DuplicateFunction {
                    name: fn_def.name.clone(),
                },
                fn_def.span,
            ));
        }
        let params = fn_def.params.iter().map(|p| p.ty).collect();
        self.functions.insert(
            fn_def.name.clone(),
            FunctionSig {
                params,
                return_type: fn_def.return_type,
            },
        );
        Ok(())
    }

    fn analyze_function_body(&self, fn_def: &Function) -> Result<(), SemanticError> {
        let sig = self
            .functions
            .get(&fn_def.name)
            .expect("signature declared in first pass");

        let mut scope = ScopeStack::default();
        scope.enter();
        for p in &fn_def.params {
            scope.declare(&p.name, p.ty, p.span)?;
        }
        // 関数本体はパラメータと同じスコープに置く（パラメータと同名のローカルは重複エラー）
        for stmt in &fn_def.body {
            self.analyze_stmt(stmt, &mut scope, Some(sig))?;
        }
        scope.leave();
        Ok(())
    }

    /// ブロックを新規スコープで解析する。If/While の本体で使う。
    fn analyze_block(
        &self,
        stmts: &[Stmt],
        scope: &mut ScopeStack,
        current_fn: Option<&FunctionSig>,
    ) -> Result<(), SemanticError> {
        scope.enter();
        let result = (|| {
            for s in stmts {
                self.analyze_stmt(s, scope, current_fn)?;
            }
            Ok(())
        })();
        scope.leave();
        result
    }

    fn check_bool_cond(&self, cond: &Expr, scope: &ScopeStack) -> Result<(), SemanticError> {
        let ct = self.infer_type(cond, scope)?;
        if ct != TypeRef::Bool {
            return Err(err(
                SemanticErrorKind::NonBooleanCondition {
                    got: ct.to_string(),
                },
                cond.span,
            ));
        }
        Ok(())
    }

    fn analyze_stmt(
        &self,
        stmt: &Stmt,
        scope: &mut ScopeStack,
        current_fn: Option<&FunctionSig>,
    ) -> Result<(), SemanticError> {
        match &stmt.kind {
            StmtKind::VarDecl { ty, name, init } => {
                if let Some(expr) = init {
                    let value_type = self.infer_type(expr, scope)?;
                    if !is_assignable(expr, value_type, *ty) {
                        return Err(err(
                            SemanticErrorKind::AssignTypeMismatch {
                                name: name.clone(),
                                value_type: value_type.to_string(),
                                target_type: ty.to_string(),
                            },
                            expr.span,
                        ));
                    }
                }
                scope.declare(name, *ty, stmt.span)
            }

            StmtKind::Assign { name, value } => {
                let target = scope.lookup(name).ok_or_else(|| {
                    err(
                        SemanticErrorKind::UndefinedVariable { name: name.clone() },
                        stmt.span,
                    )
                })?;
                let value_type = self.infer_type(value, scope)?;
                if !is_assignable(value, value_type, target) {
                    return Err(err(
                        SemanticErrorKind::AssignTypeMismatch {
                            name: name.clone(),
                            value_type: value_type.to_string(),
                            target_type: target.to_string(),
                        },
                        value.span,
                    ));
                }
                Ok(())
            }

            StmtKind::Output(expr) => {
                let t = self.infer_type(expr, scope)?;
                if t == TypeRef::Void {
                    return Err(err(SemanticErrorKind::OutputVoid, expr.span));
                }
                Ok(())
            }

            StmtKind::Get { ty, name } => {
                // G は宣言+入力。Void には読めない
                if *ty == TypeRef::Void {
                    return Err(err(
                        SemanticErrorKind::UnknownType {
                            name: "v (cannot read into void)".into(),
                        },
                        stmt.span,
                    ));
                }
                scope.declare(name, *ty, stmt.span)
            }

            StmtKind::Return(value) => {
                let fn_sig = current_fn
                    .ok_or_else(|| err(SemanticErrorKind::ReturnOutsideFunction, stmt.span))?;
                let (ok, got, span) = match value {
                    Some(expr) => {
                        let vt = self.infer_type(expr, scope)?;
                        (is_assignable(expr, vt, fn_sig.return_type), vt, expr.span)
                    }
                    None => (
                        fn_sig.return_type == TypeRef::Void,
                        TypeRef::Void,
                        stmt.span,
                    ),
                };
                if !ok {
                    return Err(err(
                        SemanticErrorKind::ReturnTypeMismatch {
                            expected: fn_sig.return_type.to_string(),
                            got: got.to_string(),
                        },
                        span,
                    ));
                }
                Ok(())
            }

            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.check_bool_cond(cond, scope)?;
                self.analyze_block(then_branch, scope, current_fn)?;
                if let Some(else_body) = else_branch {
                    self.analyze_block(else_body, scope, current_fn)?;
                }
                Ok(())
            }

            StmtKind::While { cond, body } => {
                self.check_bool_cond(cond, scope)?;
                self.analyze_block(body, scope, current_fn)
            }

            StmtKind::ExprStmt(expr) => {
                self.infer_type(expr, scope)?;
                Ok(())
            }
        }
    }

    fn infer_type(&self, expr: &Expr, scope: &ScopeStack) -> Result<TypeRef, SemanticError> {
        match &expr.kind {
            ExprKind::Int(_) => Ok(TypeRef::Int),
            ExprKind::Float(_) => Ok(TypeRef::Float),
            ExprKind::Str(_) => Ok(TypeRef::Str),
            ExprKind::Bool(_) => Ok(TypeRef::Bool),
            ExprKind::Ident(name) => scope.lookup(name).ok_or_else(|| {
                err(
                    SemanticErrorKind::UndefinedVariable { name: name.clone() },
                    expr.span,
                )
            }),

            ExprKind::Binary { op, lhs, rhs } => {
                let lt = self.infer_type(lhs, scope)?;
                let rt = self.infer_type(rhs, scope)?;

                // 論理演算: b & b / b | b のみ
                if op.is_logical() {
                    assert_bool(lt, lhs.span)?;
                    assert_bool(rt, rhs.span)?;
                    return Ok(TypeRef::Bool);
                }

                // 非数値の演算: s + s (連結)、s == s / b == b (比較) のみ。暗黙変換は一切しない。
                let non_numeric = |t| matches!(t, TypeRef::Str | TypeRef::Bool);
                let str_concat = *op == BinOp::Add && (lt == TypeRef::Str || rt == TypeRef::Str);
                let non_numeric_eq = *op == BinOp::Eq && (non_numeric(lt) || non_numeric(rt));
                if str_concat || non_numeric_eq {
                    if lt != rt {
                        return Err(err(
                            SemanticErrorKind::OperandTypeMismatch {
                                op: op.to_string(),
                                lhs: lt.to_string(),
                                rhs: rt.to_string(),
                            },
                            expr.span,
                        ));
                    }
                    return Ok(if *op == BinOp::Add {
                        TypeRef::Str
                    } else {
                        TypeRef::Bool
                    });
                }

                if op.is_arithmetic() || op.is_comparison() {
                    assert_numeric(lt, lhs.span)?;
                    assert_numeric(rt, rhs.span)?;
                    Ok(if op.is_comparison() {
                        TypeRef::Bool
                    } else if lt == TypeRef::Float || rt == TypeRef::Float {
                        TypeRef::Float
                    } else {
                        TypeRef::Int
                    })
                } else {
                    Err(err(
                        SemanticErrorKind::UnknownOperator { op: op.to_string() },
                        expr.span,
                    ))
                }
            }

            ExprKind::Call { name, args } => {
                let sig = self
                    .functions
                    .get(name)
                    .ok_or_else(|| {
                        err(
                            SemanticErrorKind::UndefinedFunction { name: name.clone() },
                            expr.span,
                        )
                    })?
                    .clone();
                if args.len() != sig.params.len() {
                    return Err(err(
                        SemanticErrorKind::ArgCountMismatch {
                            name: name.clone(),
                            expected: sig.params.len(),
                            got: args.len(),
                        },
                        expr.span,
                    ));
                }
                for (arg, expected) in args.iter().zip(sig.params.iter()) {
                    let at = self.infer_type(arg, scope)?;
                    if !is_assignable(arg, at, *expected) {
                        return Err(err(
                            SemanticErrorKind::ArgTypeMismatch {
                                name: name.clone(),
                                expected: expected.to_string(),
                                got: at.to_string(),
                            },
                            arg.span,
                        ));
                    }
                }
                Ok(sig.return_type)
            }

            ExprKind::Not(operand) => {
                assert_bool(self.infer_type(operand, scope)?, operand.span)?;
                Ok(TypeRef::Bool)
            }

            ExprKind::Cast { value, ty } => {
                let from = self.infer_type(value, scope)?;
                if cast_allowed(from, *ty) {
                    Ok(*ty)
                } else {
                    Err(err(
                        SemanticErrorKind::InvalidCast {
                            from: from.to_string(),
                            to: ty.to_string(),
                        },
                        expr.span,
                    ))
                }
            }
        }
    }
}

fn assert_bool(t: TypeRef, span: Span) -> Result<(), SemanticError> {
    if t == TypeRef::Bool {
        Ok(())
    } else {
        Err(err(
            SemanticErrorKind::ExpectedBool { got: t.to_string() },
            span,
        ))
    }
}

fn assert_numeric(t: TypeRef, span: Span) -> Result<(), SemanticError> {
    match t {
        TypeRef::Int | TypeRef::Float => Ok(()),
        _ => Err(err(
            SemanticErrorKind::ExpectedNumeric { got: t.to_string() },
            span,
        )),
    }
}

/// 値が target_type の変数に代入可能か判定する。
/// - 同型は許可
/// - i → f は許可（拡張）
/// - f → i は値が整数値の Float リテラル (5.0 など) に限り許可
fn is_assignable(expr: &Expr, value_type: TypeRef, target_type: TypeRef) -> bool {
    if target_type == TypeRef::Void {
        return false;
    }
    if value_type == target_type {
        return true;
    }
    if value_type == TypeRef::Int && target_type == TypeRef::Float {
        return true;
    }
    if value_type == TypeRef::Float
        && target_type == TypeRef::Int
        && let ExprKind::Float(v) = expr.kind
    {
        return v.fract() == 0.0;
    }
    false
}

/// 明示キャスト (C 値:型) で許される変換。
/// 数値同士の相互変換のみ許可。
fn cast_allowed(from: TypeRef, to: TypeRef) -> bool {
    if to == TypeRef::Void {
        return false;
    }
    if from == to {
        return true;
    }
    matches!(
        (from, to),
        (TypeRef::Int, TypeRef::Float) | (TypeRef::Float, TypeRef::Int)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Parser;
    use crate::tokenizer::Tokenizer;

    fn analyze(src: &str) -> Result<(), SemanticError> {
        let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
        let program = Parser::new(tokens).parse().expect("parse");
        SemanticAnalyzer::new().analyze(&program)
    }

    #[test]
    fn simple_var_decl_ok() {
        assert!(analyze("v:i = 5\nO v\n").is_ok());
    }

    #[test]
    fn undefined_variable() {
        let err = analyze("O v\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::UndefinedVariable { .. }
        ));
    }

    #[test]
    fn duplicate_var_in_same_scope() {
        let err = analyze("v:i = 1\nv:i = 2\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::DuplicateVariable { .. }
        ));
    }

    #[test]
    fn type_mismatch_on_assignment() {
        let err = analyze("v:b = 1\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::AssignTypeMismatch { .. }
        ));
    }

    #[test]
    fn int_promotes_to_float() {
        assert!(analyze("v:f = 5\n").is_ok());
    }

    #[test]
    fn float_literal_with_integer_value_fits_int() {
        assert!(analyze("v:i = 5.0\n").is_ok());
    }

    #[test]
    fn float_literal_with_fraction_rejected_for_int() {
        let err = analyze("v:i = 5.5\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::AssignTypeMismatch { .. }
        ));
    }

    #[test]
    fn output_void_rejected() {
        let src = "F g:v () { R\n }\nO g()\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err.kind, SemanticErrorKind::OutputVoid));
    }

    #[test]
    fn return_outside_function() {
        let err = analyze("R 1\n").unwrap_err();
        assert!(matches!(err.kind, SemanticErrorKind::ReturnOutsideFunction));
    }

    #[test]
    fn return_type_mismatch() {
        let src = "F g:i () { R\n }\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::ReturnTypeMismatch { .. }
        ));
    }

    #[test]
    fn if_condition_must_be_bool() {
        let err = analyze("I (5) { O 1\n }\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::NonBooleanCondition { .. }
        ));
    }

    #[test]
    fn while_condition_must_be_bool() {
        let err = analyze("W (5) { O 1\n }\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::NonBooleanCondition { .. }
        ));
    }

    #[test]
    fn comparison_yields_bool() {
        assert!(analyze("v:i = 5\nI (v < 10) { O v\n }\n").is_ok());
    }

    #[test]
    fn duplicate_function() {
        let src = "F g:v () { R\n }\nF g:v () { R\n }\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::DuplicateFunction { .. }
        ));
    }

    #[test]
    fn unknown_function_call() {
        let err = analyze("O h(1)\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::UndefinedFunction { .. }
        ));
    }

    #[test]
    fn arg_count_mismatch() {
        let src = "F g:i (n:i) { R n\n }\nO g(1, 2)\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::ArgCountMismatch { .. }
        ));
    }

    #[test]
    fn arg_type_mismatch() {
        let src = "F g:i (b:b) { R 0\n }\nO g(1)\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::ArgTypeMismatch { .. }
        ));
    }

    #[test]
    fn mutual_recursion_ok() {
        // f が g を呼ぶ。先に g を見ていなくても登録済みのはず。
        let src = "F f:i (n:i) { R g(n)\n }\nF g:i (n:i) { R n\n }\n";
        assert!(analyze(src).is_ok());
    }

    #[test]
    fn cast_int_to_float_ok() {
        assert!(analyze("v:i = 5\nO C v:f\n").is_ok());
    }

    #[test]
    fn cast_bool_to_int_rejected() {
        let src = "F m:v () {\n  b:b = 1 < 2\n  O C b:i\n}\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err.kind, SemanticErrorKind::InvalidCast { .. }));
    }

    #[test]
    fn shadowing_across_scopes_ok() {
        // if 内で同名宣言は OK（別スコープ）
        let src = "v:i = 1\nI (v < 5) { v:i = 2\n O v\n }\n";
        assert!(analyze(src).is_ok());
    }

    #[test]
    fn get_declares_variable() {
        let src = "F m:v () {\n  G n:i\n  O n\n}\n";
        assert!(analyze(src).is_ok());
    }

    // ---- string ------------------------------------------------------

    #[test]
    fn string_var_decl_and_output_ok() {
        assert!(analyze("s:s = \"hi\"\nO s\nO \"lit\"\n").is_ok());
    }

    #[test]
    fn string_reassign_ok() {
        assert!(analyze("s:s = \"a\"\ns = \"b\"\n").is_ok());
    }

    #[test]
    fn string_to_int_rejected() {
        let err = analyze("v:i = \"5\"\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::AssignTypeMismatch { .. }
        ));
    }

    #[test]
    fn int_to_string_rejected() {
        let err = analyze("s:s = 5\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::AssignTypeMismatch { .. }
        ));
    }

    #[test]
    fn string_to_bool_and_float_rejected() {
        assert!(matches!(
            analyze("b:b = \"x\"\n").unwrap_err().kind,
            SemanticErrorKind::AssignTypeMismatch { .. }
        ));
        assert!(matches!(
            analyze("f:f = \"x\"\n").unwrap_err().kind,
            SemanticErrorKind::AssignTypeMismatch { .. }
        ));
    }

    #[test]
    fn string_concat_ok() {
        assert!(analyze("s:s = \"a\" + \"b\" + \"c\"\nO s\n").is_ok());
    }

    #[test]
    fn string_plus_int_rejected() {
        let err = analyze("O \"a\" + 1\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::OperandTypeMismatch { .. }
        ));
        let err = analyze("O 1 + \"a\"\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::OperandTypeMismatch { .. }
        ));
    }

    #[test]
    fn string_other_arithmetic_rejected() {
        for op in ["-", "*", "/"] {
            let err = analyze(&format!("O \"a\" {op} \"b\"\n")).unwrap_err();
            assert!(
                matches!(err.kind, SemanticErrorKind::ExpectedNumeric { .. }),
                "op {op}: {err:?}"
            );
        }
    }

    #[test]
    fn string_equality_yields_bool() {
        assert!(analyze("s:s = \"a\"\nI (s == \"a\") { O 1\n }\n").is_ok());
    }

    #[test]
    fn string_equals_int_rejected() {
        let err = analyze("O \"a\" == 1\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::OperandTypeMismatch { .. }
        ));
    }

    #[test]
    fn string_ordering_rejected() {
        for op in ["<", ">"] {
            let err = analyze(&format!("O \"a\" {op} \"b\"\n")).unwrap_err();
            assert!(
                matches!(err.kind, SemanticErrorKind::ExpectedNumeric { .. }),
                "op {op}: {err:?}"
            );
        }
    }

    #[test]
    fn string_as_condition_rejected() {
        let err = analyze("I (\"a\") { O 1\n }\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::NonBooleanCondition { .. }
        ));
    }

    #[test]
    fn cast_involving_string_rejected() {
        let err = analyze("O C \"5\":i\n").unwrap_err();
        assert!(matches!(err.kind, SemanticErrorKind::InvalidCast { .. }));
        let err = analyze("v:i = 5\nO C v:s\n").unwrap_err();
        assert!(matches!(err.kind, SemanticErrorKind::InvalidCast { .. }));
    }

    #[test]
    fn string_param_and_return_ok() {
        let src = "F g:s (n:s) { R n + \"!\"\n }\nO g(\"hi\")\n";
        assert!(analyze(src).is_ok());
    }

    #[test]
    fn string_arg_type_mismatch() {
        let src = "F g:s (n:s) { R n\n }\nO g(1)\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::ArgTypeMismatch { .. }
        ));
    }

    #[test]
    fn string_return_type_mismatch() {
        let src = "F g:i () { R \"x\"\n }\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::ReturnTypeMismatch { .. }
        ));
    }

    #[test]
    fn get_string_ok() {
        assert!(analyze("F m:v () {\n  G n:s\n  O n\n}\n").is_ok());
    }

    #[test]
    fn factorial_example() {
        let src = "F f:i (n:i) {\n  I (n < 2) { R 1\n }\n  R n * f(n - 1)\n}\nF m:v () {\n  a:i = 5\n  O f(a)\n}\n";
        assert!(analyze(src).is_ok());
    }

    // ---- spans -------------------------------------------------------

    /// エラーの (行, 列) を返す
    fn pos(src: &str) -> (usize, usize) {
        let e = analyze(src).unwrap_err();
        (e.span.line, e.span.col)
    }

    #[test]
    fn display_includes_position() {
        let src = "F m:v () {\n  a:i = 1\n  b:s = a\n}\n";
        let e = analyze(src).unwrap_err();
        assert_eq!(e.to_string(), "cannot assign i to 'b' of type s at 3:9");
    }

    #[test]
    fn span_undefined_variable_in_expr() {
        // O a + x  → x
        assert_eq!(pos("a:i = 1\nO a + x\n"), (2, 7));
    }

    #[test]
    fn span_undefined_assign_target() {
        assert_eq!(pos("  x = 1\n"), (1, 3));
    }

    #[test]
    fn span_assign_mismatch_points_at_value() {
        // v = "s" → 値の位置
        assert_eq!(pos("v:i = 1\nv = \"s\"\n"), (2, 5));
    }

    #[test]
    fn span_arg_type_mismatch_points_at_arg() {
        assert_eq!(pos("F g:i (a:i, b:s) { R a\n }\nO g(1, 2)\n"), (3, 8));
    }

    #[test]
    fn span_arg_count_and_undefined_function_point_at_call() {
        assert_eq!(pos("F g:i (a:i) { R a\n }\nO 1 + g()\n"), (3, 7));
        assert_eq!(pos("O h(1)\n"), (1, 3));
    }

    #[test]
    fn span_operand_type_mismatch_points_at_operator() {
        assert_eq!(pos("O \"a\" + 1\n"), (1, 7));
        assert_eq!(pos("O 1 == \"a\"\n"), (1, 5));
    }

    #[test]
    fn span_expected_numeric_points_at_offending_operand() {
        assert_eq!(pos("s:s = \"a\"\nO 1 * s\n"), (2, 7));
        assert_eq!(pos("s:s = \"a\"\nO s * 1\n"), (2, 3));
    }

    #[test]
    fn span_duplicates() {
        assert_eq!(pos("v:i = 1\n v:i = 2\n"), (2, 2));
        assert_eq!(pos("F g:i (a:i, a:i) { R a\n }\n"), (1, 13));
        assert_eq!(pos("F g:v () { R\n }\nF g:v () { R\n }\n"), (3, 1));
        assert_eq!(pos("F g:i (a:i) {\n  a:i = 2\n  R a\n}\n"), (2, 3));
    }

    #[test]
    fn span_return_errors() {
        // 2 つ目の関数の中のエラーも正しい行を指す
        assert_eq!(
            pos("F f:i () { R 1\n }\nF g:i () {\n  R \"x\"\n}\n"),
            (4, 5)
        );
        // bare R は R 自体
        assert_eq!(pos("F g:i () {\n  R\n}\n"), (2, 3));
        assert_eq!(pos("\n  R 1\n"), (2, 3));
    }

    #[test]
    fn span_condition_output_cast_get() {
        assert_eq!(pos("I (5) { O 1\n }\n"), (1, 4));
        assert_eq!(pos("F g:v () { R\n }\nO g()\n"), (3, 3));
        assert_eq!(pos("O C \"5\":i\n"), (1, 3));
        assert_eq!(pos("x:i = 1\nG n:v\n"), (2, 1));
    }

    #[test]
    fn span_inside_nested_blocks() {
        let src = "F m:v () {\n  i:i = 0\n  W (i < 3) {\n    I (i == 1) {\n      O y\n    }\n    i = i + 1\n  }\n}\n";
        assert_eq!(pos(src), (5, 9));
    }

    #[test]
    fn bool_literals_ok() {
        assert!(analyze("t:b = Y\nt = N\nI (t) { O t\n }\nW (N) { O 1\n }\n").is_ok());
    }

    #[test]
    fn bool_equality_yields_bool() {
        assert!(analyze("t:b = Y == N\nu:b = (1 < 2) == t\n").is_ok());
    }

    #[test]
    fn bool_equality_with_other_type_rejected() {
        for src in [
            "O Y == 1\n",
            "O 1 == N\n",
            "O Y == \"Y\"\n",
            "O \"Y\" == Y\n",
        ] {
            let err = analyze(src).unwrap_err();
            assert!(
                matches!(err.kind, SemanticErrorKind::OperandTypeMismatch { .. }),
                "{src:?}: {err}"
            );
        }
    }

    #[test]
    fn bool_arithmetic_and_ordering_rejected() {
        for src in ["O Y + 1\n", "O Y - N\n", "O Y < N\n", "O 1 > N\n"] {
            let err = analyze(src).unwrap_err();
            assert!(
                matches!(err.kind, SemanticErrorKind::ExpectedNumeric { .. }),
                "{src:?}: {err}"
            );
        }
        // s + b は文字列連結の型不一致
        let err = analyze("O \"a\" + Y\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::OperandTypeMismatch { .. }
        ));
    }

    #[test]
    fn bool_not_assignable_to_numbers() {
        for src in ["x:i = Y\n", "x:f = N\n", "x:s = Y\n"] {
            let err = analyze(src).unwrap_err();
            assert!(
                matches!(err.kind, SemanticErrorKind::AssignTypeMismatch { .. }),
                "{src:?}"
            );
        }
    }

    #[test]
    fn cast_bool_literal_rejected() {
        let err = analyze("O C Y:i\n").unwrap_err();
        assert!(matches!(err.kind, SemanticErrorKind::InvalidCast { .. }));
    }

    #[test]
    fn get_bool_ok() {
        assert!(analyze("G g:b\nI (g) { O 1\n }\n").is_ok());
    }

    #[test]
    fn logical_operators_yield_bool() {
        let src =
            "t:b = Y & N\nu:b = t | !t\nI (1 < 2 & !(3 == 4)) { O t\n }\nW (N | N) { O 1\n }\n";
        assert!(analyze(src).is_ok());
    }

    #[test]
    fn logical_operands_must_be_bool() {
        for (src, col) in [
            ("O Y & 1\n", 7),
            ("O 1 | Y\n", 3),
            ("O \"a\" & Y\n", 3),
            ("O Y | 1.5\n", 7),
            ("O !1\n", 4),
            ("O !\"\"\n", 4),
        ] {
            let err = analyze(src).unwrap_err();
            assert!(
                matches!(err.kind, SemanticErrorKind::ExpectedBool { .. }),
                "{src:?}: {err}"
            );
            assert_eq!(err.span, Span::new(1, col), "{src:?}");
        }
    }

    #[test]
    fn logical_result_not_numeric() {
        let err = analyze("O (Y & N) + 1\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::ExpectedNumeric { .. }
        ));
        let err = analyze("x:i = !Y\n").unwrap_err();
        assert!(matches!(
            err.kind,
            SemanticErrorKind::AssignTypeMismatch { .. }
        ));
    }

    #[test]
    fn expected_bool_message() {
        let e = analyze("O Y & 1\n").unwrap_err();
        assert_eq!(e.to_string(), "expected boolean type, got i at 1:7");
    }
}
