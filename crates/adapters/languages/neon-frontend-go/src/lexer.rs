//! Splits Go source code into tokens, and inserts the semicolons that Go lets one leave out.

use std::fmt;

use crate::ast::Literal;
use crate::error::{GoError, Position};
use crate::number::Number;

/// The most digits in a number, as in Go's own compiler.
const MAXIMUM_DIGITS: usize = 10_000;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TokenKind {
    Identifier(String),
    Keyword(&'static str),
    Literal(Literal),
    /// An operator or separator.
    Symbol(&'static str),
    /// The end of a line that ends a statement, or the end of the file after one.
    LineEnd,
    End,
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Identifier(name) => write!(f, "`{name}`"),
            Self::Keyword(text) | Self::Symbol(text) => write!(f, "`{text}`"),
            Self::Literal(_) => f.write_str("a literal"),
            Self::LineEnd => f.write_str("end of line"),
            Self::End => f.write_str("end of file"),
        }
    }
}

impl TokenKind {
    /// Whether the end of a line after this token ends a statement.
    fn ends_statement(&self) -> bool {
        match self {
            Self::Identifier(_) | Self::Literal(_) => true,
            Self::Keyword(text) => {
                matches!(*text, "break" | "continue" | "fallthrough" | "return")
            }
            Self::Symbol(text) => matches!(*text, "++" | "--" | ")" | "]" | "}"),
            Self::LineEnd | Self::End => false,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) position: Position,
}

const KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];

/// Longer symbols come before their prefixes.
const SYMBOLS: &[&str] = &[
    "<<=", ">>=", "&^=", "...", "&&", "||", "<-", "++", "--", "==", "!=", "<=", ">=", ":=", "+=",
    "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<", ">>", "&^", "(", ")", "{", "}", "[", "]", ";",
    ",", ".", ":", "=", "<", ">", "!", "~", "+", "-", "*", "/", "%", "&", "|", "^",
];

/// Splits source code into tokens. The last one is always [`TokenKind::End`].
pub(crate) fn tokenize(source: &str, is_library: bool) -> Result<Vec<Token>, GoError> {
    let mut lexer = Lexer {
        rest: source.strip_prefix('\u{feff}').unwrap_or(source),
        position: Position {
            line: 1,
            column: 1,
            is_library,
        },
    };
    let mut tokens: Vec<Token> = Vec::new();
    loop {
        let before = lexer.position;
        let has_line_end = lexer.skip_space()?;
        let position = lexer.position;
        let kind = lexer.token()?;
        let is_end = kind == TokenKind::End;
        if (has_line_end || is_end) && tokens.last().is_some_and(|last| last.kind.ends_statement())
        {
            tokens.push(Token {
                kind: TokenKind::LineEnd,
                position: before,
            });
        }
        tokens.push(Token { kind, position });
        if is_end {
            return Ok(tokens);
        }
    }
}

struct Lexer<'a> {
    rest: &'a str,
    position: Position,
}

