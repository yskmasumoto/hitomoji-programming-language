use std::collections::HashMap;

use crate::ast::{BinOp, Expr, Function, Param, Program, Stmt, TypeRef};

pub fn emit_c(program: &Program) -> String {
    let mut e = Emitter::new(program);
    e.emit_program(program);
    e.out
}

#[derive(Clone)]
struct FunctionSig {
    return_type: TypeRef,
}

struct Emitter {
    out: String,
    indent: usize,
    functions: HashMap<String, FunctionSig>,
    scopes: Vec<HashMap<String, TypeRef>>,
    /// `int main(void)` 本体を吐いている間は `R` (Stmt::Return(None)) を `return 0;` に置き換える
    in_main: bool,
}

impl Emitter {
    fn new(program: &Program) -> Self {
        let mut functions = HashMap::new();
        for f in &program.functions {
            functions.insert(
                f.name.clone(),
                FunctionSig {
                    return_type: f.return_type,
                },
            );
        }
        Self {
            out: String::new(),
            indent: 0,
            functions,
            scopes: Vec::new(),
            in_main: false,
        }
    }

    // ---- top level ---------------------------------------------------

    fn emit_program(&mut self, p: &Program) {
        self.writeln("#include <stdio.h>");
        self.writeln("#include <stdint.h>");
        self.writeln("#include <stdbool.h>");
        self.writeln("");

        // ユーザ関数の前方宣言（相互再帰対応）。m はスキップ（main として後で吐く）。
        let user_fns: Vec<&Function> = p.functions.iter().filter(|f| f.name != "m").collect();
        if !user_fns.is_empty() {
            for f in &user_fns {
                self.writeln(&format!("{};", function_signature(f)));
            }
            self.writeln("");
        }

        // 関数本体
        for f in &user_fns {
            self.emit_function(f);
            self.writeln("");
        }

        // main
        self.emit_main(p);
    }

    fn emit_function(&mut self, f: &Function) {
        self.writeln(&format!("{} {{", function_signature(f)));
        self.indent += 1;
        self.enter_scope();
        for p in &f.params {
            self.declare_var(&p.name, p.ty);
        }
        for stmt in &f.body {
            self.emit_stmt(stmt);
        }
        self.leave_scope();
        self.indent -= 1;
        self.writeln("}");
    }

    fn emit_main(&mut self, p: &Program) {
        self.writeln("int main(void) {");
        self.indent += 1;
        self.enter_scope();
        self.in_main = true;

        for stmt in &p.statements {
            self.emit_stmt(stmt);
        }
        if let Some(m) = p.functions.iter().find(|f| f.name == "m") {
            for stmt in &m.body {
                self.emit_stmt(stmt);
            }
        }
        self.writeln_indent("return 0;");

        self.in_main = false;
        self.leave_scope();
        self.indent -= 1;
        self.writeln("}");
    }

    // ---- statements --------------------------------------------------

    fn emit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::VarDecl { ty, name, init } => {
                let c = c_type(*ty);
                let line = match init {
                    Some(expr) => format!("{c} {name} = {};", self.emit_expr(expr)),
                    None => format!("{c} {name};"),
                };
                self.writeln_indent(&line);
                self.declare_var(name, *ty);
            }

            Stmt::Assign { name, value } => {
                let line = format!("{name} = {};", self.emit_expr(value));
                self.writeln_indent(&line);
            }

