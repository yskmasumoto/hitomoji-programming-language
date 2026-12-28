use std::cell::Cell;
use std::collections::HashMap;

use crate::ast::{BinOp, Expr, ExprKind, Function, Param, Program, Stmt, StmtKind, TypeRef};

pub fn emit_c(program: &Program) -> String {
    let mut e = Emitter::new(program);
    e.emit_program(program);
    e.out
}

#[derive(Clone)]
struct FunctionSig {
    return_type: TypeRef,
}

/// 生成 C が必要とするランタイム機能。本体を吐きながら記録し、最後にヘッダ部を組み立てる。
/// 文字列を使わないプログラムの出力を一切変えないため、必要なものだけを出力する。
#[derive(Default)]
struct RuntimeNeeds {
    strcmp: Cell<bool>,
    concat: Cell<bool>,
    read_line: Cell<bool>,
    read_bool: Cell<bool>,
}

struct Emitter {
    out: String,
    indent: usize,
    functions: HashMap<String, FunctionSig>,
    scopes: Vec<HashMap<String, TypeRef>>,
    /// `int main(void)` 本体を吐いている間は `R` (Stmt::Return(None)) を `return 0;` に置き換える
    in_main: bool,
    needs: RuntimeNeeds,
}

const H1_OOM_HELPER: &str = r#"static void h1_oom(void) {
    fputs("h1: out of memory\n", stderr);
    exit(1);
}
"#;

const H1_CONCAT_HELPER: &str = r#"static const char* h1_concat(const char* a, const char* b) {
    size_t la = strlen(a);
    size_t lb = strlen(b);
    if (lb > SIZE_MAX - la - 1) h1_oom();
    char* r = (char*)malloc(la + lb + 1);
    if (r == NULL) h1_oom();
    memcpy(r, a, la);
    memcpy(r + la, b, lb + 1);
    return r;
}
"#;

const H1_READ_LINE_HELPER: &str = r#"static const char* h1_read_line(void) {
    size_t cap = 64;
    size_t len = 0;
    char* buf = (char*)malloc(cap);
    if (buf == NULL) h1_oom();
    int c;
    while ((c = getc(stdin)) != EOF && c != '\n') {
        if (len + 1 >= cap) {
            if (cap > SIZE_MAX / 2) h1_oom();
            cap *= 2;
            char* nb = (char*)realloc(buf, cap);
            if (nb == NULL) h1_oom();
            buf = nb;
        }
        buf[len++] = (char)c;
    }
    if (len > 0 && buf[len - 1] == '\r') len--;
    buf[len] = '\0';
    return buf;
}
"#;

