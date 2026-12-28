//! The textual NIR parser.
//!
//! Text may refer to heap types, functions, blocks and values before they are
//! defined, so parsing takes several passes over the tokens: collect the names
//! of heap types and functions, parse their declarations, then parse each body.
//! Within a body, blocks and values are likewise collected first.
//!
//! Instructions do not state their result types. Each is known outright or
//! follows from a single operand, and is inferred once the body is parsed.

use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::hash::Hash;

use crate::lex::{Position, Token, TokenKind, ValueLabel, tokenize};
use crate::print::{
    binary_mnemonic, convert_mnemonic, float_predicate_mnemonic, int_predicate_mnemonic,
};
use crate::{
    BinaryOp, BlockId, Constant, ConvertOp, Data, DataId, Field, FieldIndex, FloatPredicate,
    Function, FunctionId, GlobalId, HeapType, HeapTypeId, HeapTypeKind, Instruction,
    InstructionKind, IntPredicate, JumpTarget, Module, NirVersion, Signature, SourceFileId,
    SourceLocation, Terminator, TerminatorKind, Type, ValueId,
};

/// Why text is not valid NIR.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseErrorKind {
    /// A character that cannot start a token.
    UnexpectedCharacter(char),
    /// A quoted string does not end on the line it starts on.
    UnterminatedString,
    /// A backslash in a string is not followed by `"`, `\` or `u{...}`.
    InvalidEscape,
    /// Something other than what the grammar requires.
    Expected {
        /// What the grammar requires.
        expected: &'static str,
        /// What the text contains.
        found: String,
    },
    /// The module uses an NIR version this crate does not understand.
    UnsupportedVersion(NirVersion),
    /// A number is malformed or out of range for its type.
    InvalidNumber(String),
    /// There is no type with this name.
    UnknownType(String),
    /// There is no instruction with this mnemonic.
    UnknownInstruction(String),
    /// A name is used that nothing defines.
    Undefined(String),
    /// A name is defined more than once.
    Duplicate(String),
    /// An object type has no field with this name.
    UnknownField(String),
    /// A field access is applied to a value that is not an object reference.
    NotAnObject,
    /// An element access is applied to a value that is not an array reference.
    NotAnArray,
    /// A result is assigned from an instruction that produces nothing.
    NoResult,
    /// The type of a value depends on itself.
    CyclicType(String),
    /// A block ends without a terminator.
    MissingTerminator,
}

impl ParseErrorKind {
    pub(crate) const fn at(self, position: Position) -> ParseError {
        ParseError {
            kind: self,
            line: position.line,
            column: position.column,
        }
    }
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedCharacter(character) => {
                write!(f, "unexpected character {character:?}")
            }
            Self::UnterminatedString => f.write_str("unterminated string"),
            Self::InvalidEscape => f.write_str("invalid escape sequence"),
            Self::Expected { expected, found } => write!(f, "expected {expected}, found {found}"),
            Self::UnsupportedVersion(version) => write!(
                f,
                "unsupported NIR version {version}; this parser supports {}",
                NirVersion::CURRENT
            ),
            Self::InvalidNumber(text) => write!(f, "invalid or out-of-range number `{text}`"),
            Self::UnknownType(name) => write!(f, "unknown type `{name}`"),
            Self::UnknownInstruction(name) => write!(f, "unknown instruction `{name}`"),
            Self::Undefined(name) => write!(f, "`{name}` is not defined"),
            Self::Duplicate(name) => write!(f, "`{name}` is defined more than once"),
            Self::UnknownField(name) => write!(f, "object type has no field `{name}`"),
            Self::NotAnObject => f.write_str("field access on a value that is not an object"),
            Self::NotAnArray => f.write_str("element access on a value that is not an array"),
            Self::NoResult => f.write_str("instruction does not produce a result"),
            Self::CyclicType(name) => write!(f, "type of `{name}` depends on itself"),
            Self::MissingTerminator => f.write_str("block has no terminator"),
        }
    }
}

/// The first problem found in NIR text, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// What is wrong.
    pub kind: ParseErrorKind,
    /// The line, starting at 1.
    pub line: usize,
    /// The column in characters, starting at 1.
    pub column: usize,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.kind)
    }
}

impl Error for ParseError {}

/// Parses the textual form that [`Module`]'s `Display` implementation prints.
///
/// Statements end at the end of the line, and `;` starts a comment.
///
/// Unnamed values keep the number they are written with unless the numbers
/// leave gaps, so reprinting a parsed module normally reproduces its text.
///
/// The result is not necessarily well formed: pass it to
/// [`verify_module`](crate::verify_module) before relying on it.
///
/// # Errors
///
/// Returns the first problem that keeps the text from being understood.
///
/// ```
/// let text = "\
/// module hello
///
/// function @main() -> i32 {
/// entry:
///     %result = const.i32 0
///     return %result
/// }
/// ";
/// let module = neon_nir::parse_module(text)?;
/// assert_eq!(module.to_string(), text);
/// # Ok::<(), neon_nir::ParseError>(())
/// ```
pub fn parse_module(text: &str) -> Result<Module, ParseError> {
    Parser::new(tokenize(text)?)?.module()
}

type Result<T, E = ParseError> = std::result::Result<T, E>;

/// A function whose body is yet to be parsed.
struct PendingBody {
    function: FunctionId,
    parameters: Vec<(ValueLabel, Position)>,
    /// The index of the first token after the opening brace.
    start: usize,
}

struct Parser {
    tokens: Vec<Token>,
    /// The index of the next token; never past the final `End`.
    next: usize,
    heap_types: HashMap<String, HeapTypeId>,
    data: HashMap<String, DataId>,
    globals: HashMap<String, GlobalId>,
    functions: HashMap<String, FunctionId>,
}

