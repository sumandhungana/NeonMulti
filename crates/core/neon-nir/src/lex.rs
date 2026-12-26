//! Splits NIR text into tokens.

use std::fmt;
use std::iter::Peekable;
use std::str::Chars;

use crate::parse::{ParseError, ParseErrorKind};

/// A place in the text, with both parts starting at 1. Columns count characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Position {
    pub(crate) line: usize,
    pub(crate) column: usize,
}

/// How the text refers to an SSA value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ValueLabel {
    Named(String),
    Numbered(u32),
}

impl fmt::Display for ValueLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => write!(f, "%{name}"),
            Self::Numbered(number) => write!(f, "%{number}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// A plain identifier, keyword or mnemonic; may contain dots.
    Word(String),
    /// A quoted string, unescaped.
    Quoted(String),
    /// Text that starts like a number; validated where it is used.
    Number(String),
    /// `%value`
    Value(ValueLabel),
    /// `@function`
    Function(String),
    /// `$heap_type`
    HeapType(String),
    /// `&data`
    Data(String),
    /// `!global`
    Global(String),
    /// `->`
    Arrow,
    Punctuation(char),
    Newline,
    End,
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Word(text) | Self::Number(text) => write!(f, "`{text}`"),
            Self::Quoted(text) => write!(f, "{text:?}"),
            Self::Value(label) => write!(f, "`{label}`"),
            Self::Function(name) => write!(f, "`@{name}`"),
            Self::HeapType(name) => write!(f, "`${name}`"),
            Self::Data(name) => write!(f, "`&{name}`"),
            Self::Global(name) => write!(f, "`!{name}`"),
            Self::Arrow => f.write_str("`->`"),
            Self::Punctuation(character) => write!(f, "`{character}`"),
            Self::Newline => f.write_str("end of line"),
            Self::End => f.write_str("end of input"),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) position: Position,
}

/// Splits text into tokens. The last one is always [`TokenKind::End`].
pub(crate) fn tokenize(text: &str) -> Result<Vec<Token>, ParseError> {
    let mut lexer = Lexer {
        characters: text.chars().peekable(),
        position: Position { line: 1, column: 1 },
    };
    let mut tokens = Vec::new();
    loop {
        let token = lexer.token()?;
        let is_end = token.kind == TokenKind::End;
        tokens.push(token);
        if is_end {
            return Ok(tokens);
        }
    }
}

struct Lexer<'a> {
    characters: Peekable<Chars<'a>>,
    position: Position,
}

impl Lexer<'_> {
    fn bump(&mut self) -> Option<char> {
        let character = self.characters.next()?;
        if character == '\n' {
            self.position.line += 1;
            self.position.column = 1;
        } else {
            self.position.column += 1;
        }
        Some(character)
    }

    fn take_while(&mut self, accepts: impl Fn(char) -> bool) -> String {
        let mut text = String::new();
        while let Some(&next) = self.characters.peek()
            && accepts(next)
        {
            text.push(next);
            self.bump();
        }
        text
    }

    fn token(&mut self) -> Result<Token, ParseError> {
        self.take_while(|c| matches!(c, ' ' | '\t' | '\r'));
        if self.characters.peek() == Some(&';') {
            self.take_while(|c| c != '\n');
        }
        let position = self.position;
        let Some(&first) = self.characters.peek() else {
            return Ok(Token {
                kind: TokenKind::End,
                position,
            });
        };
        let kind = match first {
            '\n' => {
                self.bump();
                TokenKind::Newline
            }
            '"' => TokenKind::Quoted(self.quoted()?),
            '%' => {
                self.bump();
                if self.characters.peek().is_some_and(char::is_ascii_digit) {
                    let digits = self.take_while(|c| c.is_ascii_digit());
                    let number = digits
                        .parse()
                        .map_err(|_| ParseErrorKind::InvalidNumber(digits).at(position))?;
                    TokenKind::Value(ValueLabel::Numbered(number))
                } else {
                    TokenKind::Value(ValueLabel::Named(self.name(first, position)?))
                }
            }
            '@' => {
                self.bump();
                TokenKind::Function(self.name(first, position)?)
            }
            '$' => {
                self.bump();
                TokenKind::HeapType(self.name(first, position)?)
            }
            '&' => {
                self.bump();
                TokenKind::Data(self.name(first, position)?)
            }
            '!' => {
                self.bump();
                TokenKind::Global(self.name(first, position)?)
            }
            '(' | ')' | '{' | '}' | ',' | ':' | '=' => {
                self.bump();
                TokenKind::Punctuation(first)
            }
            '-' | '0'..='9' => self.number_or_arrow(),
            c if is_word_start(c) => TokenKind::Word(self.take_while(is_word_part)),
            c => return Err(ParseErrorKind::UnexpectedCharacter(c).at(position)),
        };
        Ok(Token { kind, position })
    }

    /// Reads the name after a sigil.
    fn name(&mut self, sigil: char, start: Position) -> Result<String, ParseError> {
        match self.characters.peek() {
            Some('"') => self.quoted(),
            Some(&c) if is_word_start(c) => Ok(self.take_while(is_word_part)),
            _ => Err(ParseErrorKind::UnexpectedCharacter(sigil).at(start)),
        }
    }

    fn number_or_arrow(&mut self) -> TokenKind {
        let mut text = String::new();
        text.extend(self.bump());
        if text == "-" && self.characters.peek() == Some(&'>') {
            self.bump();
            return TokenKind::Arrow;
        }
        while let Some(&next) = self.characters.peek() {
            let is_exponent_sign = matches!(next, '+' | '-') && text.ends_with(['e', 'E']);
            if !is_word_part(next) && !is_exponent_sign {
                break;
            }
            text.push(next);
            self.bump();
        }
        TokenKind::Number(text)
    }

    fn quoted(&mut self) -> Result<String, ParseError> {
        let start = self.position;
        self.bump();
        let mut text = String::new();
        loop {
            let position = self.position;
            match self.characters.peek() {
                None | Some('\n') => return Err(ParseErrorKind::UnterminatedString.at(start)),
                Some('"') => {
                    self.bump();
                    return Ok(text);
                }
                Some('\\') => {
                    self.bump();
                    let character = self
                        .escape()
                        .ok_or_else(|| ParseErrorKind::InvalidEscape.at(position))?;
                    text.push(character);
                }
                Some(_) => text.extend(self.bump()),
            }
        }
    }

    /// Reads the part of an escape sequence after the backslash.
    fn escape(&mut self) -> Option<char> {
        match self.characters.next_if(|c| matches!(c, '"' | '\\' | 'u'))? {
            'u' => {
                self.position.column += 1;
                self.characters.next_if_eq(&'{')?;
                self.position.column += 1;
                let digits = self.take_while(|c| c.is_ascii_hexdigit());
                self.characters.next_if_eq(&'}')?;
                self.position.column += 1;
                char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
            }
            character => {
                self.position.column += 1;
                Some(character)
            }
        }
    }
}

/// Returns whether a character can start an unquoted name.
pub(crate) const fn is_word_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_'
}

/// Returns whether a character can continue an unquoted name.
pub(crate) const fn is_word_part(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_' || character == '.'
}
