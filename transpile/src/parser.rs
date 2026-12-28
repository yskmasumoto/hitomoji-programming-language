use crate::ast::{BinOp, Expr, ExprKind, Function, Param, Program, Stmt, StmtKind, TypeRef};
use crate::error::{ParseError, ParseErrorKind};
use crate::token::{Span, Token, TokenKind};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    pub fn parse(mut self) -> Result<Program, ParseError> {
        let mut program = Program::default();

        loop {
            self.skip_newlines();
            match &self.peek().kind {
                TokenKind::Eof => break,
                TokenKind::Instruction('F') => {
                    let f = self.parse_function()?;
                    program.functions.push(f);
                }
                _ => {
                    let stmt = self.parse_statement()?;
                    program.statements.push(stmt);
                }
            }
        }

        Ok(program)
    }

    // ---- statements --------------------------------------------------

    fn parse_statement(&mut self) -> Result<Stmt, ParseError> {
        let tok = self.peek();
        match &tok.kind {
            TokenKind::Instruction(c) => match c {
                'I' => self.parse_if(),
                'W' => self.parse_while(),
                'R' => self.parse_return(),
                'O' => self.parse_output(),
                'G' => self.parse_get(),
                'F' => Err(self.unexpected("nested function definitions are not allowed")),
                'E' => Err(self.unexpected("'E' without preceding 'I'")),
                _ => Err(self.unexpected(&format!("unexpected instruction '{c}'"))),
            },
            TokenKind::Ident(_) => self.parse_ident_stmt(),
            _ => Err(self.unexpected("expected statement")),
        }
    }

    fn parse_function(&mut self) -> Result<Function, ParseError> {
        let span = self.peek().span;
        self.consume(&TokenKind::Instruction('F'))?;
        let (name, _) = self.expect_ident()?;
        self.consume(&TokenKind::Colon)?;
        let return_type = self.expect_type()?;
        self.consume(&TokenKind::LParen)?;
        let params = self.parse_comma_list(Self::parse_param)?;
        self.consume(&TokenKind::RParen)?;

        let body = self.parse_block()?;

        Ok(Function {
            name,
            params,
            return_type,
            body,
            span,
        })
    }

    fn parse_param(&mut self) -> Result<Param, ParseError> {
        let (name, span) = self.expect_ident()?;
        self.consume(&TokenKind::Colon)?;
        let ty = self.expect_type()?;
        Ok(Param { name, ty, span })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, ParseError> {
        self.consume(&TokenKind::LBrace)?;
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::RBrace) {
                break;
            }
            if matches!(self.peek().kind, TokenKind::Eof) {
                return Err(ParseError::new(
                    ParseErrorKind::UnexpectedEof,
                    self.peek().span,
                ));
            }
            stmts.push(self.parse_statement()?);
        }
        self.consume(&TokenKind::RBrace)?;
        Ok(stmts)
    }

    fn parse_if(&mut self) -> Result<Stmt, ParseError> {
        let span = self.peek().span;
        self.consume(&TokenKind::Instruction('I'))?;
        self.consume(&TokenKind::LParen)?;
        let cond = self.parse_expression()?;
        self.consume(&TokenKind::RParen)?;
        let then_branch = self.parse_block()?;

        let else_branch = {
            // 改行を跨いでも E を許容
            let save = self.pos;
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Instruction('E')) {
                self.advance();
                Some(self.parse_block()?)
            } else {
                self.pos = save;
                None
            }
        };

        Ok(Stmt::new(
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            },
            span,
        ))
    }

    fn parse_while(&mut self) -> Result<Stmt, ParseError> {
        let span = self.peek().span;
        self.consume(&TokenKind::Instruction('W'))?;
        self.consume(&TokenKind::LParen)?;
        let cond = self.parse_expression()?;
        self.consume(&TokenKind::RParen)?;
        let body = self.parse_block()?;
        Ok(Stmt::new(StmtKind::While { cond, body }, span))
    }

    fn parse_return(&mut self) -> Result<Stmt, ParseError> {
        let span = self.peek().span;
        self.consume(&TokenKind::Instruction('R'))?;
        // 値が無い場合: 改行 or } で終わる
        if matches!(
            self.peek().kind,
            TokenKind::Newline | TokenKind::RBrace | TokenKind::Eof
        ) {
            return Ok(Stmt::new(StmtKind::Return(None), span));
        }
        let value = self.parse_expression()?;
        Ok(Stmt::new(StmtKind::Return(Some(value)), span))
    }

    fn parse_output(&mut self) -> Result<Stmt, ParseError> {
        let span = self.peek().span;
        self.consume(&TokenKind::Instruction('O'))?;
        let value = self.parse_expression()?;
        Ok(Stmt::new(StmtKind::Output(value), span))
    }

    fn parse_get(&mut self) -> Result<Stmt, ParseError> {
        let span = self.peek().span;
        self.consume(&TokenKind::Instruction('G'))?;
        let (name, _) = self.expect_ident()?;
        self.consume(&TokenKind::Colon)?;
        let ty = self.expect_type()?;
        Ok(Stmt::new(StmtKind::Get { ty, name }, span))
    }

    /// 識別子で始まる文: 変数宣言 (`v:i = expr`)、代入 (`v = expr`)、式文 (`f(x)`)
    fn parse_ident_stmt(&mut self) -> Result<Stmt, ParseError> {
        let (name, span) = self.expect_ident()?;
        match &self.peek().kind {
            TokenKind::Colon => {
                self.advance();
                let ty = self.expect_type()?;
                let init = if matches!(self.peek().kind, TokenKind::Eq) {
                    self.advance();
                    Some(self.parse_expression()?)
                } else {
                    None
                };
                Ok(Stmt::new(StmtKind::VarDecl { ty, name, init }, span))
            }
            TokenKind::Eq => {
                self.advance();
                let value = self.parse_expression()?;
                Ok(Stmt::new(StmtKind::Assign { name, value }, span))
            }
            TokenKind::LParen => {
                // 関数呼び出し（式文）
                let args = self.parse_call_args()?;
                let call = Expr::new(ExprKind::Call { name, args }, span);
                Ok(Stmt::new(StmtKind::ExprStmt(call), span))
            }
            _ => Err(self.unexpected("expected ':', '=' or '(' after identifier")),
        }
    }

    // ---- expressions (Pratt) -----------------------------------------

    fn parse_expression(&mut self) -> Result<Expr, ParseError> {
        self.parse_binary(0)
    }

    /// Pratt パーシング。`min_bp` 以上の束縛力をもつ演算子だけを取り込む。
    fn parse_binary(&mut self, min_bp: u8) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_primary()?;

        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::Amp => BinOp::And,
                TokenKind::Pipe => BinOp::Or,
                _ => break,
            };
            let bp = op.binding_power();
            if bp < min_bp {
                break;
            }
            let op_span = self.peek().span;
            self.advance();
            let rhs = self.parse_binary(bp + 1)?; // 左結合
            lhs = Expr::new(
                ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                op_span,
            );
        }

        Ok(lhs)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let tok = self.peek().clone();
        let span = tok.span;
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                Ok(Expr::new(ExprKind::Int(v), span))
            }
            TokenKind::Float(v) => {
                self.advance();
                Ok(Expr::new(ExprKind::Float(v), span))
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Expr::new(ExprKind::Str(s), span))
            }
            TokenKind::Bool(b) => {
                self.advance();
                Ok(Expr::new(ExprKind::Bool(b), span))
            }
            TokenKind::Ident(c) => {
                self.advance();
                let name = c.to_string();
                if matches!(self.peek().kind, TokenKind::LParen) {
                    let args = self.parse_call_args()?;
                    Ok(Expr::new(ExprKind::Call { name, args }, span))
                } else {
                    Ok(Expr::new(ExprKind::Ident(name), span))
                }
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expression()?;
                self.consume(&TokenKind::RParen)?;
                Ok(inner)
            }
            TokenKind::Minus => {
                // 単項マイナス: 0 - expr で表現。合成 0 も `-` の位置を持つ
                self.advance();
                let rhs = self.parse_primary()?;
                Ok(Expr::new(
                    ExprKind::Binary {
                        op: BinOp::Sub,
                        lhs: Box::new(Expr::new(ExprKind::Int(0), span)),
                        rhs: Box::new(rhs),
                    },
                    span,
                ))
            }
            TokenKind::Bang => {
                // 論理否定: 単項マイナスと同じく直後の primary にだけ掛かる
                self.advance();
                let operand = self.parse_primary()?;
                Ok(Expr::new(ExprKind::Not(Box::new(operand)), span))
            }
            TokenKind::Instruction('C') => {
                // C 値:型 — 式の中でキャスト
                self.advance();
                let value = self.parse_primary()?;
                self.consume(&TokenKind::Colon)?;
                let ty = self.expect_type()?;
                Ok(Expr::new(
                    ExprKind::Cast {
                        value: Box::new(value),
                        ty,
                    },
                    span,
                ))
            }
            _ => Err(self.unexpected("expected expression")),
        }
    }

    fn parse_call_args(&mut self) -> Result<Vec<Expr>, ParseError> {
        self.consume(&TokenKind::LParen)?;
        let args = self.parse_comma_list(Self::parse_expression)?;
        self.consume(&TokenKind::RParen)?;
        Ok(args)
    }

    /// `RParen` まで読まないカンマ区切りリストをパースする。
    /// 開き/閉じ括弧の消費は呼び出し側の責任。空リスト OK。
    fn parse_comma_list<T>(
        &mut self,
        mut parse_one: impl FnMut(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        let mut items = Vec::new();
        if matches!(self.peek().kind, TokenKind::RParen) {
            return Ok(items);
        }
        items.push(parse_one(self)?);
        while matches!(self.peek().kind, TokenKind::Comma) {
            self.advance();
            items.push(parse_one(self)?);
        }
        Ok(items)
    }

    // ---- low-level helpers -------------------------------------------

    fn peek(&self) -> &Token {
        // tokenize() は必ず Eof で終わるのでインデックス安全
        self.tokens
            .get(self.pos)
            .or_else(|| self.tokens.last())
            .expect("tokens always contain at least EOF")
    }

    fn advance(&mut self) {
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
    }

    fn consume(&mut self, expected: &TokenKind) -> Result<(), ParseError> {
        if &self.peek().kind == expected {
            self.advance();
            Ok(())
        } else {
            Err(self.unexpected(&format!("expected {expected}")))
        }
    }

    fn expect_ident(&mut self) -> Result<(String, Span), ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(c) => {
                self.advance();
                Ok((c.to_string(), tok.span))
            }
            _ => Err(self.unexpected("expected identifier")),
        }
    }

    fn expect_type(&mut self) -> Result<TypeRef, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::TypeChar(c) => {
                self.advance();
                TypeRef::from_char(c).ok_or_else(|| self.unexpected("invalid type char"))
            }
            _ => Err(self.unexpected("expected type char")),
        }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline) {
            self.advance();
        }
    }

    fn unexpected(&self, msg: &str) -> ParseError {
        ParseError::new(
            ParseErrorKind::UnexpectedToken {
                msg: format!("{msg} (got {})", self.peek().kind),
            },
            self.peek().span,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokenizer::Tokenizer;

    // ---- helpers ---------------------------------------------------------
    // 構造の検証は span を Z に揃えて比較し、span そのものは専用テストで検証する。

    const Z: Span = Span { line: 0, col: 0 };

    fn parse_src(src: &str) -> Program {
        let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
        Parser::new(tokens).parse().expect("parse")
    }

    fn parse_err(src: &str) -> ParseError {
        let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
        Parser::new(tokens)
            .parse()
            .expect_err("expected parse error")
    }

    fn strip_expr(e: &Expr) -> Expr {
        let kind = match &e.kind {
            ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary {
                op: *op,
                lhs: Box::new(strip_expr(lhs)),
                rhs: Box::new(strip_expr(rhs)),
            },
            ExprKind::Call { name, args } => ExprKind::Call {
                name: name.clone(),
                args: args.iter().map(strip_expr).collect(),
            },
            ExprKind::Cast { value, ty } => ExprKind::Cast {
                value: Box::new(strip_expr(value)),
                ty: *ty,
            },
            ExprKind::Not(e) => ExprKind::Not(Box::new(strip_expr(e))),
            other => other.clone(),
        };
        Expr::new(kind, Z)
    }

    fn strip_block(b: &[Stmt]) -> Vec<Stmt> {
        b.iter().map(strip_stmt).collect()
    }

    fn strip_stmt(s: &Stmt) -> Stmt {
        let kind = match &s.kind {
            StmtKind::VarDecl { ty, name, init } => StmtKind::VarDecl {
                ty: *ty,
                name: name.clone(),
                init: init.as_ref().map(strip_expr),
            },
            StmtKind::Assign { name, value } => StmtKind::Assign {
                name: name.clone(),
                value: strip_expr(value),
            },
            StmtKind::Output(e) => StmtKind::Output(strip_expr(e)),
            StmtKind::Get { ty, name } => StmtKind::Get {
                ty: *ty,
                name: name.clone(),
            },
            StmtKind::Return(v) => StmtKind::Return(v.as_ref().map(strip_expr)),
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => StmtKind::If {
                cond: strip_expr(cond),
                then_branch: strip_block(then_branch),
                else_branch: else_branch.as_deref().map(strip_block),
            },
            StmtKind::While { cond, body } => StmtKind::While {
                cond: strip_expr(cond),
                body: strip_block(body),
            },
            StmtKind::ExprStmt(e) => StmtKind::ExprStmt(strip_expr(e)),
        };
        Stmt::new(kind, Z)
    }

    /// トップレベル文を span 抜きで取り出す
    fn stmts(src: &str) -> Vec<Stmt> {
        strip_block(&parse_src(src).statements)
    }

    fn st(kind: StmtKind) -> Stmt {
        Stmt::new(kind, Z)
    }
    fn int(v: i64) -> Expr {
        Expr::new(ExprKind::Int(v), Z)
    }
    fn string(s: &str) -> Expr {
        Expr::new(ExprKind::Str(s.into()), Z)
    }
    fn ident(n: &str) -> Expr {
        Expr::new(ExprKind::Ident(n.into()), Z)
    }
    fn bin(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
        Expr::new(
            ExprKind::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            Z,
        )
    }
    fn call(name: &str, args: Vec<Expr>) -> Expr {
        Expr::new(
            ExprKind::Call {
                name: name.into(),
                args,
            },
            Z,
        )
    }

    // ---- structure ---------------------------------------------------

    #[test]
    fn var_declaration_with_init() {
        assert_eq!(
            stmts("v:i = 5\n"),
            vec![st(StmtKind::VarDecl {
                ty: TypeRef::Int,
                name: "v".to_string(),
                init: Some(int(5)),
            })]
        );
    }

    #[test]
    fn var_declaration_without_init() {
        assert_eq!(
            stmts("v:i\n"),
            vec![st(StmtKind::VarDecl {
                ty: TypeRef::Int,
                name: "v".to_string(),
                init: None,
            })]
        );
    }

    #[test]
    fn assignment() {
        let s = stmts("v:i = 5\nv = 7\n");
        assert_eq!(s.len(), 2);
        assert_eq!(
            s[1],
            st(StmtKind::Assign {
                name: "v".to_string(),
                value: int(7),
            })
        );
    }

    #[test]
    fn output_expression() {
        assert_eq!(stmts("O 42\n"), vec![st(StmtKind::Output(int(42)))]);
    }

    #[test]
    fn get_with_type() {
        assert_eq!(
            stmts("G n:i\n"),
            vec![st(StmtKind::Get {
                ty: TypeRef::Int,
                name: "n".to_string(),
            })]
        );
    }

    #[test]
    fn precedence_multiply_before_add() {
        let expected = bin(BinOp::Add, int(1), bin(BinOp::Mul, int(2), int(3)));
        assert_eq!(stmts("O 1 + 2 * 3\n"), vec![st(StmtKind::Output(expected))]);
    }

    #[test]
    fn parentheses_override_precedence() {
        let expected = bin(BinOp::Mul, bin(BinOp::Add, int(1), int(2)), int(3));
        assert_eq!(
            stmts("O (1 + 2) * 3\n"),
            vec![st(StmtKind::Output(expected))]
        );
    }

    #[test]
    fn comparison_lower_than_arithmetic() {
        let expected = bin(BinOp::Lt, bin(BinOp::Add, int(1), int(2)), int(4));
        assert_eq!(stmts("O 1 + 2 < 4\n"), vec![st(StmtKind::Output(expected))]);
    }

    #[test]
    fn function_definition_with_if_else() {
        let p = parse_src(
            "F f:i (n:i) {\n  I (n < 2) {\n    R 1\n  } E {\n    R n * f(n - 1)\n  }\n}\n",
        );
        assert_eq!(p.functions.len(), 1);
        let f = &p.functions[0];
        assert_eq!(f.name, "f");
        assert_eq!(f.return_type, TypeRef::Int);
        assert_eq!(f.params.len(), 1);
        assert_eq!(f.params[0].name, "n");
        assert_eq!(f.params[0].ty, TypeRef::Int);
        assert_eq!(f.body.len(), 1);
        assert!(matches!(f.body[0].kind, StmtKind::If { .. }));
    }

    #[test]
    fn while_loop() {
        let p = parse_src("W (i < 3) {\n  i = i + 1\n}\n");
        assert!(matches!(p.statements[0].kind, StmtKind::While { .. }));
    }

    #[test]
    fn return_without_value() {
        let p = parse_src("F m:v () { R\n }\n");
        let f = &p.functions[0];
        assert_eq!(strip_block(&f.body), vec![st(StmtKind::Return(None))]);
    }

    #[test]
    fn function_call_in_expression() {
        assert_eq!(
            stmts("O f(1, 2)\n"),
            vec![st(StmtKind::Output(call("f", vec![int(1), int(2)])))]
        );
    }

    #[test]
    fn unary_minus() {
        let expected = bin(BinOp::Sub, int(0), int(5));
        assert_eq!(stmts("O -5\n"), vec![st(StmtKind::Output(expected))]);
    }

    #[test]
    fn cast_expression() {
        let expected = Expr::new(
            ExprKind::Cast {
                value: Box::new(ident("v")),
                ty: TypeRef::Float,
            },
            Z,
        );
        assert_eq!(stmts("O C v:f\n"), vec![st(StmtKind::Output(expected))]);
    }

    #[test]
    fn double_equal() {
        let expected = bin(BinOp::Eq, ident("a"), ident("b"));
        assert_eq!(stmts("O a == b\n"), vec![st(StmtKind::Output(expected))]);
    }

    #[test]
    fn string_literal_output() {
        assert_eq!(
            stmts("O \"hi\"\n"),
            vec![st(StmtKind::Output(string("hi")))]
        );
    }

    #[test]
    fn string_var_declaration() {
        assert_eq!(
            stmts("v:s = \"x\"\n"),
            vec![st(StmtKind::VarDecl {
                ty: TypeRef::Str,
                name: "v".into(),
                init: Some(string("x")),
            })]
        );
    }

    #[test]
    fn string_concat_is_left_associative() {
        let expected = bin(
            BinOp::Add,
            bin(BinOp::Add, string("a"), string("b")),
            string("c"),
        );
        assert_eq!(
            stmts("O \"a\" + \"b\" + \"c\"\n"),
            vec![st(StmtKind::Output(expected))]
        );
    }

    #[test]
    fn string_as_call_argument() {
        assert_eq!(
            stmts("g(\"a\", 1)\n"),
            vec![st(StmtKind::ExprStmt(call("g", vec![string("a"), int(1)])))]
        );
    }

    // ---- spans -------------------------------------------------------

    fn output_expr(src: &str) -> Expr {
        match parse_src(src).statements.remove(0).kind {
            StmtKind::Output(e) => e,
            other => panic!("expected Output, got {other:?}"),
        }
    }

    fn binary_parts(e: &Expr) -> (&Expr, &Expr) {
        match &e.kind {
            ExprKind::Binary { lhs, rhs, .. } => (lhs, rhs),
            other => panic!("expected Binary, got {other:?}"),
        }
    }

    #[test]
    fn span_of_binary_is_operator() {
        // O 1 + 2 * 3
        // 1234567890123
        let e = output_expr("O 1 + 2 * 3\n");
        assert_eq!(e.span, Span::new(1, 5)); // '+'
        let (lhs, rhs) = binary_parts(&e);
        assert_eq!(lhs.span, Span::new(1, 3)); // '1'
        assert_eq!(rhs.span, Span::new(1, 9)); // '*'
    }

    #[test]
    fn span_of_parenthesized_is_inner() {
        // O (a + b) * c
        // 1234567890123
        let e = output_expr("O (a + b) * c\n");
        assert_eq!(e.span, Span::new(1, 11)); // '*'
        let (lhs, _) = binary_parts(&e);
        assert_eq!(lhs.span, Span::new(1, 6)); // 括弧内の '+'
    }

    #[test]
    fn span_of_unary_minus_is_minus() {
        // O -x
        let e = output_expr("O -x\n");
        assert_eq!(e.span, Span::new(1, 3));
        let (zero, x) = binary_parts(&e);
        assert_eq!(zero.span, Span::new(1, 3));
        assert_eq!(x.span, Span::new(1, 4));
    }

    #[test]
    fn span_of_call_and_args() {
        // O f(1, b)
        // 123456789
        let e = output_expr("O f(1, b)\n");
        assert_eq!(e.span, Span::new(1, 3));
        let ExprKind::Call { args, .. } = &e.kind else {
            panic!("expected Call");
        };
        assert_eq!(args[0].span, Span::new(1, 5));
        assert_eq!(args[1].span, Span::new(1, 8));
    }

    #[test]
    fn span_of_cast_is_c() {
        let e = output_expr("O C v:f\n");
        assert_eq!(e.span, Span::new(1, 3));
    }

    #[test]
    fn span_of_statements() {
        let src = "v:i = 1\n  v = 2\nG n:s\nO v\nf(1)\n";
        let s = parse_src(src).statements;
        assert_eq!(s[0].span, Span::new(1, 1)); // v:i
        assert_eq!(s[1].span, Span::new(2, 3)); // v =
        assert_eq!(s[2].span, Span::new(3, 1)); // G
        assert_eq!(s[3].span, Span::new(4, 1)); // O
        assert_eq!(s[4].span, Span::new(5, 1)); // f(1)
        let StmtKind::ExprStmt(call) = &s[4].kind else {
            panic!("expected ExprStmt");
        };
        assert_eq!(call.span, Span::new(5, 1));
    }

    #[test]
    fn span_of_function_params_and_nested_stmts() {
        let src =
            "\nF g:i (a:i, b:i) {\n  I (a < b) {\n    R a\n  }\n  W (a < b) {\n  }\n  R b\n}\n";
        let f = &parse_src(src).functions[0];
        assert_eq!(f.span, Span::new(2, 1));
        assert_eq!(f.params[0].span, Span::new(2, 8));
        assert_eq!(f.params[1].span, Span::new(2, 13));
        assert_eq!(f.body[0].span, Span::new(3, 3)); // I
        let StmtKind::If {
            cond, then_branch, ..
        } = &f.body[0].kind
        else {
            panic!("expected If");
        };
        assert_eq!(cond.span, Span::new(3, 8)); // '<'
        assert_eq!(then_branch[0].span, Span::new(4, 5)); // R
        assert_eq!(f.body[1].span, Span::new(6, 3)); // W
        assert_eq!(f.body[2].span, Span::new(8, 3)); // R
    }

    // ---- errors ------------------------------------------------------

    #[test]
    fn error_on_dangling_else() {
        // E は If の後にしか来てはいけない
        let err = parse_err("E { }\n");
        assert_eq!(err.span, Span::new(1, 1));
        match err.kind {
            ParseErrorKind::UnexpectedToken { .. } => {}
            _ => panic!("unexpected error variant: {err:?}"),
        }
    }

    #[test]
    fn error_on_unterminated_block() {
        let err = parse_err("F m:v () {\n");
        assert_eq!(err.kind, ParseErrorKind::UnexpectedEof);
        assert_eq!(err.span, Span::new(2, 1));
    }

    #[test]
    fn bool_literals_parse() {
        assert_eq!(
            stmts("O Y == N\n"),
            vec![st(StmtKind::Output(bin(
                BinOp::Eq,
                Expr::new(ExprKind::Bool(true), Z),
                Expr::new(ExprKind::Bool(false), Z),
            )))]
        );
    }

    #[test]
    fn bool_literal_span() {
        let p = parse_src("x:b = N\n");
        let StmtKind::VarDecl { init: Some(e), .. } = &p.statements[0].kind else {
            panic!("expected VarDecl with init");
        };
        assert_eq!(e.span, Span::new(1, 7));
    }

    fn boolean(b: bool) -> Expr {
        Expr::new(ExprKind::Bool(b), Z)
    }

    fn not(e: Expr) -> Expr {
        Expr::new(ExprKind::Not(Box::new(e)), Z)
    }

    fn output_shape(src: &str) -> Expr {
        let s = stmts(src);
        let StmtKind::Output(e) = &s[0].kind else {
            panic!("expected Output");
        };
        e.clone()
    }

    #[test]
    fn and_binds_tighter_than_or() {
        // a | b & c → a | (b & c)
        assert_eq!(
            output_shape("O Y | N & Y\n"),
            bin(
                BinOp::Or,
                boolean(true),
                bin(BinOp::And, boolean(false), boolean(true))
            )
        );
    }

    #[test]
    fn comparison_binds_tighter_than_logical() {
        // 1 < 2 & 3 == 4 → (1 < 2) & (3 == 4)
        assert_eq!(
            output_shape("O 1 < 2 & 3 == 4\n"),
            bin(
                BinOp::And,
                bin(BinOp::Lt, int(1), int(2)),
                bin(BinOp::Eq, int(3), int(4))
            )
        );
    }

    #[test]
    fn logical_operators_are_left_associative() {
        assert_eq!(
            output_shape("O Y | N | Y\n"),
            bin(
                BinOp::Or,
                bin(BinOp::Or, boolean(true), boolean(false)),
                boolean(true)
            )
        );
    }

    #[test]
    fn not_binds_to_primary() {
        // !Y == N → (!Y) == N
        assert_eq!(
            output_shape("O !Y == N\n"),
            bin(BinOp::Eq, not(boolean(true)), boolean(false))
        );
        // !(Y == N) は括弧の中全体
        assert_eq!(
            output_shape("O !(Y == N)\n"),
            not(bin(BinOp::Eq, boolean(true), boolean(false)))
        );
        assert_eq!(output_shape("O !!Y\n"), not(not(boolean(true))));
    }

    #[test]
    fn not_span_is_bang() {
        let p = parse_src("O N & !Y\n");
        let StmtKind::Output(e) = &p.statements[0].kind else {
            panic!("expected Output");
        };
        let ExprKind::Binary { rhs, .. } = &e.kind else {
            panic!("expected Binary");
        };
        assert_eq!(e.span, Span::new(1, 5));
        assert_eq!(rhs.span, Span::new(1, 7));
    }

    #[test]
    fn doubled_and_is_parse_error() {
        let err = parse_err("O Y && N\n");
        assert_eq!(err.span, Span::new(1, 6));
    }
}