impl Parser {
    /// Assigns identifiers to all heap types and functions in textual order.
    fn new(tokens: Vec<Token>) -> Result<Self> {
        let mut parser = Self {
            tokens,
            next: 0,
            heap_types: HashMap::new(),
            data: HashMap::new(),
            globals: HashMap::new(),
            functions: HashMap::new(),
        };
        for index in 0..parser.tokens.len() {
            let Some(token) = parser.declared_name(index) else {
                continue;
            };
            let position = token.position;
            match token.kind.clone() {
                TokenKind::HeapType(name) => {
                    let id = HeapTypeId::from_index(parser.heap_types.len());
                    define(&mut parser.heap_types, name, id, '$', position)?;
                }
                TokenKind::Data(name) => {
                    let id = DataId::from_index(parser.data.len());
                    define(&mut parser.data, name, id, '&', position)?;
                }
                TokenKind::Global(name) => {
                    let id = GlobalId::from_index(parser.globals.len());
                    define(&mut parser.globals, name, id, '!', position)?;
                }
                TokenKind::Function(name) => {
                    let id = FunctionId::from_index(parser.functions.len());
                    define(&mut parser.functions, name, id, '@', position)?;
                }
                _ => {}
            }
        }
        Ok(parser)
    }

    // Token access

    fn kind(&self, index: usize) -> &TokenKind {
        self.tokens
            .get(index)
            .map_or(&TokenKind::End, |token| &token.kind)
    }

    fn peek(&self) -> &TokenKind {
        self.kind(self.next)
    }

    fn position(&self) -> Position {
        self.tokens[self.next].position
    }

    fn bump(&mut self) {
        if self.next + 1 < self.tokens.len() {
            self.next += 1;
        }
    }

    fn expected<T>(&self, expected: &'static str) -> Result<T> {
        let found = self.peek().to_string();
        Err(ParseErrorKind::Expected { expected, found }.at(self.position()))
    }

    fn is_word(&self, index: usize, word: &str) -> bool {
        matches!(self.kind(index), TokenKind::Word(text) if text == word)
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let found = self.is_word(self.next, word);
        if found {
            self.bump();
        }
        found
    }

    fn eat(&mut self, character: char) -> bool {
        let found = *self.peek() == TokenKind::Punctuation(character);
        if found {
            self.bump();
        }
        found
    }

    fn expect(&mut self, character: char) -> Result<()> {
        if self.eat(character) {
            return Ok(());
        }
        self.expected(match character {
            '(' => "`(`",
            ')' => "`)`",
            '{' => "`{`",
            '}' => "`}`",
            ',' => "`,`",
            ':' => "`:`",
            _ => "`=`",
        })
    }

    fn end_line(&mut self) -> Result<()> {
        match self.peek() {
            TokenKind::Newline => {
                self.bump();
                Ok(())
            }
            TokenKind::End => Ok(()),
            _ => self.expected("end of line"),
        }
    }

    fn skip_blank_lines(&mut self) {
        while *self.peek() == TokenKind::Newline {
            self.bump();
        }
    }

    fn word(&mut self, expected: &'static str) -> Result<String> {
        let TokenKind::Word(text) = self.peek() else {
            return self.expected(expected);
        };
        let text = text.clone();
        self.bump();
        Ok(text)
    }

    /// Reads a name without a sigil, which may be quoted.
    fn name(&mut self) -> Result<String> {
        let (TokenKind::Word(text) | TokenKind::Quoted(text)) = self.peek() else {
            return self.expected("a name");
        };
        let text = text.clone();
        self.bump();
        Ok(text)
    }

    fn quoted(&mut self) -> Result<String> {
        let TokenKind::Quoted(text) = self.peek() else {
            return self.expected("a quoted string");
        };
        let text = text.clone();
        self.bump();
        Ok(text)
    }

    /// Reads the text of a number, including the words the printer uses for
    /// special floating-point values.
    fn number_text(&mut self) -> Result<String> {
        let (TokenKind::Number(text) | TokenKind::Word(text)) = self.peek() else {
            return self.expected("a number");
        };
        let text = text.clone();
        self.bump();
        Ok(text)
    }

    fn number<T: std::str::FromStr>(&mut self) -> Result<T> {
        let position = self.position();
        let text = self.number_text()?;
        text.parse()
            .map_err(|_| ParseErrorKind::InvalidNumber(text).at(position))
    }

    /// Reads comma-separated items up to a closing character.
    fn list<T>(
        &mut self,
        close: char,
        mut item: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let mut items = Vec::new();
        if self.eat(close) {
            return Ok(items);
        }
        loop {
            items.push(item(self)?);
            if self.eat(close) {
                return Ok(items);
            }
            self.expect(',')?;
        }
    }

    // Module level

    fn starts_line(&self, index: usize) -> bool {
        index == 0 || *self.kind(index - 1) == TokenKind::Newline
    }

    /// Returns the name token of the heap type, data, global or function declaration that
    /// starts at `index`, if one does. No line within a body looks like this.
    fn declared_name(&self, index: usize) -> Option<&Token> {
        if !self.starts_line(index) {
            return None;
        }
        let keyword = if self.is_word(index, "external") || self.is_word(index, "runtime") {
            index + 1
        } else {
            index
        };
        let name = self.tokens.get(keyword + 1)?;
        let is_declaration = match name.kind {
            TokenKind::HeapType(_) => self.is_word(index, "type"),
            TokenKind::Data(_) => self.is_word(index, "data"),
            TokenKind::Global(_) => self.is_word(index, "global"),
            TokenKind::Function(_) => self.is_word(keyword, "function"),
            _ => false,
        };
        is_declaration.then_some(name)
    }

