use crate::error::{LexError, LexErrorKind};
use crate::token::{Token, TokenKind};

const INSTRUCTIONS: &[char] = &['F', 'I', 'E', 'W', 'R', 'O', 'G', 'C'];
const TYPE_CHARS: &[char] = &['i', 's', 'f', 'b', 'v'];

pub struct Tokenizer<'a> {
    source: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
}

impl<'a> Tokenizer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source: source.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens: Vec<Token> = Vec::new();

        while let Some(c) = self.peek() {
            // 改行以外の空白
            if c == b' ' || c == b'\t' || c == b'\r' {
                self.advance();
                continue;
            }

            if c == b'\n' {
                tokens.push(Token::new(TokenKind::Newline, self.line, self.col));
                self.advance();
                continue;
            }

            if c.is_ascii_digit() {
                tokens.push(self.read_number()?);
                continue;
            }

            if c.is_ascii_alphabetic() {
                tokens.push(self.read_alpha(&tokens)?);
                continue;
            }

            if c == b'"' {
                tokens.push(self.read_string()?);
                continue;
            }

            tokens.push(self.read_symbol()?);
        }

        tokens.push(Token::new(TokenKind::Eof, self.line, self.col));
        Ok(tokens)
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.pos).copied()
    }

    fn advance(&mut self) {
        if let Some(c) = self.peek() {
            if c == b'\n' {
                self.line += 1;
                self.col = 1;
            } else if c & 0xC0 != 0x80 {
                // 列は文字 (Unicode スカラー値) 単位。UTF-8 の継続バイトは数えない
                self.col += 1;
            }
            self.pos += 1;
        }
    }

    fn read_number(&mut self) -> Result<Token, LexError> {
        let start_line = self.line;
        let start_col = self.col;
        let start = self.pos;
        let mut has_dot = false;

        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.advance();
            } else if c == b'.' && !has_dot {
                has_dot = true;
                self.advance();
            } else {
                break;
            }
        }

        let text = std::str::from_utf8(&self.source[start..self.pos])
            .expect("source must be valid utf-8");

        // Rust の f64 パーサは "3." を 3.0 として受理してしまうので、明示的に弾く
        if has_dot && !text.ends_with(|c: char| c.is_ascii_digit()) {
            return Err(LexError::new(
                LexErrorKind::InvalidNumber {
                    text: text.to_string(),
                },
                start_line,
                start_col,
            ));
        }

        let kind = if has_dot {
            text.parse::<f64>()
                .map(TokenKind::Float)
                .map_err(|_| invalid_number(text, start_line, start_col))?
        } else {
            text.parse::<i64>()
                .map(TokenKind::Int)
                .map_err(|_| invalid_number(text, start_line, start_col))?
        };

        Ok(Token::new(kind, start_line, start_col))
    }

    fn read_alpha(&mut self, prev_tokens: &[Token]) -> Result<Token, LexError> {
        let line = self.line;
        let col = self.col;
        let c = self.peek().expect("caller checked alpha") as char;
        self.advance();

        if c.is_ascii_uppercase() {
            // 真偽値リテラルも大文字 1 文字の予約語。F は Function なので Y(es) / N(o)
            match c {
                'Y' => return Ok(Token::new(TokenKind::Bool(true), line, col)),
                'N' => return Ok(Token::new(TokenKind::Bool(false), line, col)),
                _ => {}
            }
            if INSTRUCTIONS.contains(&c) {
                return Ok(Token::new(TokenKind::Instruction(c), line, col));
            }
            return Err(LexError::new(
                LexErrorKind::UnknownInstruction { ch: c },
                line,
                col,
            ));
        }

        // 小文字: 直前が ':' なら TypeChar、それ以外は Ident
        let prev_is_colon = matches!(prev_tokens.last(), Some(t) if t.kind == TokenKind::Colon);
        if prev_is_colon && TYPE_CHARS.contains(&c) {
            Ok(Token::new(TokenKind::TypeChar(c), line, col))
        } else {
            Ok(Token::new(TokenKind::Ident(c), line, col))
        }
    }

    /// `"..."` を読む。許可するエスケープは `\n` `\t` `\r` `\\` `\"` のみ。
    /// 生の改行・EOF に当たったら未終端エラー。
    fn read_string(&mut self) -> Result<Token, LexError> {
        let line = self.line;
        let col = self.col;
        self.advance(); // 開き "

        let mut bytes: Vec<u8> = Vec::new();
        loop {
            match self.peek() {
                None | Some(b'\n') => {
                    return Err(LexError::new(LexErrorKind::UnterminatedString, line, col));
                }
                Some(b'"') => {
                    self.advance();
                    break;
                }
                Some(b'\\') => {
                    let esc_line = self.line;
                    let esc_col = self.col;
                    self.advance();
                    let resolved = match self.peek() {
                        None | Some(b'\n') => {
                            return Err(LexError::new(LexErrorKind::UnterminatedString, line, col));
                        }
                        Some(b'n') => b'\n',
                        Some(b't') => b'\t',
                        Some(b'r') => b'\r',
                        Some(b'\\') => b'\\',
                        Some(b'"') => b'"',
                        Some(_) => {
                            let ch = self.current_char();
                            return Err(LexError::new(
                                LexErrorKind::InvalidEscape { ch },
                                esc_line,
                                esc_col,
                            ));
                        }
                    };
                    bytes.push(resolved);
                    self.advance();
                }
                Some(b) => {
                    bytes.push(b);
                    self.advance();
                }
            }
        }

        // 入力は &str 由来で、区切り位置は全て ASCII なので UTF-8 として常に妥当
        let s = String::from_utf8(bytes).expect("string literal must be valid utf-8");
        Ok(Token::new(TokenKind::Str(s), line, col))
    }

    /// 現在位置の (UTF-8 として) 1 文字を返す。エラーメッセージ用。
    fn current_char(&self) -> char {
        std::str::from_utf8(&self.source[self.pos..])
            .ok()
            .and_then(|s| s.chars().next())
            .unwrap_or('\u{FFFD}')
    }

    fn read_symbol(&mut self) -> Result<Token, LexError> {
        let line = self.line;
        let col = self.col;
        let c = self.peek().expect("caller checked");

        // == の2文字判定
        if c == b'=' && self.source.get(self.pos + 1).copied() == Some(b'=') {
            self.advance();
            self.advance();
            return Ok(Token::new(TokenKind::EqEq, line, col));
        }

        let kind = match c {
            b'+' => TokenKind::Plus,
            b'-' => TokenKind::Minus,
            b'*' => TokenKind::Star,
            b'/' => TokenKind::Slash,
            b'<' => TokenKind::Lt,
            b'>' => TokenKind::Gt,
            b'=' => TokenKind::Eq,
            b'&' => TokenKind::Amp,
            b'|' => TokenKind::Pipe,
            b'!' => TokenKind::Bang,
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b':' => TokenKind::Colon,
            b',' => TokenKind::Comma,
            _ => {
                return Err(LexError::new(
                    LexErrorKind::UnexpectedChar { ch: c as char },
                    line,
                    col,
                ));
            }
        };
        self.advance();
        Ok(Token::new(kind, line, col))
    }
}