fn is_letter(character: char) -> bool {
    character.is_alphabetic() || character == '_'
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.rest = &self.rest[character.len_utf8()..];
        if character == '\n' {
            self.position.line += 1;
            self.position.column = 1;
        } else {
            self.position.column += 1;
        }
        Some(character)
    }

    fn eat(&mut self, text: &str) -> bool {
        let found = self.rest.starts_with(text);
        if found {
            for _ in text.chars() {
                self.bump();
            }
        }
        found
    }

    fn take_while(&mut self, accepts: impl Fn(char) -> bool) -> &'a str {
        let start = self.rest;
        while self.peek().is_some_and(&accepts) {
            self.bump();
        }
        &start[..start.len() - self.rest.len()]
    }

    /// Skips spaces and comments, and returns whether a line ended there.
    fn skip_space(&mut self) -> Result<bool, GoError> {
        let line = self.position.line;
        loop {
            self.take_while(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
            let start = self.position;
            if self.eat("//") {
                self.take_while(|c| c != '\n');
            } else if self.eat("/*") {
                while !self.eat("*/") {
                    if self.bump().is_none() {
                        return start.syntax("comment not terminated");
                    }
                }
            } else {
                return Ok(self.position.line > line);
            }
        }
    }

    fn token(&mut self) -> Result<TokenKind, GoError> {
        let position = self.position;
        let Some(first) = self.peek() else {
            return Ok(TokenKind::End);
        };
        let second = self.rest.chars().nth(1);
        if first.is_ascii_digit() || (first == '.' && second.is_some_and(|c| c.is_ascii_digit())) {
            return self.number();
        }
        if is_letter(first) {
            let word = self.take_while(|c| is_letter(c) || c.is_numeric());
            return Ok(match KEYWORDS.iter().find(|&&keyword| keyword == word) {
                Some(keyword) => TokenKind::Keyword(keyword),
                None => TokenKind::Identifier(word.to_owned()),
            });
        }
        match first {
            '"' => self.text(),
            '`' => self.raw_text(),
            '\'' => self.rune(),
            _ => match SYMBOLS.iter().find(|symbol| self.eat(symbol)) {
                Some(symbol) => Ok(TokenKind::Symbol(symbol)),
                None => position.syntax(format!("invalid character {first:?}")),
            },
        }
    }

    fn number(&mut self) -> Result<TokenKind, GoError> {
        let start = self.position;
        let mut base = 10;
        if self.peek() == Some('0') {
            for (prefixes, prefix_base) in
                [(["0x", "0X"], 16), (["0b", "0B"], 2), (["0o", "0O"], 8)]
            {
                if prefixes.iter().any(|prefix| self.eat(prefix)) {
                    base = prefix_base;
                }
            }
        }
        let has_prefix = base != 10;
        let is_digit = move |c: char| c == '_' || c.is_digit(base.max(10));
        let mut whole = self.take_while(is_digit);
        let mut fraction = "";
        let mut is_float = self.peek() == Some('.');
        if is_float {
            if matches!(base, 2 | 8) {
                return start.syntax("invalid radix point in a binary or octal literal");
            }
            self.bump();
            fraction = self.take_while(is_digit);
        }
        // Underscores can only separate digits, or the prefix from them.
        let is_separated = |digits: &str, may_begin: bool| {
            !(digits.contains("__")
                || digits.ends_with('_')
                || (digits.starts_with('_') && !may_begin))
        };
        if !is_separated(whole, has_prefix) || !is_separated(fraction, false) {
            return start.syntax("`_` must separate successive digits");
        }
        let digits = format!("{whole}{fraction}").replace('_', "");
        let fraction_length = fraction.chars().filter(|&c| c != '_').count();
        if digits.is_empty() {
            return start.syntax("a number has no digits");
        }
        if digits.len() > MAXIMUM_DIGITS {
            return start.syntax("excessively long constant");
        }

        let mut exponent = 0;
        let marks = if base == 16 { ['p', 'P'] } else { ['e', 'E'] };
        let has_exponent =
            matches!(base, 10 | 16) && self.peek().is_some_and(|c| marks.contains(&c));
        if has_exponent {
            is_float = true;
            self.bump();
            let is_negative = self.eat("-");
            if !is_negative {
                self.eat("+");
            }
            let text = self.take_while(|c| c == '_' || c.is_ascii_digit());
            if text.is_empty() {
                return start.syntax("exponent has no digits");
            }
            if !is_separated(text, false) {
                return start.syntax("`_` must separate successive digits");
            }
            // Numbers beyond any limit stay beyond it.
            let value = text.replace('_', "").parse().unwrap_or(i64::MAX / 2);
            exponent = if is_negative { -value } else { value };
        } else if is_float && base == 16 {
            return start.syntax("hexadecimal mantissa requires a `p` exponent");
        }
        if self.peek() == Some('i') {
            return start.unsupported("complex numbers");
        }
        if !is_float && !has_prefix && whole.len() > 1 && whole.starts_with('0') {
            base = 8;
            whole = &whole[1..];
        }
        if let Some(digit) = whole.chars().find(|&c| c != '_' && !c.is_digit(base)) {
            return start.syntax(format!(
                "invalid digit `{digit}` in a literal of base {base}"
            ));
        }
        let (scale, zeros) = if base == 16 {
            (2, exponent - 4 * fraction_length as i64)
        } else {
            (10, exponent - fraction_length as i64)
        };
        let Some(value) = Number::parse(&digits, base, scale, zeros) else {
            return start.unsupported("constants this large or precise");
        };
        Ok(TokenKind::Literal(if is_float {
            Literal::Float(value)
        } else {
            Literal::Integer(value)
        }))
    }

    fn text(&mut self) -> Result<TokenKind, GoError> {
        let start = self.position;
        self.bump();
        let mut bytes = Vec::new();
        while !self.eat("\"") {
            match self.peek() {
                None | Some('\n') => return start.syntax("string not terminated"),
                Some('\\') => match self.escape('"')? {
                    Escape::Byte(byte) => bytes.push(byte),
                    Escape::Character(character) => push_character(&mut bytes, character),
                },
                Some(character) => {
                    self.bump();
                    push_character(&mut bytes, character);
                }
            }
        }
        Ok(TokenKind::Literal(Literal::Text(bytes)))
    }

    fn raw_text(&mut self) -> Result<TokenKind, GoError> {
        let start = self.position;
        self.bump();
        let text = self.take_while(|c| c != '`');
        if !self.eat("`") {
            return start.syntax("string not terminated");
        }
        let text = text.replace('\r', "");
        Ok(TokenKind::Literal(Literal::Text(text.into_bytes())))
    }

    fn rune(&mut self) -> Result<TokenKind, GoError> {
        let start = self.position;
        self.bump();
        let character = match self.peek() {
            Some('\'') => return start.syntax("empty rune literal or unescaped `'`"),
            None | Some('\n') => return start.syntax("rune literal not terminated"),
            Some('\\') => match self.escape('\'')? {
                Escape::Byte(byte) => char::from(byte),
                Escape::Character(character) => character,
            },
            Some(character) => {
                self.bump();
                character
            }
        };
        if self.eat("'") {
            Ok(TokenKind::Literal(Literal::Rune(character)))
        } else {
            start.syntax("a rune literal must contain exactly one character")
        }
    }

    /// Reads a character after a backslash in a literal with the given quotes.
    fn escape(&mut self, quote: char) -> Result<Escape, GoError> {
        let start = self.position;
        self.bump();
        let first = self.peek();
        let (base, length) = match first {
            Some('x') => (16, 2),
            Some('u') => (16, 4),
            Some('U') => (16, 8),
            Some('0'..='7') => (8, 3),
            _ => {
                self.bump();
                return Ok(Escape::Character(match first {
                    Some('a') => '\u{7}',
                    Some('b') => '\u{8}',
                    Some('f') => '\u{c}',
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some('v') => '\u{b}',
                    Some('\\') => '\\',
                    Some(c) if c == quote => c,
                    _ => return start.syntax("unknown escape"),
                }));
            }
        };
        if base == 16 {
            self.bump();
        }
        let mut value: u32 = 0;
        for _ in 0..length {
            let Some(digit) = self.peek().and_then(|c| c.to_digit(base)) else {
                return start.syntax("invalid character in an escape");
            };
            self.bump();
            value = value << base.ilog2() | digit;
        }
        if length <= 3 {
            return match u8::try_from(value) {
                Ok(byte) => Ok(Escape::Byte(byte)),
                Err(_) => start.syntax("octal escape is greater than 255"),
            };
        }
        match char::from_u32(value) {
            Some(character) => Ok(Escape::Character(character)),
            None => start.syntax("escape is invalid Unicode code point"),
        }
    }
}