    fn module(mut self) -> Result<Module> {
        self.skip_blank_lines();
        if !self.eat_word("module") {
            return self.expected("`module`");
        }
        let mut module = Module::new(self.name()?);
        self.end_line()?;
        self.metadata(&mut module)?;

        let mut bodies = Vec::new();
        loop {
            self.skip_blank_lines();
            if *self.peek() == TokenKind::End {
                break;
            }
            if self.declared_name(self.next).is_none() {
                return self.expected("a type, data, global or function declaration");
            }
            if self.eat_word("type") {
                let heap_type = self.heap_type()?;
                module.add_heap_type(heap_type);
            } else if self.eat_word("data") {
                let data = self.data_declaration()?;
                module.add_data(data.name, data.bytes);
            } else if self.eat_word("global") {
                let (name, initial) = self.global_declaration()?;
                module.add_global(name, initial);
            } else {
                self.function(&mut module, &mut bodies)?;
            }
        }

        for body in bodies {
            self.next = body.start;
            let declaration = module.functions()[body.function.index()].clone();
            let id = body.function;
            let function = BodyParser::new(&mut self, &module, declaration, body)?.parse()?;
            if let Some(slot) = module.function_mut(id) {
                *slot = function;
            }
        }
        Ok(module)
    }

    fn metadata(&mut self, module: &mut Module) -> Result<()> {
        self.skip_blank_lines();
        if self.eat_word("nir_version") {
            let position = self.position();
            let text = self.number_text()?;
            let version = text
                .split_once('.')
                .and_then(|(major, minor)| {
                    Some(NirVersion {
                        major: major.parse().ok()?,
                        minor: minor.parse().ok()?,
                    })
                })
                .ok_or_else(|| ParseErrorKind::InvalidNumber(text).at(position))?;
            if !version.is_supported() {
                return Err(ParseErrorKind::UnsupportedVersion(version).at(position));
            }
            module.metadata.version = version;
            self.end_line()?;
            self.skip_blank_lines();
        }
        if self.eat_word("producer") {
            module.metadata.producer = Some(self.quoted()?);
            self.end_line()?;
            self.skip_blank_lines();
        }
        while self.eat_word("source") {
            let position = self.position();
            let index: u32 = self.number()?;
            if index as usize != module.metadata.source_files().len() {
                return Err(ParseErrorKind::Expected {
                    expected: "source files numbered consecutively from 0",
                    found: format!("`{index}`"),
                }
                .at(position));
            }
            let path = self.quoted()?;
            module.metadata.add_source_file(path);
            self.end_line()?;
            self.skip_blank_lines();
        }
        Ok(())
    }

    /// Parses a heap type after the `type` keyword.
    fn heap_type(&mut self) -> Result<HeapType> {
        let TokenKind::HeapType(name) = self.peek() else {
            return self.expected("a heap type name");
        };
        let name = name.clone();
        self.bump();
        self.expect('=')?;
        let kind = if self.eat_word("object") {
            self.expect('{')?;
            let mut names = HashMap::new();
            let fields = self.list('}', |parser| {
                let position = parser.position();
                let name = parser.name()?;
                if names.insert(name.clone(), ()).is_some() {
                    return Err(ParseErrorKind::Duplicate(name).at(position));
                }
                parser.expect(':')?;
                let ty = parser.ty()?;
                Ok(Field { name, ty })
            })?;
            HeapTypeKind::Object(fields)
        } else if self.eat_word("array") {
            HeapTypeKind::Array(self.ty()?)
        } else if self.eat_word("opaque") {
            HeapTypeKind::Opaque
        } else {
            return self.expected("`object`, `array` or `opaque`");
        };
        let mut supertypes = Vec::new();
        if self.eat_word("extends") {
            supertypes.push(self.heap_type_reference()?);
            while self.eat(',') {
                supertypes.push(self.heap_type_reference()?);
            }
        }
        self.end_line()?;
        Ok(HeapType {
            name,
            kind,
            supertypes,
        })
    }

    /// Parses constant data after the `data` keyword.
    fn data_declaration(&mut self) -> Result<Data> {
        let TokenKind::Data(name) = self.peek() else {
            return self.expected("a data name");
        };
        let name = name.clone();
        self.bump();
        self.expect('=')?;
        let is_hex = self.eat_word("hex");
        let position = self.position();
        let text = self.quoted()?;
        self.end_line()?;
        let bytes = if is_hex {
            hex_bytes(&text).ok_or_else(|| ParseErrorKind::InvalidNumber(text).at(position))?
        } else {
            text.into_bytes()
        };
        Ok(Data { name, bytes })
    }

    /// Parses a global variable after the `global` keyword.
    fn global_declaration(&mut self) -> Result<(String, Constant)> {
        let TokenKind::Global(name) = self.peek() else {
            return self.expected("a global name");
        };
        let name = name.clone();
        self.bump();
        self.expect('=')?;
        let ty = match self.peek() {
            TokenKind::Word(word) => word.strip_prefix("const.").map(str::to_owned),
            _ => None,
        };
        let Some(ty) = ty else {
            return self.expected("a constant");
        };
        self.bump();
        let initial = self.constant(&ty)?;
        self.end_line()?;
        Ok((name, initial))
    }

    /// Parses a function's signature and skips its body.
    fn function(&mut self, module: &mut Module, bodies: &mut Vec<PendingBody>) -> Result<()> {
        let declare = if self.eat_word("external") {
            Some(Function::external as fn(String, Signature) -> Function)
        } else if self.eat_word("runtime") {
            Some(Function::runtime as fn(String, Signature) -> Function)
        } else {
            None
        };
        self.eat_word("function");
        let TokenKind::Function(name) = self.peek() else {
            return self.expected("a function name");
        };
        let name = name.clone();
        self.bump();
        self.expect('(')?;

        if let Some(declare) = declare {
            let parameters = self.list(')', Self::ty)?;
            let result = self.function_result()?;
            self.end_line()?;
            module.add_function(declare(name, Signature::new(parameters, result)));
            return Ok(());
        }

        let mut labels = Vec::new();
        let parameters = self.list(')', |parser| {
            let (label, position, ty) = parser.typed_value()?;
            labels.push((label, position));
            Ok(ty)
        })?;
        let result = self.function_result()?;
        self.expect('{')?;
        self.end_line()?;
        let function = module.add_function(Function::new(name, Signature::new(parameters, result)));
        bodies.push(PendingBody {
            function,
            parameters: labels,
            start: self.next,
        });
        self.next = self.body_end()?;
        self.bump();
        self.end_line()
    }