fn invalid_number(text: &str, line: usize, col: usize) -> LexError {
    LexError::new(
        LexErrorKind::InvalidNumber {
            text: text.to_string(),
        },
        line,
        col,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        Tokenizer::new(src)
            .tokenize()
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn empty_source_yields_eof() {
        assert_eq!(kinds(""), vec![TokenKind::Eof]);
    }

    #[test]
    fn simple_var_declaration() {
        assert_eq!(
            kinds("v:i = 5"),
            vec![
                TokenKind::Ident('v'),
                TokenKind::Colon,
                TokenKind::TypeChar('i'),
                TokenKind::Eq,
                TokenKind::Int(5),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn float_literal() {
        assert_eq!(
            kinds("x:f = 2.5"),
            vec![
                TokenKind::Ident('x'),
                TokenKind::Colon,
                TokenKind::TypeChar('f'),
                TokenKind::Eq,
                TokenKind::Float(2.5),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn instructions_and_braces() {
        assert_eq!(
            kinds("I(a<2){R 1}"),
            vec![
                TokenKind::Instruction('I'),
                TokenKind::LParen,
                TokenKind::Ident('a'),
                TokenKind::Lt,
                TokenKind::Int(2),
                TokenKind::RParen,
                TokenKind::LBrace,
                TokenKind::Instruction('R'),
                TokenKind::Int(1),
                TokenKind::RBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn double_equal_is_one_token() {
        assert_eq!(
            kinds("a == b"),
            vec![
                TokenKind::Ident('a'),
                TokenKind::EqEq,
                TokenKind::Ident('b'),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn newlines_are_emitted() {
        assert_eq!(
            kinds("a\nb"),
            vec![
                TokenKind::Ident('a'),
                TokenKind::Newline,
                TokenKind::Ident('b'),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn type_char_only_after_colon() {
        // ':' なしの 'i' はただの Ident
        assert_eq!(
            kinds("i"),
            vec![TokenKind::Ident('i'), TokenKind::Eof]
        );
        // ':' 直後は TypeChar
        assert_eq!(
            kinds(":i"),
            vec![TokenKind::Colon, TokenKind::TypeChar('i'), TokenKind::Eof]
        );
    }

    #[test]
    fn unknown_uppercase_is_error() {
        let err = Tokenizer::new("X").tokenize().unwrap_err();
        assert_eq!(
            err,
            LexError::new(LexErrorKind::UnknownInstruction { ch: 'X' }, 1, 1)
        );
    }

    #[test]
    fn trailing_dot_in_number_is_error() {
        let err = Tokenizer::new("3.").tokenize().unwrap_err();
        assert!(matches!(err.kind, LexErrorKind::InvalidNumber { .. }));
    }

    #[test]
    fn unexpected_character_is_error() {
        let err = Tokenizer::new("@").tokenize().unwrap_err();
        assert_eq!(
            err,
            LexError::new(LexErrorKind::UnexpectedChar { ch: '@' }, 1, 1)
        );
    }

    #[test]
    fn string_literal_basic() {
        assert_eq!(
            kinds(r#"O "hello""#),
            vec![
                TokenKind::Instruction('O'),
                TokenKind::Str("hello".into()),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn string_literal_empty() {
        assert_eq!(kinds(r#""""#), vec![TokenKind::Str(String::new()), TokenKind::Eof]);
    }

    #[test]
    fn string_literal_escapes() {
        assert_eq!(
            kinds(r#""a\nb\tc\rd\\e\"f""#),
            vec![TokenKind::Str("a\nb\tc\rd\\e\"f".into()), TokenKind::Eof]
        );
    }

    #[test]
    fn string_literal_utf8() {
        assert_eq!(
            kinds(r#""こんにちは""#),
            vec![TokenKind::Str("こんにちは".into()), TokenKind::Eof]
        );
    }

    #[test]
    fn string_literal_keeps_uppercase_and_symbols() {
        // 中身は命令や記号として解釈されない
        assert_eq!(
            kinds(r#""X@F:i""#),
            vec![TokenKind::Str("X@F:i".into()), TokenKind::Eof]
        );
    }

    #[test]
    fn string_followed_by_tokens_has_correct_span() {
        let tokens = Tokenizer::new(r#"a:s = "xy" + b"#).tokenize().unwrap();
        assert_eq!(tokens[4].kind, TokenKind::Str("xy".into()));
        assert_eq!(tokens[4].span, crate::token::Span::new(1, 7));
        assert_eq!(tokens[5].kind, TokenKind::Plus);
        assert_eq!(tokens[5].span, crate::token::Span::new(1, 12));
    }

    #[test]
    fn col_counts_chars_not_bytes() {
        let tokens = Tokenizer::new(r#"a:s = "あい" + b"#).tokenize().unwrap();
        assert_eq!(tokens[5].kind, TokenKind::Plus);
        assert_eq!(tokens[5].span, crate::token::Span::new(1, 12));
    }

    #[test]
    fn unterminated_string_at_eof() {
        let err = Tokenizer::new(r#"O "abc"#).tokenize().unwrap_err();
        assert_eq!(err, LexError::new(LexErrorKind::UnterminatedString, 1, 3));
    }

    #[test]
    fn unterminated_string_at_newline() {
        let err = Tokenizer::new("O \"abc\n\"").tokenize().unwrap_err();
        assert_eq!(err, LexError::new(LexErrorKind::UnterminatedString, 1, 3));
    }

    #[test]
    fn backslash_at_eof_is_unterminated() {
        let err = Tokenizer::new("\"abc\\").tokenize().unwrap_err();
        assert_eq!(err, LexError::new(LexErrorKind::UnterminatedString, 1, 1));
    }

    #[test]
    fn invalid_escape_is_error() {
        let err = Tokenizer::new(r#""a\qb""#).tokenize().unwrap_err();
        assert_eq!(
            err,
            LexError::new(LexErrorKind::InvalidEscape { ch: 'q' }, 1, 3)
        );
    }

    #[test]
    fn nul_escape_is_rejected() {
        let err = Tokenizer::new(r#""a\0""#).tokenize().unwrap_err();
        assert!(matches!(err.kind, LexErrorKind::InvalidEscape { ch: '0' }));
    }

    #[test]
    fn span_tracks_line_and_col() {
        let tokens = Tokenizer::new("a\n  b").tokenize().unwrap();
        // a @ 1:1, NEWLINE @ 1:2, b @ 2:3, EOF @ 2:4
        assert_eq!(tokens[0].span, crate::token::Span::new(1, 1));
        assert_eq!(tokens[2].span, crate::token::Span::new(2, 3));
    }

    #[test]
    fn bool_literals() {
        assert_eq!(
            kinds("x:b = Y\ny = N"),
            vec![
                TokenKind::Ident('x'),
                TokenKind::Colon,
                TokenKind::TypeChar('b'),
                TokenKind::Eq,
                TokenKind::Bool(true),
                TokenKind::Newline,
                TokenKind::Ident('y'),
                TokenKind::Eq,
                TokenKind::Bool(false),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn t_is_not_a_bool_literal() {
        let err = Tokenizer::new("T").tokenize().unwrap_err();
        assert_eq!(
            err,
            LexError::new(LexErrorKind::UnknownInstruction { ch: 'T' }, 1, 1)
        );
    }

    #[test]
    fn logical_operators() {
        assert_eq!(
            kinds("!a & b | c"),
            vec![
                TokenKind::Bang,
                TokenKind::Ident('a'),
                TokenKind::Amp,
                TokenKind::Ident('b'),
                TokenKind::Pipe,
                TokenKind::Ident('c'),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn doubled_logical_operators_are_separate_tokens() {
        // && / || は H1 には無い。1 文字ずつのトークンになり、構文解析で弾かれる
        assert_eq!(
            kinds("&&||"),
            vec![
                TokenKind::Amp,
                TokenKind::Amp,
                TokenKind::Pipe,
                TokenKind::Pipe,
                TokenKind::Eof,
            ]
        );
    }
}