enum Escape {
    /// A byte, which need not be a valid character by itself.
    Byte(u8),
    Character(char),
}

fn push_character(bytes: &mut Vec<u8>, character: char) {
    bytes.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<TokenKind> {
        let tokens = tokenize(source, false).unwrap();
        tokens.into_iter().map(|token| token.kind).collect()
    }

    #[test]
    fn line_ends_end_statements_only_after_some_tokens() {
        use TokenKind::{Identifier, Keyword, LineEnd, Symbol};
        let name = || Identifier("a".to_owned());
        assert_eq!(
            kinds("a +\na /*\n*/ return // a\n\n}"),
            [
                name(),
                Symbol("+"),
                name(),
                LineEnd,
                Keyword("return"),
                LineEnd,
                Symbol("}"),
                LineEnd,
                TokenKind::End
            ]
        );
        assert_eq!(kinds("a /* */ a")[1], name());
    }

    #[test]
    fn reads_literals() {
        let integer = |value: i64| TokenKind::Literal(Literal::Integer(value.into()));
        for (source, value) in [
            ("0", 0),
            ("0x_Ff", 255),
            ("0b101", 5),
            ("0o17", 15),
            ("017", 15),
            ("0_7", 7),
            ("1_000", 1000),
        ] {
            assert_eq!(kinds(source)[0], integer(value), "{source}");
        }
        for (source, value) in [
            ("1.5", 1.5),
            (".5", 0.5),
            ("1.", 1.0),
            ("089.5e1", 895.0),
            ("0x1.8p1", 3.0),
            ("0x10p-2", 4.0),
        ] {
            let value = Literal::Float(Number::from_f64(value));
            assert_eq!(kinds(source)[0], TokenKind::Literal(value), "{source}");
        }
        let text = |bytes: &[u8]| TokenKind::Literal(Literal::Text(bytes.to_vec()));
        assert_eq!(kinds(r#""\xff\101\u00e9\n""#)[0], text(b"\xffA\xc3\xa9\n"));
        assert_eq!(kinds("`a\\n\r\n`")[0], text(b"a\\n\n"));
        let rune = |c| TokenKind::Literal(Literal::Rune(c));
        assert_eq!(kinds(r"'\''")[0], rune('\''));
        assert_eq!(kinds(r"'\xff'")[0], rune('\u{ff}'));
    }

    #[test]
    fn rejects_invalid_tokens() {
        for (source, message) in [
            ("08", "invalid digit `8` in a literal of base 8"),
            ("0b2", "invalid digit `2` in a literal of base 2"),
            ("0x", "a number has no digits"),
            ("1__0", "`_` must separate successive digits"),
            ("1_.5", "`_` must separate successive digits"),
            ("1e", "exponent has no digits"),
            ("0x1.8", "hexadecimal mantissa requires a `p` exponent"),
            ("0b1.0", "invalid radix point in a binary or octal literal"),
            ("\"a\n\"", "string not terminated"),
            ("`a", "string not terminated"),
            ("'ab'", "a rune literal must contain exactly one character"),
            ("''", "empty rune literal or unescaped `'`"),
            ("'\\\"'", "unknown escape"),
            ("'\\ud800'", "escape is invalid Unicode code point"),
            ("\"\\400\"", "octal escape is greater than 255"),
            ("\"\\x1\"", "invalid character in an escape"),
            ("/* a", "comment not terminated"),
            ("a # b", "invalid character '#'"),
        ] {
            assert_eq!(
                tokenize(source, false).unwrap_err().message,
                message,
                "{source}"
            );
        }
    }
}