    /// Finds the closing brace of the body that starts at the next token.
    fn body_end(&mut self) -> Result<usize> {
        let start = self.next;
        for index in start..self.tokens.len() {
            if self.starts_line(index) && *self.kind(index) == TokenKind::Punctuation('}') {
                return Ok(index);
            }
            if self.declared_name(index).is_some() || *self.kind(index) == TokenKind::End {
                self.next = index;
                break;
            }
        }
        self.expected("`}`")
    }

    fn function_result(&mut self) -> Result<Option<Type>> {
        if *self.peek() != TokenKind::Arrow {
            return self.expected("`->`");
        }
        self.bump();
        if self.eat_word("void") {
            Ok(None)
        } else {
            self.ty().map(Some)
        }
    }

    // Shared pieces

    fn ty(&mut self) -> Result<Type> {
        let position = self.position();
        let name = self.word("a type")?;
        if name == "ref" {
            return self.heap_type_reference().map(Type::Ref);
        }
        scalar_type(&name).ok_or_else(|| ParseErrorKind::UnknownType(name).at(position))
    }

    fn heap_type_reference(&mut self) -> Result<HeapTypeId> {
        let TokenKind::HeapType(name) = self.peek() else {
            return self.expected("a heap type name");
        };
        let Some(&id) = self.heap_types.get(name) else {
            return Err(ParseErrorKind::Undefined(format!("${name}")).at(self.position()));
        };
        self.bump();
        Ok(id)
    }

    fn value_label(&mut self) -> Result<(ValueLabel, Position)> {
        let position = self.position();
        let TokenKind::Value(label) = self.peek() else {
            return self.expected("a value");
        };
        let label = label.clone();
        self.bump();
        Ok((label, position))
    }

    /// Reads a parameter, as in `%x: i32`.
    fn typed_value(&mut self) -> Result<(ValueLabel, Position, Type)> {
        let (label, position) = self.value_label()?;
        self.expect(':')?;
        Ok((label, position, self.ty()?))
    }

    fn location(&mut self) -> Result<Option<SourceLocation>> {
        if !self.eat_word("loc") {
            return Ok(None);
        }
        self.expect('(')?;
        let file = SourceFileId::from_raw(self.number()?);
        self.expect(':')?;
        let line = self.number()?;
        self.expect(':')?;
        let column = self.number()?;
        self.expect(')')?;
        Ok(Some(SourceLocation { file, line, column }))
    }

    /// Reads the operand of a `const` instruction of the named type.
    fn constant(&mut self, ty: &str) -> Result<Constant> {
        match ty {
            "bool" if self.eat_word("true") => Ok(Constant::Bool(true)),
            "bool" if self.eat_word("false") => Ok(Constant::Bool(false)),
            "bool" => self.expected("`true` or `false`"),
            "i8" => self.number().map(Constant::I8),
            "i16" => self.number().map(Constant::I16),
            "i32" => self.number().map(Constant::I32),
            "i64" => self.number().map(Constant::I64),
            "f32" => match self.nan_bits()? {
                Some((bits, position)) => u32::try_from(bits)
                    .ok()
                    .map(f32::from_bits)
                    .filter(|value| value.is_nan())
                    .map(Constant::F32)
                    .ok_or_else(|| {
                        ParseErrorKind::InvalidNumber(format!("{bits:#x}")).at(position)
                    }),
                None => self.float(f32::is_finite).map(Constant::F32),
            },
            "f64" => match self.nan_bits()? {
                Some((bits, position)) => Some(f64::from_bits(bits))
                    .filter(|value| value.is_nan())
                    .map(Constant::F64)
                    .ok_or_else(|| {
                        ParseErrorKind::InvalidNumber(format!("{bits:#x}")).at(position)
                    }),
                None => self.float(f64::is_finite).map(Constant::F64),
            },
            "ptr" => self.null(Constant::NullPtr),
            "ref" => {
                let heap_type = self.heap_type_reference()?;
                self.null(Constant::NullRef(heap_type))
            }
            _ => self.expected("a constant of a known type"),
        }
    }

    fn null(&mut self, constant: Constant) -> Result<Constant> {
        if self.eat_word("null") {
            Ok(constant)
        } else {
            self.expected("`null`")
        }
    }

    /// Reads the bits of a NaN written as `nan:0x7fc00000`, if one follows.
    fn nan_bits(&mut self) -> Result<Option<(u64, Position)>> {
        if !self.eat_word("nan") {
            return Ok(None);
        }
        self.expect(':')?;
        let position = self.position();
        let text = self.number_text()?;
        text.strip_prefix("0x")
            .and_then(|digits| u64::from_str_radix(digits, 16).ok())
            .map(|bits| Some((bits, position)))
            .ok_or_else(|| ParseErrorKind::InvalidNumber(text).at(position))
    }

    /// Reads a number or infinity. Finite text must denote a finite value.
    fn float<T: std::str::FromStr + Copy>(&mut self, is_finite: fn(T) -> bool) -> Result<T> {
        let position = self.position();
        let text = self.number_text()?;
        let is_infinity = matches!(text.as_str(), "inf" | "-inf");
        text.parse()
            .ok()
            .filter(|&value| is_infinity || is_finite(value))
            .ok_or_else(|| ParseErrorKind::InvalidNumber(text).at(position))
    }
}

/// Decodes pairs of hexadecimal digits.
fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text
        .chars()
        .map(|c| c.to_digit(16).and_then(|digit| u8::try_from(digit).ok()))
        .collect::<Option<_>>()?;
    let pairs = digits.chunks(2);
    pairs
        .map(|pair| match pair {
            [high, low] => Some(high << 4 | low),
            _ => None,
        })
        .collect()
}

/// Records a name, which must be new.
fn define<T>(
    names: &mut HashMap<String, T>,
    name: String,
    id: T,
    sigil: char,
    position: Position,
) -> Result<()> {
    if names.contains_key(&name) {
        return Err(ParseErrorKind::Duplicate(format!("{sigil}{name}")).at(position));
    }
    names.insert(name, id);
    Ok(())
}

