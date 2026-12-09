use crate::error::LexError;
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
            } else {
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
            return Err(LexError::InvalidNumber {
                text: text.to_string(),
                line: start_line,
                col: start_col,
            });
        }

        let kind = if has_dot {
            text.parse::<f64>()
                .map(TokenKind::Float)
                .map_err(|_| LexError::InvalidNumber {
                    text: text.to_string(),
                    line: start_line,
                    col: start_col,
                })?
        } else {
            text.parse::<i64>()
                .map(TokenKind::Int)
                .map_err(|_| LexError::InvalidNumber {
                    text: text.to_string(),
                    line: start_line,
                    col: start_col,
                })?
        };

        Ok(Token::new(kind, start_line, start_col))
    }

    fn read_alpha(&mut self, prev_tokens: &[Token]) -> Result<Token, LexError> {
        let line = self.line;
        let col = self.col;
        let c = self.peek().expect("caller checked alpha") as char;
        self.advance();

        if c.is_ascii_uppercase() {
            if INSTRUCTIONS.contains(&c) {
                return Ok(Token::new(TokenKind::Instruction(c), line, col));
            }
            return Err(LexError::UnknownInstruction { ch: c, line, col });
        }

        // 小文字: 直前が ':' なら TypeChar、それ以外は Ident
        let prev_is_colon = matches!(prev_tokens.last(), Some(t) if t.kind == TokenKind::Colon);
        if prev_is_colon && TYPE_CHARS.contains(&c) {
            Ok(Token::new(TokenKind::TypeChar(c), line, col))
        } else {
            Ok(Token::new(TokenKind::Ident(c), line, col))
        }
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
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b':' => TokenKind::Colon,
            b',' => TokenKind::Comma,
            _ => {
                return Err(LexError::UnexpectedChar {
                    ch: c as char,
                    line,
                    col,
                });
            }
        };
        self.advance();
        Ok(Token::new(kind, line, col))
    }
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
            LexError::UnknownInstruction {
                ch: 'X',
                line: 1,
                col: 1,
            }
        );
    }

    #[test]
    fn trailing_dot_in_number_is_error() {
        let err = Tokenizer::new("3.").tokenize().unwrap_err();
        assert!(matches!(err, LexError::InvalidNumber { .. }));
    }

    #[test]
    fn unexpected_character_is_error() {
        let err = Tokenizer::new("@").tokenize().unwrap_err();
        assert_eq!(
            err,
            LexError::UnexpectedChar {
                ch: '@',
                line: 1,
                col: 1,
            }
        );
    }

    #[test]
    fn span_tracks_line_and_col() {
        let tokens = Tokenizer::new("a\n  b").tokenize().unwrap();
        // a @ 1:1, NEWLINE @ 1:2, b @ 2:3, EOF @ 2:4
        assert_eq!(tokens[0].span, crate::token::Span::new(1, 1));
        assert_eq!(tokens[2].span, crate::token::Span::new(2, 3));
    }
}