            Stmt::Output(expr) => {
                let ty = self.infer_type(expr);
                let e = self.emit_expr(expr);
                let line = match ty {
                    TypeRef::Int => format!(r#"printf("%lld\n", (long long)({e}));"#),
                    TypeRef::Float => format!(r#"printf("%g\n", (double)({e}));"#),
                    TypeRef::Bool => {
                        format!(r#"printf("%s\n", ({e}) ? "true" : "false");"#)
                    }
                    TypeRef::Str => format!(r#"printf("%s\n", {e});"#),
                    TypeRef::Void => unreachable!("Output(void) rejected by semantic analysis"),
                };
                self.writeln_indent(&line);
            }

            Stmt::Get { ty, name } => {
                self.writeln_indent(&format!("{} {name};", c_type(*ty)));
                match ty {
                    TypeRef::Int => {
                        // %lld + 一旦 long long に読んで int64_t に格納（環境差吸収）
                        self.writeln_indent(&format!(
                            "{{ long long _h1_tmp; scanf(\"%lld\", &_h1_tmp); {name} = (int64_t)_h1_tmp; }}"
                        ));
                    }
                    TypeRef::Float => {
                        self.writeln_indent(&format!("scanf(\"%lf\", &{name});"));
                    }
                    TypeRef::Bool | TypeRef::Str | TypeRef::Void => {
                        // セマンティック側で許可されている型は i/f のみを想定
                        // それ以外は明示エラー
                        self.writeln_indent(&format!(
                            "#error \"G is only supported for 'i' and 'f' types (got {ty})\""
                        ));
                    }
                }
                self.declare_var(name, *ty);
            }

            Stmt::Return(value) => {
                let line = match value {
                    Some(expr) => format!("return {};", self.emit_expr(expr)),
                    None if self.in_main => "return 0;".to_string(),
                    None => "return;".to_string(),
                };
                self.writeln_indent(&line);
            }

            Stmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.emit_expr(cond);
                self.writeln_indent(&format!("if ({c}) {{"));
                self.indent += 1;
                self.enter_scope();
                for s in then_branch {
                    self.emit_stmt(s);
                }
                self.leave_scope();
                self.indent -= 1;
                if let Some(eb) = else_branch {
                    self.writeln_indent("} else {");
                    self.indent += 1;
                    self.enter_scope();
                    for s in eb {
                        self.emit_stmt(s);
                    }
                    self.leave_scope();
                    self.indent -= 1;
                }
                self.writeln_indent("}");
            }

            Stmt::While { cond, body } => {
                let c = self.emit_expr(cond);
                self.writeln_indent(&format!("while ({c}) {{"));
                self.indent += 1;
                self.enter_scope();
                for s in body {
                    self.emit_stmt(s);
                }
                self.leave_scope();
                self.indent -= 1;
                self.writeln_indent("}");
            }

            Stmt::ExprStmt(expr) => {
                let e = self.emit_expr(expr);
                self.writeln_indent(&format!("(void){e};"));
            }
        }
    }

    // ---- expressions -------------------------------------------------

    fn emit_expr(&self, expr: &Expr) -> String {
        match expr {
            Expr::Int(v) => format!("INT64_C({v})"),
            Expr::Float(v) => format_float_literal(*v),
            Expr::Ident(name) => name.clone(),
            Expr::Binary { op, lhs, rhs } => {
                format!(
                    "({} {} {})",
                    self.emit_expr(lhs),
                    c_binop(*op),
                    self.emit_expr(rhs)
                )
            }
            Expr::Call { name, args } => {
                let parts: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                format!("{name}({})", parts.join(", "))
            }
            Expr::Cast { value, ty } => {
                format!("(({})({}))", c_type(*ty), self.emit_expr(value))
            }
        }
    }

    // ---- type inference (codegen 内の軽量版) -------------------------

    fn infer_type(&self, expr: &Expr) -> TypeRef {
        match expr {
            Expr::Int(_) => TypeRef::Int,
            Expr::Float(_) => TypeRef::Float,
            Expr::Ident(name) => self
                .lookup(name)
                .expect("variable type must exist after semantic analysis"),
            Expr::Binary { op, lhs, rhs } => {
                if op.is_comparison() {
                    TypeRef::Bool
                } else {
                    let lt = self.infer_type(lhs);
                    let rt = self.infer_type(rhs);
                    if lt == TypeRef::Float || rt == TypeRef::Float {
                        TypeRef::Float
                    } else {
                        TypeRef::Int
                    }
                }
            }
            Expr::Call { name, .. } => {
                self.functions
                    .get(name)
                    .expect("function must exist after semantic analysis")
                    .return_type
            }
            Expr::Cast { ty, .. } => *ty,
        }
    }

    // ---- scope -------------------------------------------------------

    fn lookup(&self, name: &str) -> Option<TypeRef> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(*t);
            }
        }
        None
    }

    fn declare_var(&mut self, name: &str, ty: TypeRef) {
        self.scopes
            .last_mut()
            .expect("declare called with empty scope stack")
            .insert(name.to_string(), ty);
    }

    fn enter_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    // ---- output helpers ----------------------------------------------

    fn writeln(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn writeln_indent(&mut self, s: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }
}