fn scalar_type(name: &str) -> Option<Type> {
    Some(match name {
        "bool" => Type::Bool,
        "i8" => Type::I8,
        "i16" => Type::I16,
        "i32" => Type::I32,
        "i64" => Type::I64,
        "f32" => Type::F32,
        "f64" => Type::F64,
        "ptr" => Type::Ptr,
        _ => return None,
    })
}

const BINARY_OPS: [BinaryOp; 18] = [
    BinaryOp::Add,
    BinaryOp::Sub,
    BinaryOp::Mul,
    BinaryOp::SDiv,
    BinaryOp::UDiv,
    BinaryOp::SRem,
    BinaryOp::URem,
    BinaryOp::And,
    BinaryOp::Or,
    BinaryOp::Xor,
    BinaryOp::Shl,
    BinaryOp::AShr,
    BinaryOp::LShr,
    BinaryOp::FAdd,
    BinaryOp::FSub,
    BinaryOp::FMul,
    BinaryOp::FDiv,
    BinaryOp::FRem,
];

const CONVERT_OPS: [ConvertOp; 9] = [
    ConvertOp::SExt,
    ConvertOp::ZExt,
    ConvertOp::Trunc,
    ConvertOp::SiToFp,
    ConvertOp::UiToFp,
    ConvertOp::FpToSi,
    ConvertOp::FpToUi,
    ConvertOp::FpExt,
    ConvertOp::FpTrunc,
];

const INT_PREDICATES: [IntPredicate; 10] = [
    IntPredicate::Eq,
    IntPredicate::Ne,
    IntPredicate::Slt,
    IntPredicate::Sle,
    IntPredicate::Sgt,
    IntPredicate::Sge,
    IntPredicate::Ult,
    IntPredicate::Ule,
    IntPredicate::Ugt,
    IntPredicate::Uge,
];

const FLOAT_PREDICATES: [FloatPredicate; 6] = [
    FloatPredicate::Eq,
    FloatPredicate::Ne,
    FloatPredicate::Lt,
    FloatPredicate::Le,
    FloatPredicate::Gt,
    FloatPredicate::Ge,
];

/// Finds the operation that prints as `mnemonic`.
fn by_mnemonic<T: Copy>(all: &[T], name: fn(T) -> &'static str, mnemonic: &str) -> Option<T> {
    all.iter().copied().find(|&item| name(item) == mnemonic)
}

/// What determines the type of a value.
#[derive(Clone)]
enum TypeSource {
    Known(Type),
    SameAs(ValueId),
    /// The type of the named field of an object.
    FieldOf(ValueId, String),
    /// The element type of an array.
    ElementOf(ValueId),
}

/// A field access whose field index awaits the type of the object.
struct PendingField {
    block: BlockId,
    instruction: usize,
    object: ValueId,
    name: String,
    position: Position,
}

/// A value definition found while scanning a body.
struct Definition {
    label: ValueLabel,
    /// Where errors about the value's type are reported.
    position: Position,
    source: Option<TypeSource>,
}

struct BodyParser<'a> {
    parser: &'a mut Parser,
    module: &'a Module,
    function: Function,
    blocks: HashMap<String, BlockId>,
    values: HashMap<ValueLabel, ValueId>,
    /// Indexed by value.
    definitions: Vec<Definition>,
    pending_fields: Vec<PendingField>,
}

impl<'a> BodyParser<'a> {
    /// Assigns identifiers to all blocks and values of the body.
    fn new(
        parser: &'a mut Parser,
        module: &'a Module,
        function: Function,
        body: PendingBody,
    ) -> Result<Self> {
        let parameter_count = body.parameters.len();
        let mut labels = body.parameters;
        let mut blocks = HashMap::new();
        for index in body.start.. {
            let position = match parser.tokens.get(index) {
                Some(token) if token.kind != TokenKind::End => token.position,
                _ => break,
            };
            if parser.starts_line(index) && *parser.kind(index) == TokenKind::Punctuation('}') {
                break;
            }
            if let Some(name) = parser.block_label(index) {
                let id = BlockId::from_index(blocks.len());
                if blocks.insert(name.to_owned(), id).is_some() {
                    return Err(ParseErrorKind::Duplicate(name.to_owned()).at(position));
                }
            }
            if let TokenKind::Value(label) = parser.kind(index)
                && match parser.kind(index + 1) {
                    TokenKind::Punctuation('=') => parser.starts_line(index),
                    TokenKind::Punctuation(':') => true,
                    _ => false,
                }
            {
                labels.push((label.clone(), position));
            }
        }

        let mut values = HashMap::new();
        for ((label, position), id) in labels.iter().zip(assign_ids(&labels, parameter_count)) {
            if values.insert(label.clone(), id).is_some() {
                return Err(ParseErrorKind::Duplicate(label.to_string()).at(*position));
            }
        }
        let mut definitions: Vec<(ValueId, Definition)> = labels
            .into_iter()
            .map(|(label, position)| {
                let id = values[&label];
                let source = function
                    .value(id)
                    .map(|parameter| TypeSource::Known(parameter.ty));
                let definition = Definition {
                    label,
                    position,
                    source,
                };
                (id, definition)
            })
            .collect();
        definitions.sort_by_key(|&(id, _)| id);

        Ok(Self {
            parser,
            module,
            function,
            blocks,
            values,
            definitions: definitions.into_iter().map(|(_, value)| value).collect(),
            pending_fields: Vec::new(),
        })
    }

    fn parse(mut self) -> Result<Function> {
        loop {
            self.parser.skip_blank_lines();
            if self.parser.eat('}') {
                break;
            }
            if self.parser.block_label(self.parser.next).is_none() {
                return self.parser.expected("a block label or `}`");
            }
            self.block()?;
        }
        self.finish()
    }

