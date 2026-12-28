//! Splits Java source code into tokens.

use std::fmt;

use crate::ast::Literal;
use crate::error::{JavaError, Position};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TokenKind {
    Identifier(String),
    Keyword(&'static str),
    Literal(Literal),
    /// 2147483648 or 9223372036854775808L, valid only after a minus sign.
    MinimumInt,
    MinimumLong,
    /// An operator or separator.
    Symbol(&'static str),
    End,
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Identifier(name) => write!(f, "`{name}`"),
            Self::Keyword(text) | Self::Symbol(text) => write!(f, "`{text}`"),
            Self::Literal(_) | Self::MinimumInt | Self::MinimumLong => f.write_str("a literal"),
            Self::End => f.write_str("end of file"),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) position: Position,
}

const KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "_",
];

/// Longer symbols come before their prefixes.
const SYMBOLS: &[&str] = &[
    ">>>=", "<<=", ">>=", ">>>", "...", "->", "::", "++", "--", "&&", "||", "==", "!=", "<=", ">=",
    "+=", "-=", "*=", "/=", "&=", "|=", "^=", "%=", "<<", ">>", "(", ")", "{", "}", "[", "]", ";",
    ",", ".", "@", "=", ">", "<", "!", "~", "?", ":", "+", "-", "*", "/", "&", "|", "^", "%",
];