fn function_signature(f: &Function) -> String {
    let ret = c_type(f.return_type);
    let params = if f.params.is_empty() {
        "void".to_string()
    } else {
        f.params
            .iter()
            .map(|Param { name, ty }| format!("{} {name}", c_type(*ty)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("{ret} {}({params})", f.name)
}

fn c_type(t: TypeRef) -> &'static str {
    match t {
        TypeRef::Int => "int64_t",
        TypeRef::Float => "double",
        TypeRef::Bool => "bool",
        TypeRef::Void => "void",
        TypeRef::Str => "const char*",
    }
}

fn c_binop(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Lt => "<",
        BinOp::Gt => ">",
        BinOp::Eq => "==",
    }
}

/// Float リテラルを必ず小数点込みで表示する（"5" は int リテラルとみなされうるため）。
fn format_float_literal(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') || s.contains("inf") || s.contains("nan")
    {
        s
    } else {
        format!("{s}.0")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Parser;
    use crate::semantic::SemanticAnalyzer;
    use crate::tokenizer::Tokenizer;

    fn to_c(src: &str) -> String {
        let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
        let program = Parser::new(tokens).parse().expect("parse");
        SemanticAnalyzer::new()
            .analyze(&program)
            .expect("semantic");
        emit_c(&program)
    }

    #[test]
    fn emits_standard_includes() {
        let out = to_c("v:i = 5\n");
        assert!(out.contains("#include <stdio.h>"));
        assert!(out.contains("#include <stdint.h>"));
        assert!(out.contains("#include <stdbool.h>"));
    }

    #[test]
    fn synthesizes_main_for_top_level_statements() {
        let out = to_c("v:i = 5\nO v\n");
        assert!(out.contains("int main(void)"));
        assert!(out.contains("int64_t v = INT64_C(5);"));
        assert!(out.contains(r#"printf("%lld\n", (long long)(v));"#));
        assert!(out.contains("return 0;"));
    }

    #[test]
    fn m_function_becomes_main() {
        let out = to_c("F m:v () { v:i = 5\n O v\n }\n");
        assert!(out.contains("int main(void)"));
        assert!(!out.contains("void m("));
    }

    #[test]
    fn user_function_with_forward_decl() {
        let out = to_c("F f:i (n:i) { R n\n }\nF m:v () { O f(3)\n }\n");
        // 前方宣言が main より前に出ている
        let fwd = out.find("int64_t f(int64_t n);").expect("forward decl");
        let main = out.find("int main(void)").expect("main");
        assert!(fwd < main, "forward declaration must precede main");
    }

    #[test]
    fn binary_arithmetic_with_precedence() {
        let out = to_c("O 1 + 2 * 3\n");
        assert!(out.contains("(INT64_C(1) + (INT64_C(2) * INT64_C(3)))"));
    }

    #[test]
    fn comparison_yields_bool_printf() {
        let out = to_c("O 1 < 2\n");
        assert!(out.contains(r#"? "true" : "false""#));
    }

    #[test]
    fn float_literal_emits_with_dot() {
        assert_eq!(format_float_literal(5.0), "5.0");
        assert_eq!(format_float_literal(2.5), "2.5");
        assert_eq!(format_float_literal(0.0), "0.0");
    }

    #[test]
    fn get_emits_scanf() {
        let out = to_c("F m:v () { G n:i\n O n\n }\n");
        assert!(out.contains("scanf(\"%lld\""));
    }

    #[test]
    fn cast_expression() {
        let out = to_c("v:i = 5\nO C v:f\n");
        assert!(out.contains("((double)(v))"));
        // float なので printf format も %g
        assert!(out.contains("%g"));
    }

    #[test]
    fn if_else_emits_braces() {
        let out = to_c("F m:v () { I (1 < 2) { O 1\n } E { O 2\n }\n }\n");
        assert!(out.contains("if (") && out.contains("} else {"));
    }

    #[test]
    fn while_loop_emits() {
        let out = to_c("F m:v () { i:i = 0\n W (i < 3) { O i\n i = i + 1\n }\n }\n");
        assert!(out.contains("while ("));
    }

    #[test]
    fn return_in_main_uses_zero() {
        // m の中の bare `R` は `return 0;` になる
        let out = to_c("F m:v () { R\n }\n");
        // 最後の return 0 は常に吐かれるが、bare R も同じ形に
        let count = out.matches("return 0;").count();
        assert!(count >= 1);
        assert!(!out.contains("return;"));
    }
}
