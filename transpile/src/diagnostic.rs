//! エラーをソースの該当行付きで表示する (rustc 風)。
//!
//! ```text
//! error: variable 'm' is not declared
//!  --> foo.h1:1:3
//!   |
//! 1 | O m
//!   |   ^
//! ```

use crate::error::{LexError, ParseError, SemanticError};
use crate::token::Span;

/// フロントエンド (字句・構文・意味) のいずれかのエラー。
#[derive(Debug, PartialEq, Eq)]
pub enum CompileError {
    Lex(LexError),
    Parse(ParseError),
    Semantic(SemanticError),
}

impl CompileError {
    /// 位置を含まないメッセージ本体。
    pub fn message(&self) -> String {
        match self {
            CompileError::Lex(e) => e.kind.to_string(),
            CompileError::Parse(e) => e.kind.to_string(),
            CompileError::Semantic(e) => e.kind.to_string(),
        }
    }

    pub fn span(&self) -> Span {
        match self {
            CompileError::Lex(e) => e.span,
            CompileError::Parse(e) => e.span,
            CompileError::Semantic(e) => e.span,
        }
    }

    /// `path` はヘッダ (` --> path:line:col`) に表示するファイル名。
    /// `color` が真ならメッセージ行とキャレットを ANSI エスケープで赤くする。
    pub fn render(&self, source: &str, path: &str, color: bool) -> String {
        render(&self.message(), self.span(), source, path, color)
    }
}

impl From<LexError> for CompileError {
    fn from(e: LexError) -> Self {
        CompileError::Lex(e)
    }
}

impl From<ParseError> for CompileError {
    fn from(e: ParseError) -> Self {
        CompileError::Parse(e)
    }
}

impl From<SemanticError> for CompileError {
    fn from(e: SemanticError) -> Self {
        CompileError::Semantic(e)
    }
}

/// メッセージ・位置・ソースから診断文字列を組み立てる。末尾は改行で終わる。
///
/// `span.col` は文字単位 (tokenizer の規約)。キャレットは該当行の先頭
/// `col - 1` 文字ぶんの表示幅で揃える。タブはタブのまま残し、全角文字は 2 桁と数える。
///
/// `color` が真なら `error: ...` の行と `^` を太字の赤にする。ソース行は着色しない。
pub fn render(message: &str, span: Span, source: &str, path: &str, color: bool) -> String {
    let line_no = span.line;
    // EOF が末尾改行の次の行を指すことがあるので、範囲外は空行として扱う
    let line_text = source
        .split('\n')
        .nth(line_no.saturating_sub(1))
        .unwrap_or("")
        .trim_end_matches('\r');

    let gutter = " ".repeat(line_no.to_string().len());
    let padding = caret_padding(line_text, span.col);
    let (red, reset) = if color { (RED, RESET) } else { ("", "") };

    format!(
        "{red}error: {message}{reset}\n\
         {gutter}--> {path}:{line}:{col}\n\
         {gutter} |\n\
         {line_no} | {line_text}\n\
         {gutter} | {padding}{red}^{reset}\n",
        line = span.line,
        col = span.col,
    )
}

const RED: &str = "\x1b[1;31m";
const RESET: &str = "\x1b[0m";

fn caret_padding(line_text: &str, col: usize) -> String {
    let offset = col.saturating_sub(1);
    let mut padding = String::new();
    let mut consumed = 0;
    for ch in line_text.chars().take(offset) {
        consumed += 1;
        match ch {
            '\t' => padding.push('\t'),
            c if is_wide(c) => padding.push_str("  "),
            _ => padding.push(' '),
        }
    }
    // 行末より右 (EOF・行末の改行など) は不足分を空白で埋める
    if consumed < offset {
        padding.push_str(&" ".repeat(offset - consumed));
    }
    padding
}

/// 端末で 2 桁幅になる代表的な文字 (CJK・かな・ハングル・全角形・絵文字)。
fn is_wide(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F64F
            | 0x1F900..=0x1F9FF
            | 0x20000..=0x3FFFD
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_line_and_caret() {
        let out = render("boom", Span::new(2, 3), "a:i = 1\nO m\n", "x.h1", false);
        assert_eq!(
            out,
            "error: boom\n \
             --> x.h1:2:3\n  \
             |\n\
             2 | O m\n  \
             |   ^\n"
        );
    }

    #[test]
    fn gutter_widens_with_line_number() {
        let src = "\n".repeat(11) + "O m";
        let out = render("boom", Span::new(12, 3), &src, "x.h1", false);
        assert!(out.contains("  --> x.h1:12:3\n"), "{out}");
        assert!(out.contains("12 | O m\n"), "{out}");
        assert!(out.ends_with("   |   ^\n"), "{out}");
    }

    #[test]
    fn caret_keeps_tabs() {
        let out = render("boom", Span::new(1, 3), "\t\tm", "x.h1", false);
        assert!(out.ends_with(" | \t\t^\n"), "{out:?}");
    }

    #[test]
    fn caret_counts_wide_chars_as_two_columns() {
        // "あ" は 1 文字・表示幅 2。`+` は 11 文字目
        let src = r#"a:s = "あ" + 1"#;
        let out = render("boom", Span::new(1, 11), src, "x.h1", false);
        let caret_line = out.lines().last().unwrap();
        // "  | " の後に 'a:s = "' (7) + 'あ' (2) + '" ' (2) = 11 桁
        assert_eq!(caret_line, format!("  | {}^", " ".repeat(11)));
    }

    #[test]
    fn line_past_end_is_rendered_empty() {
        // 末尾改行の後の EOF (2:1)
        let out = render("eof", Span::new(2, 1), "F m:v () {\n", "x.h1", false);
        assert!(out.contains("2 | \n"), "{out}");
        assert!(out.ends_with("  | ^\n"), "{out}");
    }

    #[test]
    fn crlf_is_stripped() {
        let out = render("boom", Span::new(1, 3), "O m\r\nO n\r\n", "x.h1", false);
        assert!(out.contains("1 | O m\n"), "{out:?}");
    }

    #[test]
    fn color_wraps_message_and_caret_in_red() {
        let out = render("boom", Span::new(1, 3), "O m", "x.h1", true);
        assert_eq!(
            out,
            "\x1b[1;31merror: boom\x1b[0m\n \
             --> x.h1:1:3\n  \
             |\n\
             1 | O m\n  \
             |   \x1b[1;31m^\x1b[0m\n"
        );
    }
}