/// Splits source code into tokens. The last one is always [`TokenKind::End`].
pub(crate) fn tokenize(source: &str, file: u32) -> Result<Vec<Token>, JavaError> {
    let mut lexer = Lexer {
        rest: source.strip_prefix('\u{feff}').unwrap_or(source),
        position: Position {
            file,
            line: 1,
            column: 1,
        },
    };
    let mut tokens = Vec::new();
    loop {
        lexer.skip_space()?;
        let position = lexer.position;
        let kind = lexer.token()?;
        let is_end = kind == TokenKind::End;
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

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.rest = &self.rest[character.len_utf8()..];
        // A lone carriage return also ends a line.
        if character == '\n' || (character == '\r' && self.peek() != Some('\n')) {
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

    fn skip_space(&mut self) -> Result<(), JavaError> {
        loop {
            self.take_while(|c| matches!(c, ' ' | '\t' | '\x0c' | '\r' | '\n'));
            let start = self.position;
            if self.eat("//") {
                self.take_while(|c| !matches!(c, '\r' | '\n'));
            } else if self.eat("/*") {
                while !self.eat("*/") {
                    if self.bump().is_none() {
                        return start.syntax("unterminated comment");
                    }
                }
            } else {
                return Ok(());
            }
        }
    }

    fn token(&mut self) -> Result<TokenKind, JavaError> {
        let position = self.position;
        let Some(first) = self.peek() else {
            return Ok(TokenKind::End);
        };
        let second = self.rest.chars().nth(1);
        if first.is_ascii_digit() || (first == '.' && second.is_some_and(|c| c.is_ascii_digit())) {
            return self.number();
        }
        if first.is_alphabetic() || matches!(first, '_' | '$') {
            let word = self.take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '$'));
            return Ok(match word {
                "true" => TokenKind::Literal(Literal::Boolean(true)),
                "false" => TokenKind::Literal(Literal::Boolean(false)),
                "null" => TokenKind::Literal(Literal::Null),
                _ => match KEYWORDS.iter().find(|&&keyword| keyword == word) {
                    Some(keyword) => TokenKind::Keyword(keyword),
                    None => TokenKind::Identifier(word.to_owned()),
                },
            });
        }
        if self.rest.starts_with("\"\"\"") {
            return self.text_block();
        }
        if first == '"' {
            return self.text();
        }
        if first == '\'' {
            return self.character();
        }
        if first == '\\' {
            return position.unsupported("Unicode escapes outside of literals");
        }
        match SYMBOLS.iter().find(|symbol| self.eat(symbol)) {
            Some(symbol) => Ok(TokenKind::Symbol(symbol)),
            None => position.syntax(format!("illegal character {first:?}")),
        }
    }

    /// Reads a text block. Spaces that all lines begin with, and those that lines end with, do
    /// not belong to the text.
    fn text_block(&mut self) -> Result<TokenKind, JavaError> {
        let start = self.position;
        self.eat("\"\"\"");
        self.take_while(|c| matches!(c, ' ' | '\t' | '\u{c}'));
        if !(self.eat("\r\n") || self.eat("\n") || self.eat("\r")) {
            return start.syntax("a text block begins on the line after `\"\"\"`");
        }
        let mut raw = String::new();
        while !self.eat("\"\"\"") {
            match self.bump() {
                Some('\\') => {
                    raw.push('\\');
                    raw.extend(self.bump());
                }
                Some(character) => raw.push(character),
                None => return start.syntax("unterminated text block"),
            }
        }
        let raw = raw.replace("\r\n", "\n").replace('\r', "\n");
        let is_space = |c: char| c <= ' ';
        let lines: Vec<&str> = raw.split('\n').collect();
        let last = lines.len() - 1;
        let indentation = lines
            .iter()
            .enumerate()
            // The last line counts even if there is nothing but the delimiter.
            .filter(|(index, line)| *index == last || !line.chars().all(is_space))
            .map(|(_, line)| line.chars().take_while(|&c| is_space(c)).count())
            .min()
            .unwrap_or(0);
        let lines: Vec<String> = lines
            .into_iter()
            .map(|line| {
                let line: String = line.chars().skip(indentation).collect();
                line.trim_end_matches(is_space).to_owned()
            })
            .collect();
        let text = lines.join("\n");
        let mut lexer = Lexer {
            rest: &text,
            position: start,
        };
        let mut units = Vec::new();
        while lexer.peek().is_some() {
            // A backslash at the end of a line joins it with the next one.
            if !lexer.eat("\\\n") {
                lexer.literal_character(&mut units)?;
            }
        }
        Ok(TokenKind::Literal(Literal::Text(units)))
    }

    fn text(&mut self) -> Result<TokenKind, JavaError> {
        let start = self.position;
        self.bump();
        let mut units = Vec::new();
        while !self.eat("\"") {
            if matches!(self.peek(), None | Some('\r' | '\n')) {
                return start.syntax("unterminated string literal");
            }
            self.literal_character(&mut units)?;
        }
        Ok(TokenKind::Literal(Literal::Text(units)))
    }

    fn character(&mut self) -> Result<TokenKind, JavaError> {
        let start = self.position;
        self.bump();
        let mut units = Vec::new();
        if !matches!(self.peek(), None | Some('\'' | '\r' | '\n')) {
            self.literal_character(&mut units)?;
        }
        match (&units[..], self.eat("'")) {
            (&[unit], true) => Ok(TokenKind::Literal(Literal::Char(unit))),
            _ => start.syntax("a character literal must contain exactly one character"),
        }
    }

    /// Reads one possibly escaped character of a literal as UTF-16.
    fn literal_character(&mut self, units: &mut Vec<u16>) -> Result<(), JavaError> {
        let position = self.position;
        let character = match self.bump() {
            Some('\\') => match self.bump() {
                Some('b') => '\u{8}',
                Some('t') => '\t',
                Some('n') => '\n',
                Some('f') => '\u{c}',
                Some('r') => '\r',
                Some('s') => ' ',
                Some(c @ ('"' | '\'' | '\\')) => c,
                Some(c @ '0'..='7') => {
                    // Up to three octal digits, not exceeding 377.
                    let mut value = c as u16 - '0' as u16;
                    let more = if c <= '3' { 2 } else { 1 };
                    for _ in 0..more {
                        let Some(digit @ '0'..='7') = self.peek() else {
                            break;
                        };
                        value = value * 8 + (digit as u16 - '0' as u16);
                        self.bump();
                    }
                    units.push(value);
                    return Ok(());
                }
                Some('u') => {
                    self.take_while(|c| c == 'u');
                    let digits: String = self.rest.chars().take(4).collect();
                    let is_hex = digits.len() == 4 && digits.chars().all(|c| c.is_ascii_hexdigit());
                    let Some(unit) = u16::from_str_radix(&digits, 16).ok().filter(|_| is_hex)
                    else {
                        return position.syntax("invalid Unicode escape");
                    };
                    // Java replaces these escapes before it looks for literals, so
                    // they would end the literal or start another escape.
                    if matches!(unit, 0x0a | 0x0d | 0x22 | 0x27 | 0x5c) {
                        return position
                            .unsupported("Unicode escapes of quotes, `\\` and line ends");
                    }
                    self.eat(&digits);
                    units.push(unit);
                    return Ok(());
                }
                _ => return position.syntax("invalid escape sequence"),
            },
            Some(character) => character,
            None => return position.syntax("unterminated literal"),
        };
        units.extend_from_slice(character.encode_utf16(&mut [0; 2]));
        Ok(())
    }

    fn number(&mut self) -> Result<TokenKind, JavaError> {
        let position = self.position;
        let radix = if self.eat("0x") || self.eat("0X") {
            16
        } else if self.eat("0b") || self.eat("0B") {
            2
        } else {
            10
        };
        let digits = self.take_while(|c| c.is_digit(radix) || c == '_');
        if radix == 16 && matches!(self.peek(), Some('.' | 'p' | 'P')) {
            return position.unsupported("hexadecimal floating-point literals");
        }
        if radix == 10
            && (matches!(self.peek(), Some('e' | 'E' | 'f' | 'F' | 'd' | 'D'))
                || self.peek() == Some('.'))
        {
            return self.floating(position, digits);
        }
        let is_long = self.eat("L") || self.eat("l");
        self.end_number(position)?;

        let is_octal = radix == 10 && digits.len() > 1 && digits.starts_with('0');
        let radix = if is_octal { 8 } else { radix };
        if digits.is_empty() || digits.ends_with('_') || (!is_octal && digits.starts_with('_')) {
            return position.syntax("invalid number");
        }
        let digits = digits.replace('_', "");
        if !digits.chars().all(|c| c.is_digit(radix)) {
            return position.syntax("invalid octal number");
        }
        let Ok(value) = u64::from_str_radix(&digits, radix) else {
            return position.semantic("integer number too large");
        };
        // Only decimal literals must fit the positive range.
        let literal = if is_long {
            match i64::try_from(value) {
                Ok(value) => Literal::Long(value),
                Err(_) if radix != 10 => Literal::Long(value.cast_signed()),
                Err(_) if value == 1 << 63 => return Ok(TokenKind::MinimumLong),
                Err(_) => return position.semantic("integer number too large"),
            }
        } else {
            match (i32::try_from(value), u32::try_from(value)) {
                (Ok(value), _) => Literal::Int(value),
                (_, Ok(value)) if radix != 10 => Literal::Int(value.cast_signed()),
                _ if radix == 10 && value == 1 << 31 => return Ok(TokenKind::MinimumInt),
                _ => return position.semantic("integer number too large"),
            }
        };
        Ok(TokenKind::Literal(literal))
    }

    fn floating(&mut self, position: Position, whole: &str) -> Result<TokenKind, JavaError> {
        let mut text = whole.to_owned();
        let mut parts = vec![whole];
        if self.eat(".") {
            let fraction = self.take_while(|c| c.is_ascii_digit() || c == '_');
            text = format!("{text}.{fraction}");
            parts.push(fraction);
        }
        if self.eat("e") || self.eat("E") {
            let sign = self.take_while(|c| matches!(c, '+' | '-'));
            let exponent = self.take_while(|c| c.is_ascii_digit() || c == '_');
            if sign.len() > 1 || exponent.is_empty() {
                return position.syntax("invalid number");
            }
            text = format!("{text}e{sign}{exponent}");
            parts.push(exponent);
        }
        if parts
            .iter()
            .any(|part| part.starts_with('_') || part.ends_with('_'))
        {
            return position.syntax("invalid number");
        }
        let text = text.replace('_', "");
        let is_zero = !text
            .split('e')
            .next()
            .is_some_and(|mantissa| mantissa.contains(|c: char| matches!(c, '1'..='9')));
        let is_float = self.eat("f") || self.eat("F");
        if !is_float && !self.eat("d") {
            self.eat("D");
        }
        self.end_number(position)?;
        let (literal, magnitude) = if is_float {
            let value: f32 = text.parse().unwrap_or(f32::INFINITY);
            (Literal::Float(value), f64::from(value))
        } else {
            let value: f64 = text.parse().unwrap_or(f64::INFINITY);
            (Literal::Double(value), value)
        };
        if magnitude.is_infinite() {
            return position.semantic("floating-point number too large");
        }
        if magnitude == 0.0 && !is_zero {
            return position.semantic("floating-point number too small");
        }
        Ok(TokenKind::Literal(literal))
    }

    /// Rejects letters and digits directly after a number.
    fn end_number(&self, position: Position) -> Result<(), JavaError> {
        match self.peek() {
            Some(c) if c.is_alphanumeric() || c == '_' => position.syntax("invalid number"),
            _ => Ok(()),
        }
    }
}