    fn block(&mut self) -> Result<()> {
        let name = self.parser.name()?;
        let block = self.function.add_block(name);
        if self.parser.eat('(') {
            let parameters = self.parser.list(')', Parser::typed_value)?;
            for (label, position, ty) in parameters {
                let value = lookup(&self.values, &label, position)?;
                self.definitions[value.index()].source = Some(TypeSource::Known(ty));
                if let Some(block) = self.function.block_mut(block) {
                    block.parameters.push(value);
                }
            }
        }
        self.parser.expect(':')?;
        self.parser.end_line()?;

        loop {
            self.parser.skip_blank_lines();
            if let Some(kind) = self.terminator()? {
                let location = self.parser.location()?;
                self.parser.end_line()?;
                self.function
                    .set_terminator(block, Terminator { kind, location });
                return Ok(());
            }
            if *self.parser.peek() == TokenKind::Punctuation('}')
                || self.parser.block_label(self.parser.next).is_some()
            {
                return Err(ParseErrorKind::MissingTerminator.at(self.parser.position()));
            }
            self.instruction(block)?;
        }
    }

    // Operands

    fn value(&mut self) -> Result<ValueId> {
        let (label, position) = self.parser.value_label()?;
        lookup(&self.values, &label, position)
    }

    /// Reads a value that follows another operand.
    fn next_value(&mut self) -> Result<ValueId> {
        self.parser.expect(',')?;
        self.value()
    }

    fn arguments(&mut self) -> Result<Vec<ValueId>> {
        let values = &self.values;
        self.parser.list(')', |parser| {
            let (label, position) = parser.value_label()?;
            lookup(values, &label, position)
        })
    }

    fn target(&mut self) -> Result<JumpTarget> {
        let position = self.parser.position();
        let name = self.parser.name()?;
        let Some(&block) = self.blocks.get(&name) else {
            return Err(ParseErrorKind::Undefined(name).at(position));
        };
        let arguments = if self.parser.eat('(') {
            self.arguments()?
        } else {
            Vec::new()
        };
        Ok(JumpTarget { block, arguments })
    }

    // Statements

    /// Parses a terminator, or returns `None` without consuming anything if the
    /// line is something else.
    fn terminator(&mut self) -> Result<Option<TerminatorKind>> {
        if self.parser.block_label(self.parser.next).is_some() {
            return Ok(None);
        }
        let kind = if self.parser.eat_word("return") {
            let has_value = matches!(self.parser.peek(), TokenKind::Value(_));
            TerminatorKind::Return(if has_value { Some(self.value()?) } else { None })
        } else if self.parser.eat_word("jump") {
            TerminatorKind::Jump(self.target()?)
        } else if self.parser.eat_word("branch") {
            let condition = self.value()?;
            self.parser.expect(',')?;
            let then_target = self.target()?;
            self.parser.expect(',')?;
            let else_target = self.target()?;
            TerminatorKind::Branch {
                condition,
                then_target,
                else_target,
            }
        } else if self.parser.eat_word("unreachable") {
            TerminatorKind::Unreachable
        } else {
            return Ok(None);
        };
        Ok(Some(kind))
    }

    fn instruction(&mut self, block: BlockId) -> Result<()> {
        let result = if matches!(self.parser.peek(), TokenKind::Value(_)) {
            let value = self.value()?;
            self.parser.expect('=')?;
            Some(value)
        } else {
            None
        };
        let position = self.parser.position();
        let (kind, source) = self.operation(block)?;
        if let Some(result) = result {
            if source.is_none() {
                return Err(ParseErrorKind::NoResult.at(position));
            }
            self.definitions[result.index()].source = source;
        }
        let location = self.parser.location()?;
        self.parser.end_line()?;
        self.function.push_instruction(
            block,
            Instruction {
                result,
                kind,
                location,
            },
        );
        Ok(())
    }

