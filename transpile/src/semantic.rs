use std::collections::HashMap;

use crate::ast::{BinOp, Expr, Function, Program, Stmt, TypeRef};
use crate::error::SemanticError;

#[derive(Debug, Clone, PartialEq, Eq)]
struct FunctionSig {
    params: Vec<TypeRef>,
    return_type: TypeRef,
}

#[derive(Default)]
pub struct SemanticAnalyzer {
    functions: HashMap<String, FunctionSig>,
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

    fn declare(&mut self, name: &str, ty: TypeRef) -> Result<(), SemanticError> {
        let top = self
            .scopes
            .last_mut()
            .expect("declare called with empty scope stack");
        if top.contains_key(name) {
            return Err(SemanticError::DuplicateVariable {
                name: name.to_string(),
            });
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
            return Err(SemanticError::DuplicateFunction {
                name: fn_def.name.clone(),
            });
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
            scope.declare(&p.name, p.ty)?;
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
            return Err(SemanticError::NonBooleanCondition {
                got: ct.to_string(),
            });
        }
        Ok(())
    }

    fn analyze_stmt(
        &self,
        stmt: &Stmt,
        scope: &mut ScopeStack,
        current_fn: Option<&FunctionSig>,
    ) -> Result<(), SemanticError> {
        match stmt {
            Stmt::VarDecl { ty, name, init } => {
                if let Some(expr) = init {
                    let value_type = self.infer_type(expr, scope)?;
                    if !is_assignable(expr, value_type, *ty) {
                        return Err(SemanticError::AssignTypeMismatch {
                            name: name.clone(),
                            value_type: value_type.to_string(),
                            target_type: ty.to_string(),
                        });
                    }
                }
                scope.declare(name, *ty)?;
                Ok(())
            }

            Stmt::Assign { name, value } => {
                let target = scope.lookup(name).ok_or_else(|| {
                    SemanticError::UndefinedVariable {
                        name: name.clone(),
                    }
                })?;
                let value_type = self.infer_type(value, scope)?;
                if !is_assignable(value, value_type, target) {
                    return Err(SemanticError::AssignTypeMismatch {
                        name: name.clone(),
                        value_type: value_type.to_string(),
                        target_type: target.to_string(),
                    });
                }
                Ok(())
            }

            Stmt::Output(expr) => {
                let t = self.infer_type(expr, scope)?;
                if t == TypeRef::Void {
                    return Err(SemanticError::OutputVoid);
                }
                Ok(())
            }

            Stmt::Get { ty, name } => {
                // G は宣言+入力。Void には読めない
                if *ty == TypeRef::Void {
                    return Err(SemanticError::UnknownType {
                        name: "v (cannot read into void)".into(),
                    });
                }
                scope.declare(name, *ty)
            }

            Stmt::Return(value) => {
                let fn_sig = current_fn.ok_or(SemanticError::ReturnOutsideFunction)?;
                let (ok, got) = match value {
                    Some(expr) => {
                        let vt = self.infer_type(expr, scope)?;
                        (is_assignable(expr, vt, fn_sig.return_type), vt)
                    }
                    None => (fn_sig.return_type == TypeRef::Void, TypeRef::Void),
                };
                if !ok {
                    return Err(SemanticError::ReturnTypeMismatch {
                        expected: fn_sig.return_type.to_string(),
                        got: got.to_string(),
                    });
                }
                Ok(())
            }

            Stmt::If {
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

            Stmt::While { cond, body } => {
                self.check_bool_cond(cond, scope)?;
                self.analyze_block(body, scope, current_fn)
            }

            Stmt::ExprStmt(expr) => {
                self.infer_type(expr, scope)?;
                Ok(())
            }
        }
    }

    fn infer_type(&self, expr: &Expr, scope: &ScopeStack) -> Result<TypeRef, SemanticError> {
        match expr {
            Expr::Int(_) => Ok(TypeRef::Int),
            Expr::Float(_) => Ok(TypeRef::Float),
            Expr::Str(_) => Ok(TypeRef::Str),
            Expr::Ident(name) => scope.lookup(name).ok_or_else(|| {
                SemanticError::UndefinedVariable {
                    name: name.clone(),
                }
            }),

            Expr::Binary { op, lhs, rhs } => {
                let lt = self.infer_type(lhs, scope)?;
                let rt = self.infer_type(rhs, scope)?;

                // 文字列演算: s + s (連結) と s == s (比較) のみ。暗黙変換は一切しない。
                if matches!(op, BinOp::Add | BinOp::Eq)
                    && (lt == TypeRef::Str || rt == TypeRef::Str)
                {
                    if lt != rt {
                        return Err(SemanticError::OperandTypeMismatch {
                            op: op.to_string(),
                            lhs: lt.to_string(),
                            rhs: rt.to_string(),
                        });
                    }
                    return Ok(if *op == BinOp::Add {
                        TypeRef::Str
                    } else {
                        TypeRef::Bool
                    });
                }

                if op.is_arithmetic() {
                    assert_numeric(lt)?;
                    assert_numeric(rt)?;
                    Ok(if lt == TypeRef::Float || rt == TypeRef::Float {
                        TypeRef::Float
                    } else {
                        TypeRef::Int
                    })
                } else if op.is_comparison() {
                    assert_numeric(lt)?;
                    assert_numeric(rt)?;
                    Ok(TypeRef::Bool)
                } else {
                    Err(SemanticError::UnknownOperator { op: op.to_string() })
                }
            }

            Expr::Call { name, args } => {
                let sig = self
                    .functions
                    .get(name)
                    .ok_or_else(|| SemanticError::UndefinedFunction {
                        name: name.clone(),
                    })?
                    .clone();
                if args.len() != sig.params.len() {
                    return Err(SemanticError::ArgCountMismatch {
                        name: name.clone(),
                        expected: sig.params.len(),
                        got: args.len(),
                    });
                }
                for (arg, expected) in args.iter().zip(sig.params.iter()) {
                    let at = self.infer_type(arg, scope)?;
                    if !is_assignable(arg, at, *expected) {
                        return Err(SemanticError::ArgTypeMismatch {
                            name: name.clone(),
                            expected: expected.to_string(),
                            got: at.to_string(),
                        });
                    }
                }
                Ok(sig.return_type)
            }

            Expr::Cast { value, ty } => {
                let from = self.infer_type(value, scope)?;
                if cast_allowed(from, *ty) {
                    Ok(*ty)
                } else {
                    Err(SemanticError::InvalidCast {
                        from: from.to_string(),
                        to: ty.to_string(),
                    })
                }
            }
        }
    }
}

fn assert_numeric(t: TypeRef) -> Result<(), SemanticError> {
    match t {
        TypeRef::Int | TypeRef::Float => Ok(()),
        _ => Err(SemanticError::ExpectedNumeric { got: t.to_string() }),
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
        && let Expr::Float(v) = expr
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
        assert!(matches!(err, SemanticError::UndefinedVariable { .. }));
    }

    #[test]
    fn duplicate_var_in_same_scope() {
        let err = analyze("v:i = 1\nv:i = 2\n").unwrap_err();
        assert!(matches!(err, SemanticError::DuplicateVariable { .. }));
    }

    #[test]
    fn type_mismatch_on_assignment() {
        let err = analyze("v:b = 1\n").unwrap_err();
        assert!(matches!(err, SemanticError::AssignTypeMismatch { .. }));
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
        assert!(matches!(err, SemanticError::AssignTypeMismatch { .. }));
    }

    #[test]
    fn output_void_rejected() {
        let src = "F g:v () { R\n }\nO g()\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err, SemanticError::OutputVoid));
    }

    #[test]
    fn return_outside_function() {
        let err = analyze("R 1\n").unwrap_err();
        assert!(matches!(err, SemanticError::ReturnOutsideFunction));
    }

    #[test]
    fn return_type_mismatch() {
        let src = "F g:i () { R\n }\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err, SemanticError::ReturnTypeMismatch { .. }));
    }

    #[test]
    fn if_condition_must_be_bool() {
        let err = analyze("I (5) { O 1\n }\n").unwrap_err();
        assert!(matches!(err, SemanticError::NonBooleanCondition { .. }));
    }

    #[test]
    fn while_condition_must_be_bool() {
        let err = analyze("W (5) { O 1\n }\n").unwrap_err();
        assert!(matches!(err, SemanticError::NonBooleanCondition { .. }));
    }

    #[test]
    fn comparison_yields_bool() {
        assert!(analyze("v:i = 5\nI (v < 10) { O v\n }\n").is_ok());
    }

    #[test]
    fn duplicate_function() {
        let src = "F g:v () { R\n }\nF g:v () { R\n }\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err, SemanticError::DuplicateFunction { .. }));
    }

    #[test]
    fn unknown_function_call() {
        let err = analyze("O h(1)\n").unwrap_err();
        assert!(matches!(err, SemanticError::UndefinedFunction { .. }));
    }

    #[test]
    fn arg_count_mismatch() {
        let src = "F g:i (n:i) { R n\n }\nO g(1, 2)\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err, SemanticError::ArgCountMismatch { .. }));
    }

    #[test]
    fn arg_type_mismatch() {
        let src = "F g:i (b:b) { R 0\n }\nO g(1)\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err, SemanticError::ArgTypeMismatch { .. }));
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
        assert!(matches!(err, SemanticError::InvalidCast { .. }));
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
        assert!(matches!(err, SemanticError::AssignTypeMismatch { .. }));
    }

    #[test]
    fn int_to_string_rejected() {
        let err = analyze("s:s = 5\n").unwrap_err();
        assert!(matches!(err, SemanticError::AssignTypeMismatch { .. }));
    }

    #[test]
    fn string_to_bool_and_float_rejected() {
        assert!(matches!(
            analyze("b:b = \"x\"\n").unwrap_err(),
            SemanticError::AssignTypeMismatch { .. }
        ));
        assert!(matches!(
            analyze("f:f = \"x\"\n").unwrap_err(),
            SemanticError::AssignTypeMismatch { .. }
        ));
    }

    #[test]
    fn string_concat_ok() {
        assert!(analyze("s:s = \"a\" + \"b\" + \"c\"\nO s\n").is_ok());
    }

    #[test]
    fn string_plus_int_rejected() {
        let err = analyze("O \"a\" + 1\n").unwrap_err();
        assert!(matches!(err, SemanticError::OperandTypeMismatch { .. }));
        let err = analyze("O 1 + \"a\"\n").unwrap_err();
        assert!(matches!(err, SemanticError::OperandTypeMismatch { .. }));
    }

    #[test]
    fn string_other_arithmetic_rejected() {
        for op in ["-", "*", "/"] {
            let err = analyze(&format!("O \"a\" {op} \"b\"\n")).unwrap_err();
            assert!(
                matches!(err, SemanticError::ExpectedNumeric { .. }),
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
        assert!(matches!(err, SemanticError::OperandTypeMismatch { .. }));
    }

    #[test]
    fn string_ordering_rejected() {
        for op in ["<", ">"] {
            let err = analyze(&format!("O \"a\" {op} \"b\"\n")).unwrap_err();
            assert!(
                matches!(err, SemanticError::ExpectedNumeric { .. }),
                "op {op}: {err:?}"
            );
        }
    }

    #[test]
    fn string_as_condition_rejected() {
        let err = analyze("I (\"a\") { O 1\n }\n").unwrap_err();
        assert!(matches!(err, SemanticError::NonBooleanCondition { .. }));
    }

    #[test]
    fn cast_involving_string_rejected() {
        let err = analyze("O C \"5\":i\n").unwrap_err();
        assert!(matches!(err, SemanticError::InvalidCast { .. }));
        let err = analyze("v:i = 5\nO C v:s\n").unwrap_err();
        assert!(matches!(err, SemanticError::InvalidCast { .. }));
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
        assert!(matches!(err, SemanticError::ArgTypeMismatch { .. }));
    }

    #[test]
    fn string_return_type_mismatch() {
        let src = "F g:i () { R \"x\"\n }\n";
        let err = analyze(src).unwrap_err();
        assert!(matches!(err, SemanticError::ReturnTypeMismatch { .. }));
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
}