/// `G n:b`: 1 行読んで "true" / "false" のみ受理。それ以外 (EOF 含む) は実行時エラーで終了コード 1。
const H1_READ_BOOL_HELPER: &str = r#"static bool h1_read_bool(void) {
    const char* s = h1_read_line();
    if (strcmp(s, "true") == 0) return true;
    if (strcmp(s, "false") == 0) return false;
    if (s[0] == '\0' && feof(stdin)) {
        fputs("h1: G expected 'true' or 'false', got end of input\n", stderr);
    } else {
        fprintf(stderr, "h1: G expected 'true' or 'false', got \"%s\"\n", s);
    }
    exit(1);
}
"#;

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
            needs: RuntimeNeeds::default(),
        }
    }

    // ---- top level ---------------------------------------------------

    fn emit_program(&mut self, p: &Program) {
        // 本体を先に生成し、その過程で判明したランタイム依存からヘッダ部を組み立てる
        self.emit_body(p);
        let body = std::mem::take(&mut self.out);
        self.emit_prelude();
        self.out.push_str(&body);
    }

    fn emit_prelude(&mut self) {
        let concat = self.needs.concat.get();
        let read_bool = self.needs.read_bool.get();
        let read_line = self.needs.read_line.get() || read_bool;
        let heap = concat || read_line;
        let string_h = concat || read_bool || self.needs.strcmp.get();

        self.writeln("#include <stdio.h>");
        self.writeln("#include <stdint.h>");
        self.writeln("#include <stdbool.h>");
        if heap {
            self.writeln("#include <stdlib.h>");
        }
        if string_h {
            self.writeln("#include <string.h>");
        }
        self.writeln("");

        if heap {
            self.writeln(H1_OOM_HELPER);
        }
        if concat {
            self.writeln(H1_CONCAT_HELPER);
        }
        if read_line {
            self.writeln(H1_READ_LINE_HELPER);
        }
        if read_bool {
            self.writeln(H1_READ_BOOL_HELPER);
        }
    }

    fn emit_body(&mut self, p: &Program) {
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
        match &stmt.kind {
            StmtKind::VarDecl { ty, name, init } => {
                let c = c_type(*ty);
                let line = match init {
                    Some(expr) => format!("{c} {name} = {};", self.emit_expr(expr)),
                    // 未初期化のポインタを printf/strcmp に渡すと即 UB なので空文字列で初期化
                    None if *ty == TypeRef::Str => format!("{c} {name} = \"\";"),
                    // 未初期化の bool を読むのは UB なので false で初期化
                    None if *ty == TypeRef::Bool => format!("{c} {name} = false;"),
                    None => format!("{c} {name};"),
                };
                self.writeln_indent(&line);
                self.declare_var(name, *ty);
            }

            StmtKind::Assign { name, value } => {
                let line = format!("{name} = {};", self.emit_expr(value));
                self.writeln_indent(&line);
            }

            StmtKind::Output(expr) => {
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

            StmtKind::Get { ty, name } => {
                if *ty == TypeRef::Str {
                    self.needs.read_line.set(true);
                    self.writeln_indent(&format!("{} {name} = h1_read_line();", c_type(*ty)));
                    self.declare_var(name, *ty);
                    return;
                }
                if *ty == TypeRef::Bool {
                    self.needs.read_bool.set(true);
                    self.writeln_indent(&format!("{} {name} = h1_read_bool();", c_type(*ty)));
                    self.declare_var(name, *ty);
                    return;
                }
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
                    TypeRef::Str | TypeRef::Bool => unreachable!("handled above"),
                    TypeRef::Void => unreachable!("G into void rejected by semantic analysis"),
                }
                self.declare_var(name, *ty);
            }

            StmtKind::Return(value) => {
                let line = match value {
                    Some(expr) => format!("return {};", self.emit_expr(expr)),
                    None if self.in_main => "return 0;".to_string(),
                    None => "return;".to_string(),
                };
                self.writeln_indent(&line);
            }

            StmtKind::If {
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

            StmtKind::While { cond, body } => {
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

            StmtKind::ExprStmt(expr) => {
                let e = self.emit_expr(expr);
                self.writeln_indent(&format!("(void){e};"));
            }
        }
    }

    // ---- expressions -------------------------------------------------

    fn emit_expr(&self, expr: &Expr) -> String {
        match &expr.kind {
            ExprKind::Int(v) => format!("INT64_C({v})"),
            ExprKind::Float(v) => format_float_literal(*v),
            ExprKind::Str(s) => escape_c_string(s),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Ident(name) => name.clone(),
            // semantic 通過後なので、片側が s なら両側 s。左辺だけ見れば足りる。
            ExprKind::Binary {
                op: BinOp::Eq,
                lhs,
                rhs,
            } if self.infer_type(lhs) == TypeRef::Str => {
                self.needs.strcmp.set(true);
                format!(
                    "(strcmp({}, {}) == 0)",
                    self.emit_expr(lhs),
                    self.emit_expr(rhs)
                )
            }
            ExprKind::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
            } if self.infer_type(lhs) == TypeRef::Str => {
                self.needs.concat.set(true);
                format!(
                    "h1_concat({}, {})",
                    self.emit_expr(lhs),
                    self.emit_expr(rhs)
                )
            }
            ExprKind::Binary { op, lhs, rhs } => {
                format!(
                    "({} {} {})",
                    self.emit_expr(lhs),
                    c_binop(*op),
                    self.emit_expr(rhs)
                )
            }
            ExprKind::Call { name, args } => {
                let parts: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                format!("{name}({})", parts.join(", "))
            }
            ExprKind::Cast { value, ty } => {
                format!("(({})({}))", c_type(*ty), self.emit_expr(value))
            }
            ExprKind::Not(operand) => format!("(!{})", self.emit_expr(operand)),
        }
    }

    // ---- type inference (codegen 内の軽量版) -------------------------

    fn infer_type(&self, expr: &Expr) -> TypeRef {
        match &expr.kind {
            ExprKind::Int(_) => TypeRef::Int,
            ExprKind::Float(_) => TypeRef::Float,
            ExprKind::Str(_) => TypeRef::Str,
            ExprKind::Bool(_) => TypeRef::Bool,
            ExprKind::Ident(name) => self
                .lookup(name)
                .expect("variable type must exist after semantic analysis"),
            ExprKind::Binary { op, lhs, rhs } => {
                if op.is_comparison() || op.is_logical() {
                    TypeRef::Bool
                } else {
                    let lt = self.infer_type(lhs);
                    let rt = self.infer_type(rhs);
                    if lt == TypeRef::Str {
                        TypeRef::Str
                    } else if lt == TypeRef::Float || rt == TypeRef::Float {
                        TypeRef::Float
                    } else {
                        TypeRef::Int
                    }
                }
            }
            ExprKind::Call { name, .. } => {
                self.functions
                    .get(name)
                    .expect("function must exist after semantic analysis")
                    .return_type
            }
            ExprKind::Cast { ty, .. } => *ty,
            ExprKind::Not(_) => TypeRef::Bool,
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
            .map(|Param { name, ty, .. }| format!("{} {name}", c_type(*ty)))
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
        // 短絡評価は C の && / || にそのまま任せる
        BinOp::And => "&&",
        BinOp::Or => "||",
    }
}

/// Rust 文字列を C の文字列リテラルに変換する。
/// - `\\` `"` と主要な制御文字は記号エスケープ
/// - `?` はトライグラフ (`??=` 等) 回避のため `\?`
/// - それ以外の非印字 ASCII と非 ASCII バイトは 3 桁 8 進 (`\ooo`)。
///   8 進エスケープは最大 3 桁で終わるため、後続の数字と結合しない。
fn escape_c_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for &b in s.as_bytes() {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            b'\r' => out.push_str("\\r"),
            b'?' => out.push_str("\\?"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push('"');
    out
}

/// Float リテラルを必ず小数点込みで表示する（"5" は int リテラルとみなされうるため）。
fn format_float_literal(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.')
        || s.contains('e')
        || s.contains('E')
        || s.contains("inf")
        || s.contains("nan")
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
        SemanticAnalyzer::new().analyze(&program).expect("semantic");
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
    fn escape_c_string_basic() {
        assert_eq!(escape_c_string("hi"), r#""hi""#);
        assert_eq!(escape_c_string(""), r#""""#);
        assert_eq!(escape_c_string("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(escape_c_string("a\nb\tc\rd"), r#""a\nb\tc\rd""#);
    }

    #[test]
    fn escape_c_string_trigraph_and_utf8() {
        assert_eq!(escape_c_string("??="), r#""\?\?=""#);
        // "あ" = E3 81 82
        assert_eq!(escape_c_string("あ1"), r#""\343\201\2021""#);
    }

    #[test]
    fn string_literal_output() {
        let out = to_c("O \"hi\"\n");
        assert!(out.contains(r#"printf("%s\n", "hi");"#));
    }

    #[test]
    fn string_var_decl_without_init_is_empty() {
        let out = to_c("s:s\nO s\n");
        assert!(out.contains(r#"const char* s = "";"#));
    }

    #[test]
    fn string_equality_uses_strcmp() {
        let out = to_c("s:s = \"a\"\nO s == \"a\"\n");
        assert!(out.contains(r#"(strcmp(s, "a") == 0)"#));
        assert!(out.contains("#include <string.h>"));
        // strcmp だけならヒープヘルパは不要
        assert!(!out.contains("#include <stdlib.h>"));
        assert!(!out.contains("h1_concat"));
    }

    #[test]
    fn string_concat_uses_helper() {
        let out = to_c("O \"a\" + \"b\" + \"c\"\n");
        assert!(out.contains(r#"h1_concat(h1_concat("a", "b"), "c")"#));
        assert!(out.contains("static const char* h1_concat("));
        assert!(out.contains("static void h1_oom(void)"));
        assert!(out.contains("#include <stdlib.h>"));
        assert!(out.contains("#include <string.h>"));
        assert!(!out.contains("h1_read_line"));
    }

    #[test]
    fn get_string_uses_read_line() {
        let out = to_c("F m:v () { G n:s\n O n\n }\n");
        assert!(out.contains("const char* n = h1_read_line();"));
        assert!(out.contains("static const char* h1_read_line(void)"));
        assert!(!out.contains("#error"));
        assert!(!out.contains("#include <string.h>"));
    }

    #[test]
    fn no_string_runtime_without_strings() {
        let out = to_c("v:i = 5\nO v + 1\nO v == 5\n");
        assert!(!out.contains("#include <stdlib.h>"));
        assert!(!out.contains("#include <string.h>"));
        assert!(!out.contains("h1_"));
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

    #[test]
    fn bool_literals_emit_c_keywords() {
        let out = to_c("t:b = Y\nu:b = N\n");
        assert!(out.contains("bool t = true;"));
        assert!(out.contains("bool u = false;"));
    }

    #[test]
    fn uninitialized_bool_is_false() {
        let out = to_c("t:b\n");
        assert!(out.contains("bool t = false;"));
    }

    #[test]
    fn bool_equality_is_plain_c_equality() {
        let out = to_c("O Y == N\n");
        assert!(out.contains("(true == false)"));
        assert!(!out.contains("strcmp"));
    }

    #[test]
    fn bool_programs_without_get_need_no_runtime() {
        let out = to_c("t:b = Y\nO t == N\n");
        assert!(!out.contains("#include <stdlib.h>"));
        assert!(!out.contains("#include <string.h>"));
        assert!(!out.contains("h1_read"));
    }

    #[test]
    fn get_bool_uses_read_bool_helper() {
        let out = to_c("G g:b\nO g\n");
        assert!(out.contains("bool g = h1_read_bool();"));
        assert!(out.contains("static bool h1_read_bool(void)"));
        assert!(out.contains("static const char* h1_read_line(void)"));
        assert!(out.contains("#include <stdlib.h>"));
        assert!(out.contains("#include <string.h>"));
        assert!(!out.contains("#error"));
        // ヘルパは依存先より後に定義される
        let line = out.find("h1_read_line(void) {").unwrap();
        let boolean = out.find("h1_read_bool(void) {").unwrap();
        assert!(line < boolean);
    }

    #[test]
    fn logical_operators_emit_short_circuit_c() {
        let out = to_c("O Y & N | !Y\n");
        assert!(out.contains("((true && false) || (!true))"), "{out}");
    }
}