    /// Parses an operation and determines what its result type follows from, or
    /// `None` if it produces nothing.
    fn operation(&mut self, block: BlockId) -> Result<(InstructionKind, Option<TypeSource>)> {
        let position = self.parser.position();
        let mnemonic = self.parser.word("an instruction")?;
        let known = |ty| Some(TypeSource::Known(ty));

        if let Some(op) = by_mnemonic(&BINARY_OPS, binary_mnemonic, &mnemonic) {
            let lhs = self.value()?;
            let rhs = self.next_value()?;
            let kind = InstructionKind::Binary { op, lhs, rhs };
            return Ok((kind, Some(TypeSource::SameAs(lhs))));
        }
        if let Some(op) = by_mnemonic(&CONVERT_OPS, convert_mnemonic, &mnemonic) {
            let ty = self.parser.ty()?;
            let operand = self.next_value()?;
            return Ok((InstructionKind::Convert { op, ty, operand }, known(ty)));
        }
        if let Some(ty) = mnemonic.strip_prefix("const.")
            && (ty == "ref" || scalar_type(ty).is_some())
        {
            let constant = self.parser.constant(ty)?;
            return Ok((InstructionKind::Const(constant), known(constant.ty())));
        }
        if let Some(predicate) = mnemonic
            .strip_prefix("icmp.")
            .and_then(|name| by_mnemonic(&INT_PREDICATES, int_predicate_mnemonic, name))
        {
            let lhs = self.value()?;
            let rhs = self.next_value()?;
            let kind = InstructionKind::ICmp {
                predicate,
                lhs,
                rhs,
            };
            return Ok((kind, known(Type::Bool)));
        }
        if let Some(predicate) = mnemonic
            .strip_prefix("fcmp.")
            .and_then(|name| by_mnemonic(&FLOAT_PREDICATES, float_predicate_mnemonic, name))
        {
            let lhs = self.value()?;
            let rhs = self.next_value()?;
            let kind = InstructionKind::FCmp {
                predicate,
                lhs,
                rhs,
            };
            return Ok((kind, known(Type::Bool)));
        }

        Ok(match mnemonic.as_str() {
            "fneg" => {
                let operand = self.value()?;
                let source = TypeSource::SameAs(operand);
                (InstructionKind::FNeg(operand), Some(source))
            }
            "call" => {
                let (callee, arguments, result) = self.call()?;
                (InstructionKind::Call { callee, arguments }, result)
            }
            "runtime_call" => {
                let (callee, arguments, result) = self.call()?;
                (InstructionKind::RuntimeCall { callee, arguments }, result)
            }
            "data_address" => (InstructionKind::DataAddress(self.data()?), known(Type::Ptr)),
            "type_of" => (InstructionKind::TypeOf(self.value()?), known(Type::I32)),
            "type_index" => {
                let heap_type = self.parser.heap_type_reference()?;
                (InstructionKind::TypeIndex(heap_type), known(Type::I32))
            }
            "instance_of" => {
                let heap_type = self.parser.heap_type_reference()?;
                let value = self.next_value()?;
                (
                    InstructionKind::InstanceOf { heap_type, value },
                    known(Type::Bool),
                )
            }
            "cast" => {
                let heap_type = self.parser.heap_type_reference()?;
                let value = self.next_value()?;
                (
                    InstructionKind::Cast { heap_type, value },
                    known(Type::Ref(heap_type)),
                )
            }
            "data_array" => {
                let heap_type = self.parser.heap_type_reference()?;
                self.parser.expect(',')?;
                let data = self.data()?;
                let kind = InstructionKind::DataArray { heap_type, data };
                (kind, known(Type::Ref(heap_type)))
            }
            "get_global" => {
                let global = self.global()?;
                let ty = self.module.global(global).map(|global| global.initial.ty());
                (
                    InstructionKind::GetGlobal(global),
                    ty.map(TypeSource::Known),
                )
            }
            "set_global" => {
                let global = self.global()?;
                let value = self.next_value()?;
                (InstructionKind::SetGlobal { global, value }, None)
            }
            "stack_alloc" => {
                let ty = self.parser.ty()?;
                (InstructionKind::StackAlloc(ty), known(Type::Ptr))
            }
            "load" => {
                let ty = self.parser.ty()?;
                let address = self.next_value()?;
                (InstructionKind::Load { ty, address }, known(ty))
            }
            "store" => {
                let address = self.value()?;
                let value = self.next_value()?;
                (InstructionKind::Store { address, value }, None)
            }
            "new_object" => {
                let heap_type = self.parser.heap_type_reference()?;
                let kind = InstructionKind::NewObject(heap_type);
                (kind, known(Type::Ref(heap_type)))
            }
            "get_field" => {
                let object = self.value()?;
                let name = self.field_name(block, object)?;
                let field = UNRESOLVED_FIELD;
                let kind = InstructionKind::GetField { object, field };
                (kind, Some(TypeSource::FieldOf(object, name)))
            }
            "set_field" => {
                let object = self.value()?;
                self.field_name(block, object)?;
                let value = self.next_value()?;
                let kind = InstructionKind::SetField {
                    object,
                    field: UNRESOLVED_FIELD,
                    value,
                };
                (kind, None)
            }
            "new_array" => {
                let heap_type = self.parser.heap_type_reference()?;
                let length = self.next_value()?;
                let kind = InstructionKind::NewArray { heap_type, length };
                (kind, known(Type::Ref(heap_type)))
            }
            "array_length" => (
                InstructionKind::ArrayLength(self.value()?),
                known(Type::I64),
            ),
            "array_get" => {
                let array = self.value()?;
                let index = self.next_value()?;
                let kind = InstructionKind::ArrayGet { array, index };
                (kind, Some(TypeSource::ElementOf(array)))
            }
            "array_set" => {
                let array = self.value()?;
                let index = self.next_value()?;
                let value = self.next_value()?;
                let kind = InstructionKind::ArraySet {
                    array,
                    index,
                    value,
                };
                (kind, None)
            }
            "safepoint" => (InstructionKind::Safepoint, None),
            _ => return Err(ParseErrorKind::UnknownInstruction(mnemonic).at(position)),
        })
    }

    fn data(&mut self) -> Result<DataId> {
        let TokenKind::Data(name) = self.parser.peek() else {
            return self.parser.expected("a data name");
        };
        let Some(&data) = self.parser.data.get(name) else {
            let position = self.parser.position();
            return Err(ParseErrorKind::Undefined(format!("&{name}")).at(position));
        };
        self.parser.bump();
        Ok(data)
    }

    fn global(&mut self) -> Result<GlobalId> {
        let TokenKind::Global(name) = self.parser.peek() else {
            return self.parser.expected("a global name");
        };
        let Some(&global) = self.parser.globals.get(name) else {
            let position = self.parser.position();
            return Err(ParseErrorKind::Undefined(format!("!{name}")).at(position));
        };
        self.parser.bump();
        Ok(global)
    }

    fn call(&mut self) -> Result<(FunctionId, Vec<ValueId>, Option<TypeSource>)> {
        let position = self.parser.position();
        let TokenKind::Function(name) = self.parser.peek() else {
            return self.parser.expected("a function name");
        };
        let Some(&callee) = self.parser.functions.get(name) else {
            return Err(ParseErrorKind::Undefined(format!("@{name}")).at(position));
        };
        self.parser.bump();
        self.parser.expect('(')?;
        let arguments = self.arguments()?;
        let result = self
            .module
            .function(callee)
            .and_then(|function| function.signature().result);
        Ok((callee, arguments, result.map(TypeSource::Known)))
    }

    /// Reads the field operand of the next instruction, to be resolved later.
    fn field_name(&mut self, block: BlockId, object: ValueId) -> Result<String> {
        self.parser.expect(',')?;
        let position = self.parser.position();
        let name = self.parser.name()?;
        let instruction = self
            .function
            .block(block)
            .map_or(0, |block| block.instructions.len());
        self.pending_fields.push(PendingField {
            block,
            instruction,
            object,
            name: name.clone(),
            position,
        });
        Ok(name)
    }

    // Resolution

