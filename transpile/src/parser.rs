use crate::ast::{BinOp, Expr, Function, Param, Program, Stmt, TypeRef};
use crate::error::ParseError;
use crate::token::{Token, TokenKind};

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
        self.consume(&TokenKind::Instruction('F'))?;
        let name = self.expect_ident()?;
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
        })
    }

    fn parse_param(&mut self) -> Result<Param, ParseError> {
        let name = self.expect_ident()?;
        self.consume(&TokenKind::Colon)?;
        let ty = self.expect_type()?;
        Ok(Param { name, ty })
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
                return Err(ParseError::UnexpectedEof);
            }
            stmts.push(self.parse_statement()?);
        }
        self.consume(&TokenKind::RBrace)?;
        Ok(stmts)
    }

    fn parse_if(&mut self) -> Result<Stmt, ParseError> {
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

        Ok(Stmt::If {
            cond,
            then_branch,
            else_branch,
        })
    }

    fn parse_while(&mut self) -> Result<Stmt, ParseError> {
        self.consume(&TokenKind::Instruction('W'))?;
        self.consume(&TokenKind::LParen)?;
        let cond = self.parse_expression()?;
        self.consume(&TokenKind::RParen)?;
        let body = self.parse_block()?;
        Ok(Stmt::While { cond, body })
    }

    fn parse_return(&mut self) -> Result<Stmt, ParseError> {
        self.consume(&TokenKind::Instruction('R'))?;
        // 値が無い場合: 改行 or } で終わる
        if matches!(
            self.peek().kind,
            TokenKind::Newline | TokenKind::RBrace | TokenKind::Eof
        ) {
            return Ok(Stmt::Return(None));
        }
        let value = self.parse_expression()?;
        Ok(Stmt::Return(Some(value)))
    }

    fn parse_output(&mut self) -> Result<Stmt, ParseError> {
        self.consume(&TokenKind::Instruction('O'))?;
        let value = self.parse_expression()?;
        Ok(Stmt::Output(value))
    }

    fn parse_get(&mut self) -> Result<Stmt, ParseError> {
        self.consume(&TokenKind::Instruction('G'))?;
        let name = self.expect_ident()?;
        self.consume(&TokenKind::Colon)?;
        let ty = self.expect_type()?;
        Ok(Stmt::Get { ty, name })
    }

    /// 識別子で始まる文: 変数宣言 (`v:i = expr`)、代入 (`v = expr`)、式文 (`f(x)`)
    fn parse_ident_stmt(&mut self) -> Result<Stmt, ParseError> {
        let name = self.expect_ident()?;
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
                Ok(Stmt::VarDecl { ty, name, init })
            }
            TokenKind::Eq => {
                self.advance();
                let value = self.parse_expression()?;
                Ok(Stmt::Assign { name, value })
            }
            TokenKind::LParen => {
                // 関数呼び出し（式文）
                let args = self.parse_call_args()?;
                Ok(Stmt::ExprStmt(Expr::Call { name, args }))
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
                _ => break,
            };
            let bp = op.binding_power();
            if bp < min_bp {
                break;
            }
            self.advance();
            let rhs = self.parse_binary(bp + 1)?; // 左結合
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }

        Ok(lhs)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                Ok(Expr::Int(v))
            }
            TokenKind::Float(v) => {
                self.advance();
                Ok(Expr::Float(v))
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            TokenKind::Ident(c) => {
                self.advance();
                let name = c.to_string();
                if matches!(self.peek().kind, TokenKind::LParen) {
                    let args = self.parse_call_args()?;
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expression()?;
                self.consume(&TokenKind::RParen)?;
                Ok(inner)
            }
            TokenKind::Minus => {
                // 単項マイナス: 0 - expr で表現
                self.advance();
                let rhs = self.parse_primary()?;
                Ok(Expr::Binary {
                    op: BinOp::Sub,
                    lhs: Box::new(Expr::Int(0)),
                    rhs: Box::new(rhs),
                })
            }
            TokenKind::Instruction('C') => {
                // C 値:型 — 式の中でキャスト
                self.advance();
                let value = self.parse_primary()?;
                self.consume(&TokenKind::Colon)?;
                let ty = self.expect_type()?;
                Ok(Expr::Cast {
                    value: Box::new(value),
                    ty,
                })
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

    fn expect_ident(&mut self) -> Result<String, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(c) => {
                self.advance();
                Ok(c.to_string())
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
        let span = self.peek().span;
        ParseError::UnexpectedToken {
            msg: format!("{msg} (got {})", self.peek().kind),
            line: span.line,
            col: span.col,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokenizer::Tokenizer;

    fn parse_src(src: &str) -> Program {
        let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
        Parser::new(tokens).parse().expect("parse")
    }

    fn parse_err(src: &str) -> ParseError {
        let tokens = Tokenizer::new(src).tokenize().expect("tokenize");
        Parser::new(tokens).parse().expect_err("expected parse error")
    }

    #[test]
    fn var_declaration_with_init() {
        let p = parse_src("v:i = 5\n");
        assert_eq!(
            p.statements,
            vec![Stmt::VarDecl {
                ty: TypeRef::Int,
                name: "v".to_string(),
                init: Some(Expr::Int(5)),
            }]
        );
    }

    #[test]
    fn var_declaration_without_init() {
        let p = parse_src("v:i\n");
        assert_eq!(
            p.statements,
            vec![Stmt::VarDecl {
                ty: TypeRef::Int,
                name: "v".to_string(),
                init: None,
            }]
        );
    }

    #[test]
    fn assignment() {
        let p = parse_src("v:i = 5\nv = 7\n");
        assert_eq!(p.statements.len(), 2);
        assert_eq!(
            p.statements[1],
            Stmt::Assign {
                name: "v".to_string(),
                value: Expr::Int(7),
            }
        );
    }

    #[test]
    fn output_expression() {
        let p = parse_src("O 42\n");
        assert_eq!(p.statements, vec![Stmt::Output(Expr::Int(42))]);
    }

    #[test]
    fn get_with_type() {
        let p = parse_src("G n:i\n");
        assert_eq!(
            p.statements,
            vec![Stmt::Get {
                ty: TypeRef::Int,
                name: "n".to_string(),
            }]
        );
    }

    #[test]
    fn precedence_multiply_before_add() {
        let p = parse_src("O 1 + 2 * 3\n");
        let expected = Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Int(1)),
            rhs: Box::new(Expr::Binary {
                op: BinOp::Mul,
                lhs: Box::new(Expr::Int(2)),
                rhs: Box::new(Expr::Int(3)),
            }),
        };
        assert_eq!(p.statements, vec![Stmt::Output(expected)]);
    }

    #[test]
    fn parentheses_override_precedence() {
        let p = parse_src("O (1 + 2) * 3\n");
        let expected = Expr::Binary {
            op: BinOp::Mul,
            lhs: Box::new(Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(Expr::Int(1)),
                rhs: Box::new(Expr::Int(2)),
            }),
            rhs: Box::new(Expr::Int(3)),
        };
        assert_eq!(p.statements, vec![Stmt::Output(expected)]);
    }

    #[test]
    fn comparison_lower_than_arithmetic() {
        let p = parse_src("O 1 + 2 < 4\n");
        let expected = Expr::Binary {
            op: BinOp::Lt,
            lhs: Box::new(Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(Expr::Int(1)),
                rhs: Box::new(Expr::Int(2)),
            }),
            rhs: Box::new(Expr::Int(4)),
        };
        assert_eq!(p.statements, vec![Stmt::Output(expected)]);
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
        assert_eq!(f.params, vec![Param { name: "n".into(), ty: TypeRef::Int }]);
        assert_eq!(f.body.len(), 1);
        assert!(matches!(f.body[0], Stmt::If { .. }));
    }

    #[test]
    fn while_loop() {
        let p = parse_src("W (i < 3) {\n  i = i + 1\n}\n");
        assert!(matches!(p.statements[0], Stmt::While { .. }));
    }

    #[test]
    fn return_without_value() {
        let p = parse_src("F m:v () { R\n }\n");
        let f = &p.functions[0];
        assert_eq!(f.body, vec![Stmt::Return(None)]);
    }

    #[test]
    fn function_call_in_expression() {
        let p = parse_src("O f(1, 2)\n");
        assert_eq!(
            p.statements,
            vec![Stmt::Output(Expr::Call {
                name: "f".into(),
                args: vec![Expr::Int(1), Expr::Int(2)],
            })]
        );
    }

    #[test]
    fn unary_minus() {
        let p = parse_src("O -5\n");
        let expected = Expr::Binary {
            op: BinOp::Sub,
            lhs: Box::new(Expr::Int(0)),
            rhs: Box::new(Expr::Int(5)),
        };
        assert_eq!(p.statements, vec![Stmt::Output(expected)]);
    }

    #[test]
    fn cast_expression() {
        let p = parse_src("O C v:f\n");
        let expected = Expr::Cast {
            value: Box::new(Expr::Ident("v".into())),
            ty: TypeRef::Float,
        };
        assert_eq!(p.statements, vec![Stmt::Output(expected)]);
    }

    #[test]
    fn double_equal() {
        let p = parse_src("O a == b\n");
        let expected = Expr::Binary {
            op: BinOp::Eq,
            lhs: Box::new(Expr::Ident("a".into())),
            rhs: Box::new(Expr::Ident("b".into())),
        };
        assert_eq!(p.statements, vec![Stmt::Output(expected)]);
    }

    #[test]
    fn string_literal_output() {
        let p = parse_src("O \"hi\"\n");
        assert_eq!(p.statements, vec![Stmt::Output(Expr::Str("hi".into()))]);
    }

    #[test]
    fn string_var_declaration() {
        let p = parse_src("v:s = \"x\"\n");
        assert_eq!(
            p.statements,
            vec![Stmt::VarDecl {
                ty: TypeRef::Str,
                name: "v".into(),
                init: Some(Expr::Str("x".into())),
            }]
        );
    }

    #[test]
    fn string_concat_is_left_associative() {
        let p = parse_src("O \"a\" + \"b\" + \"c\"\n");
        let expected = Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(Expr::Str("a".into())),
                rhs: Box::new(Expr::Str("b".into())),
            }),
            rhs: Box::new(Expr::Str("c".into())),
        };
        assert_eq!(p.statements, vec![Stmt::Output(expected)]);
    }

    #[test]
    fn string_as_call_argument() {
        let p = parse_src("g(\"a\", 1)\n");
        assert_eq!(
            p.statements,
            vec![Stmt::ExprStmt(Expr::Call {
                name: "g".into(),
                args: vec![Expr::Str("a".into()), Expr::Int(1)],
            })]
        );
    }

    #[test]
    fn error_on_dangling_else() {
        // E は If の後にしか来てはいけない
        let err = parse_err("E { }\n");
        match err {
            ParseError::UnexpectedToken { .. } => {}
            _ => panic!("unexpected error variant: {err:?}"),
        }
    }

    #[test]
    fn error_on_unterminated_block() {
        let err = parse_err("F m:v () {\n");
        assert_eq!(err, ParseError::UnexpectedEof);
    }
}