    fn finish(mut self) -> Result<Function> {
        let types = self.infer_types()?;
        let parameter_count = self.function.values().len();
        for &ty in &types[parameter_count..] {
            self.function.add_value(ty);
        }
        for (index, definition) in self.definitions.into_iter().enumerate() {
            if let ValueLabel::Named(name) = definition.label {
                self.function
                    .set_value_name(ValueId::from_index(index), name);
            }
        }

        for pending in self.pending_fields {
            let (index, _) = find_field(self.module, types[pending.object.index()], &pending.name)
                .map_err(|kind| kind.at(pending.position))?;
            let instruction = self
                .function
                .block_mut(pending.block)
                .and_then(|block| block.instructions.get_mut(pending.instruction));
            if let Some(Instruction {
                kind:
                    InstructionKind::GetField { field, .. } | InstructionKind::SetField { field, .. },
                ..
            }) = instruction
            {
                *field = index;
            }
        }
        Ok(self.function)
    }

    /// Determines the type of every value.
    ///
    /// Each type depends on at most one other value, so following dependencies
    /// yields a chain, which is then resolved from its far end.
    fn infer_types(&self) -> Result<Vec<Type>> {
        let mut types: Vec<Option<Type>> = vec![None; self.definitions.len()];
        let mut visited = vec![false; self.definitions.len()];
        for start in 0..self.definitions.len() {
            let mut chain = Vec::new();
            let mut current = start;
            while types[current].is_none() {
                let definition = &self.definitions[current];
                if visited[current] {
                    let name = definition.label.to_string();
                    return Err(ParseErrorKind::CyclicType(name).at(definition.position));
                }
                visited[current] = true;
                chain.push(current);
                current = match definition.source {
                    Some(
                        TypeSource::SameAs(operand)
                        | TypeSource::FieldOf(operand, _)
                        | TypeSource::ElementOf(operand),
                    ) => operand.index(),
                    Some(TypeSource::Known(_)) | None => break,
                };
            }
            // The type of the value the next one in the chain depends on.
            let mut operand = types[current];
            for index in chain.into_iter().rev() {
                let definition = &self.definitions[index];
                let ty = self
                    .type_from(definition.source.as_ref(), operand)
                    .map_err(|kind| kind.at(definition.position))?;
                types[index] = Some(ty);
                operand = Some(ty);
            }
        }
        Ok(types.into_iter().flatten().collect())
    }

    fn type_from(
        &self,
        source: Option<&TypeSource>,
        operand: Option<Type>,
    ) -> Result<Type, ParseErrorKind> {
        match (source, operand) {
            (Some(&TypeSource::Known(ty)), _) | (Some(TypeSource::SameAs(_)), Some(ty)) => Ok(ty),
            (Some(TypeSource::FieldOf(_, name)), Some(object)) => {
                find_field(self.module, object, name).map(|(_, ty)| ty)
            }
            (Some(TypeSource::ElementOf(_)), Some(Type::Ref(id))) => {
                match self.module.heap_type(id).map(|heap_type| &heap_type.kind) {
                    Some(HeapTypeKind::Array(element)) => Ok(*element),
                    _ => Err(ParseErrorKind::NotAnArray),
                }
            }
            (Some(TypeSource::ElementOf(_)), _) => Err(ParseErrorKind::NotAnArray),
            _ => {
                unreachable!("every scanned definition is parsed and chains start at a known type")
            }
        }
    }
}

/// Stands in for a field index until the type of the object is known.
const UNRESOLVED_FIELD: FieldIndex = FieldIndex::from_raw(u32::MAX);

impl Parser {
    /// Returns the name of the block whose header starts at `index`, if one
    /// does. No other line has a name followed by `:` or `(`.
    fn block_label(&self, index: usize) -> Option<&str> {
        let (TokenKind::Word(name) | TokenKind::Quoted(name)) = self.kind(index) else {
            return None;
        };
        let is_header = self.starts_line(index)
            && matches!(self.kind(index + 1), TokenKind::Punctuation(':' | '('));
        is_header.then_some(name)
    }
}

fn lookup<K: Eq + Hash + fmt::Display, T: Copy>(
    names: &HashMap<K, T>,
    name: &K,
    position: Position,
) -> Result<T> {
    names
        .get(name)
        .copied()
        .ok_or_else(|| ParseErrorKind::Undefined(name.to_string()).at(position))
}

/// Finds a field of an object reference by name.
fn find_field(
    module: &Module,
    object: Type,
    name: &str,
) -> Result<(FieldIndex, Type), ParseErrorKind> {
    let Type::Ref(id) = object else {
        return Err(ParseErrorKind::NotAnObject);
    };
    let Some(HeapTypeKind::Object(fields)) = module.heap_type(id).map(|heap_type| &heap_type.kind)
    else {
        return Err(ParseErrorKind::NotAnObject);
    };
    fields
        .iter()
        .position(|field| field.name == name)
        .map(|index| (FieldIndex::from_index(index), fields[index].ty))
        .ok_or_else(|| ParseErrorKind::UnknownField(name.to_owned()))
}

/// Chooses an identifier for each label, given in order of definition.
///
/// Function parameters come first. Other numbered values keep their number if
/// it is free and leaves no gaps; everything else fills the remaining
/// identifiers in order.
fn assign_ids(labels: &[(ValueLabel, Position)], parameter_count: usize) -> Vec<ValueId> {
    let mut taken = vec![false; labels.len()];
    let mut ids: Vec<Option<usize>> = Vec::with_capacity(labels.len());
    for (index, (label, _)) in labels.iter().enumerate() {
        let wanted = match label {
            _ if index < parameter_count => Some(index),
            ValueLabel::Numbered(number) => Some(*number as usize),
            ValueLabel::Named(_) => None,
        };
        let id = wanted.filter(|&id| {
            id < taken.len() && !taken[id] && (index < parameter_count || id >= parameter_count)
        });
        if let Some(id) = id {
            taken[id] = true;
        }
        ids.push(id);
    }
    let mut free = (0..labels.len()).filter(|&id| !taken[id]);
    ids.into_iter()
        .filter_map(|id| id.or_else(|| free.next()))
        .map(ValueId::from_index)
        .collect()
}
