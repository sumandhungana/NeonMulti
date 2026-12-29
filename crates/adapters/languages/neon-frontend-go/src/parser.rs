//! Turns tokens into the syntax tree.

use std::rc::Rc;

use crate::ast::{
    BinaryOp, Clause, Communication, ConstantSource, ConstantSpec, Direction, Element,
    ElementValue, Expression, ExpressionKind, Field, File, For, Function, If, Import,
    InterfaceElement, Literal, Name, Parameter, Range, SelectClause, Signature, Statement,
    StatementKind, Switch, Type, TypeKind, TypeParameter, TypeSpec, TypeSwitch, UnaryOp,
    VariableSpec,
};
use crate::error::{GoError, Position};
use crate::lexer::{Token, TokenKind};

type Result<T> = std::result::Result<T, GoError>;

/// How deeply statements and expressions may nest. Every later stage recurses into them, so
/// this keeps hostile input from exhausting the stack.
const MAXIMUM_DEPTH: usize = 200;

/// Operators with the same precedence, from the weakest to the strongest.
const BINARY_OPS: [&[(&str, BinaryOp)]; 5] = [
    &[("||", BinaryOp::Or)],
    &[("&&", BinaryOp::And)],
    &[
        ("==", BinaryOp::Equal),
        ("!=", BinaryOp::NotEqual),
        ("<", BinaryOp::Less),
        ("<=", BinaryOp::LessOrEqual),
        (">", BinaryOp::Greater),
        (">=", BinaryOp::GreaterOrEqual),
    ],
    &[
        ("+", BinaryOp::Add),
        ("-", BinaryOp::Subtract),
        ("|", BinaryOp::BitOr),
        ("^", BinaryOp::BitXor),
    ],
    &[
        ("*", BinaryOp::Multiply),
        ("/", BinaryOp::Divide),
        ("%", BinaryOp::Remainder),
        ("<<", BinaryOp::ShiftLeft),
        (">>", BinaryOp::ShiftRight),
        ("&", BinaryOp::BitAnd),
        ("&^", BinaryOp::BitAndNot),
    ],
];

const UPDATE_OPS: &[(&str, BinaryOp)] = &[
    ("+=", BinaryOp::Add),
    ("-=", BinaryOp::Subtract),
    ("*=", BinaryOp::Multiply),
    ("/=", BinaryOp::Divide),
    ("%=", BinaryOp::Remainder),
    ("&=", BinaryOp::BitAnd),
    ("|=", BinaryOp::BitOr),
    ("^=", BinaryOp::BitXor),
    ("&^=", BinaryOp::BitAndNot),
    ("<<=", BinaryOp::ShiftLeft),
    (">>=", BinaryOp::ShiftRight),
];

/// Parses a file, given its tokens.
pub(crate) fn parse(tokens: Vec<Token>) -> Result<File> {
    Parser {
        tokens,
        next: 0,
        depth: 0,
        is_header: false,
        has_defer: false,
        tallest: 0,
    }
    .file()
}

struct Parser {
    /// Ends with [`TokenKind::End`].
    tokens: Vec<Token>,
    next: usize,
    depth: usize,
    /// Whether a brace after a name begins the body of a statement instead of a literal.
    is_header: bool,
    /// Whether the current function used `defer` so far.
    has_defer: bool,
    /// The greatest height of the expressions so far.
    tallest: usize,
}

impl Parser {
    fn token(&self) -> &Token {
        // The last token is never consumed.
        &self.tokens[self.next]
    }

    fn position(&self) -> Position {
        self.token().position
    }

    fn advance(&mut self) {
        if self.next + 1 < self.tokens.len() {
            self.next += 1;
        }
    }

    fn at(&self, symbol: &str) -> bool {
        matches!(self.token().kind, TokenKind::Symbol(text) if text == symbol)
    }

    fn eat(&mut self, symbol: &str) -> bool {
        let found = self.at(symbol);
        if found {
            self.advance();
        }
        found
    }

    fn at_keyword(&self, keyword: &str) -> bool {
        matches!(self.token().kind, TokenKind::Keyword(text) if text == keyword)
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        let found = self.at_keyword(keyword);
        if found {
            self.advance();
        }
        found
    }

    fn unexpected<T>(&self, expected: &str) -> Result<T> {
        let token = self.token();
        token
            .position
            .syntax(format!("unexpected {}, expected {expected}", token.kind))
    }

    fn expect(&mut self, symbol: &'static str) -> Result<()> {
        if self.eat(symbol) {
            Ok(())
        } else {
            self.unexpected(&format!("`{symbol}`"))
        }
    }

    fn at_statement_end(&self) -> bool {
        self.at(";") || self.token().kind == TokenKind::LineEnd
    }

    /// Consumes the end of a statement, which is optional before a closing symbol.
    fn end_statement(&mut self, closing: &str) -> Result<()> {
        if self.at_statement_end() {
            self.advance();
            return Ok(());
        }
        if self.at(closing) {
            return Ok(());
        }
        self.unexpected("the end of the statement")
    }

    fn name(&mut self) -> Result<Name> {
        let position = self.position();
        let TokenKind::Identifier(text) = &self.token().kind else {
            return self.unexpected("a name");
        };
        let text = text.clone();
        self.advance();
        Ok(Name { text, position })
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.depth += 1;
        if self.depth > MAXIMUM_DEPTH {
            return too_deep(self.position());
        }
        let result = parse(self);
        self.depth -= 1;
        result
    }

    /// Parses something in which braces after names begin the body of a statement, or not.
    fn with_header<T>(
        &mut self,
        is_header: bool,
        parse: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let outer = std::mem::replace(&mut self.is_header, is_header);
        let result = parse(self);
        self.is_header = outer;
        result
    }

    // Declarations

    fn file(&mut self) -> Result<File> {
        if !self.eat_keyword("package") {
            return self.unexpected("`package`");
        }
        let package = self.name()?;
        if package.text != "main" {
            return package.position.unsupported("packages other than `main`");
        }
        self.end_statement("")?;
        let has = |keyword| {
            let mut tokens = self.tokens.iter();
            tokens.any(|token| token.kind == TokenKind::Keyword(keyword))
        };
        let (has_defer, has_go) = (has("defer"), has("go"));
        let mut file = File {
            imports: Vec::new(),
            constants: Vec::new(),
            variables: Vec::new(),
            types: Vec::new(),
            functions: Vec::new(),
            has_defer,
            has_go,
        };
        let mut may_import = true;
        while self.token().kind != TokenKind::End {
            let position = self.position();
            let TokenKind::Keyword(keyword) = self.token().kind else {
                return position.syntax("non-declaration statement outside function body");
            };
            self.advance();
            match keyword {
                "import" if may_import => {
                    file.imports
                        .extend(self.group(|parser, _| parser.import())?);
                }
                "import" => {
                    return position.syntax("imports must appear before other declarations");
                }
                "const" => file.constants.extend(self.constants()?),
                "func" => file.functions.push(self.function()?),
                "var" => file.variables.extend(self.variables()?),
                "type" => file.types.extend(self.types()?),
                _ => {
                    return position.syntax("non-declaration statement outside function body");
                }
            }
            may_import &= keyword == "import";
            if self.token().kind != TokenKind::End {
                self.end_statement("")?;
            }
        }
        Ok(file)
    }

    /// Parses one declaration or several in parentheses. `parse` receives the position of
    /// each.
    fn group<T>(&mut self, mut parse: impl FnMut(&mut Self, usize) -> Result<T>) -> Result<Vec<T>> {
        if !self.eat("(") {
            return Ok(vec![parse(self, 0)?]);
        }
        let mut parts = Vec::new();
        while !self.eat(")") {
            let part = parse(self, parts.len())?;
            parts.push(part);
            self.end_statement(")")?;
        }
        Ok(parts)
    }

    fn import(&mut self) -> Result<Import> {
        let position = self.position();
        if self.at(".") {
            return position.unsupported("imports with `.`");
        }
        let name = match self.token().kind {
            TokenKind::Identifier(_) => Some(self.name()?),
            _ => None,
        };
        let TokenKind::Literal(Literal::Text(path)) = &self.token().kind else {
            return self.unexpected("the path of a package");
        };
        let path = String::from_utf8_lossy(path).into_owned();
        self.advance();
        Ok(Import {
            name,
            path,
            position,
        })
    }

    fn names(&mut self) -> Result<Vec<Name>> {
        let mut names = vec![self.name()?];
        while self.eat(",") {
            names.push(self.name()?);
        }
        Ok(names)
    }

    /// Parses a type unless there is `=` or the end of the declaration.
    fn optional_type(&mut self) -> Result<Option<Type>> {
        if self.at("=") || self.at(")") || self.at_statement_end() {
            Ok(None)
        } else {
            self.ty().map(Some)
        }
    }

    fn optional_values(&mut self) -> Result<Vec<Expression>> {
        if self.eat("=") {
            self.expressions()
        } else {
            Ok(Vec::new())
        }
    }

    fn constants(&mut self) -> Result<Vec<ConstantSpec>> {
        let mut previous: Option<Rc<ConstantSource>> = None;
        self.group(|parser, index| {
            let position = parser.position();
            let names = parser.names()?;
            let ty = parser.optional_type()?;
            let values = parser.optional_values()?;
            let source = match &previous {
                Some(previous) if values.is_empty() && ty.is_none() => Rc::clone(previous),
                _ if values.is_empty() => return position.syntax("missing value of a constant"),
                _ => Rc::new(ConstantSource { ty, values }),
            };
            previous = Some(Rc::clone(&source));
            Ok(ConstantSpec {
                names,
                source,
                index,
            })
        })
    }

    fn variables(&mut self) -> Result<Vec<VariableSpec>> {
        self.group(|parser, _| {
            let names = parser.names()?;
            let ty = parser.optional_type()?;
            let values = parser.optional_values()?;
            if ty.is_none() && values.is_empty() {
                return parser.unexpected("a type");
            }
            Ok(VariableSpec { names, ty, values })
        })
    }

    fn types(&mut self) -> Result<Vec<TypeSpec>> {
        self.group(|parser, _| {
            let name = parser.name()?;
            let kind = |offset: usize| {
                let token = parser.tokens.get(parser.next + offset);
                token.map_or(&TokenKind::End, |token| &token.kind)
            };
            let has_parameters = matches!(kind(1), TokenKind::Identifier(_))
                && matches!(
                    kind(2),
                    TokenKind::Identifier(_)
                        | TokenKind::Keyword(_)
                        | TokenKind::Symbol("," | "[" | "~")
                );
            let parameters = if parser.at("[") && has_parameters {
                parser.type_parameters()?
            } else {
                Vec::new()
            };
            let is_alias = parser.eat("=");
            if is_alias && !parameters.is_empty() {
                return name.position.unsupported("generic aliases");
            }
            let ty = parser.ty()?;
            Ok(TypeSpec {
                name,
                parameters,
                is_alias,
                ty,
            })
        })
    }

    /// Parses `[name, name constraint]`.
    fn type_parameters(&mut self) -> Result<Vec<TypeParameter>> {
        self.expect("[")?;
        let mut parameters = Vec::new();
        while !self.eat("]") {
            let names = self.names()?;
            let constraint = self.constraint()?;
            for name in names {
                let constraint = constraint.clone();
                parameters.push(TypeParameter { name, constraint });
            }
            if !self.at("]") {
                self.expect(",")?;
            }
        }
        if parameters.is_empty() {
            return self.position().syntax("empty type parameter list");
        }
        Ok(parameters)
    }

    /// Parses an interface, or types that stand for one.
    fn constraint(&mut self) -> Result<Type> {
        let position = self.position();
        let types = self.union()?;
        if let [(false, ty)] = &types[..]
            && matches!(
                ty.kind,
                TypeKind::Name(_) | TypeKind::Generic(..) | TypeKind::Interface(_)
            )
        {
            return Ok(ty.clone());
        }
        let kind = TypeKind::Interface(Rc::new(vec![InterfaceElement::Union(types)]));
        Ok(Type { position, kind })
    }

    /// Parses `type | ~type`.
    fn union(&mut self) -> Result<Vec<(bool, Type)>> {
        let mut types = Vec::new();
        loop {
            let is_wide = self.eat("~");
            types.push((is_wide, self.ty()?));
            if !self.eat("|") {
                return Ok(types);
            }
        }
    }

    /// Whether the brackets after a name belong to it, so that it is a generic type. Otherwise,
    /// the type of a list follows the name of a variable.
    fn at_generic_type(&self) -> bool {
        let kind = |offset: usize| self.tokens.get(self.next + offset).map(|token| &token.kind);
        if kind(1) != Some(&TokenKind::Symbol("[")) || kind(2) == Some(&TokenKind::Symbol("]")) {
            return false;
        }
        let mut depth = 0;
        let mut offset = 1;
        loop {
            match kind(offset) {
                Some(TokenKind::Symbol("[")) => depth += 1,
                Some(TokenKind::Symbol("]")) => depth -= 1,
                None | Some(TokenKind::End) => return false,
                _ => {}
            }
            offset += 1;
            if depth == 0 {
                break;
            }
        }
        matches!(
            kind(offset),
            Some(
                TokenKind::Symbol("," | ")" | "}" | ";")
                    | TokenKind::LineEnd
                    | TokenKind::Literal(_)
            )
        )
    }

    /// Parses the parameters and results of a function.
    fn signature(&mut self) -> Result<Signature> {
        let (parameters, is_variadic) = self.parameters(true)?;
        let results = if self.at("(") {
            self.parameters(false)?.0
        } else if self.at_type() {
            let ty = self.ty()?;
            vec![Parameter { name: None, ty }]
        } else {
            Vec::new()
        };
        Ok(Signature {
            parameters,
            is_variadic,
            results,
        })
    }

    fn at_type(&self) -> bool {
        matches!(
            self.token().kind,
            TokenKind::Identifier(_)
                | TokenKind::Symbol("*" | "[" | "<-")
                | TokenKind::Keyword("func" | "struct" | "map" | "chan" | "interface")
        )
    }

    /// Parses the methods of an interface.
    fn interface(&mut self) -> Result<Vec<InterfaceElement>> {
        self.expect("{")?;
        let mut elements = Vec::new();
        while !self.eat("}") {
            let is_method = matches!(self.token().kind, TokenKind::Identifier(_))
                && self.tokens.get(self.next + 1).map(|token| &token.kind)
                    == Some(&TokenKind::Symbol("("));
            elements.push(if is_method {
                let name = self.name()?;
                InterfaceElement::Method(name, self.signature()?)
            } else {
                let mut types = self.union()?;
                match (types.pop(), types.is_empty()) {
                    (Some((false, ty)), true) => InterfaceElement::Embedded(ty),
                    (last, _) => {
                        types.extend(last);
                        InterfaceElement::Union(types)
                    }
                }
            });
            self.end_statement("}")?;
        }
        Ok(elements)
    }

    /// Parses the fields of a structure.
    fn fields(&mut self) -> Result<Vec<Field>> {
        self.expect("{")?;
        let mut fields = Vec::new();
        while !self.eat("}") {
            let position = self.position();
            let is_pointer = self.eat("*");
            let is_generic = self.at_generic_type();
            let mut names = vec![self.name()?];
            let mut type_name = names[0].text.clone();
            if self.eat(".") {
                // The field is called like the type, without the package.
                names[0].text = self.name()?.text;
                type_name = format!("{type_name}.{}", names[0].text);
            }
            let is_literal = matches!(self.token().kind, TokenKind::Literal(_));
            let is_embedded =
                is_pointer || is_literal || is_generic || self.at("}") || self.at_statement_end();
            let ty = if is_embedded {
                let kind = if self.at("[") {
                    TypeKind::Generic(type_name, Rc::new(self.type_arguments()?))
                } else {
                    TypeKind::Name(type_name)
                };
                let ty = Type {
                    position: names[0].position,
                    kind,
                };
                if is_pointer {
                    let kind = TypeKind::Pointer(Rc::new(ty));
                    Type { position, kind }
                } else {
                    ty
                }
            } else {
                if type_name.contains('.') {
                    return self.unexpected("the end of the field");
                }
                while self.eat(",") {
                    names.push(self.name()?);
                }
                self.ty()?
            };
            let mut tag = Vec::new();
            if let TokenKind::Literal(Literal::Text(text)) = &self.token().kind {
                tag.clone_from(text);
                self.advance();
            }
            fields.push(Field {
                names,
                ty,
                is_embedded,
                tag,
            });
            self.end_statement("}")?;
        }
        Ok(fields)
    }

    fn function(&mut self) -> Result<Function> {
        let mut receiver = None;
        if self.at("(") {
            let position = self.position();
            let mut parameters = self.parameters(false)?.0;
            receiver = parameters.pop();
            if receiver.is_none() || !parameters.is_empty() {
                return position.syntax("a method must have exactly one receiver");
            }
        }
        let name = self.name()?;
        let type_parameters = if self.at("[") {
            if receiver.is_some() {
                return self.position().unsupported("methods with type parameters");
            }
            self.type_parameters()?
        } else {
            Vec::new()
        };
        let signature = self.signature()?;
        let has_body = self.at("{");
        if !has_body && !name.position.is_library {
            return name.position.syntax("missing function body");
        }
        self.has_defer = false;
        let (body, end) = if has_body {
            self.block()?
        } else {
            (Vec::new(), name.position)
        };
        Ok(Function {
            name,
            receiver,
            type_parameters,
            signature,
            body,
            has_body,
            has_defer: self.has_defer,
            end,
        })
    }

    /// Parses `(a, b int, c bool)` or `(int, bool)`. Returns whether the last one is written
    /// with `...`.
    fn parameters(&mut self, may_be_variadic: bool) -> Result<(Vec<Parameter>, bool)> {
        self.expect("(")?;
        // Each with the type that follows. Without one, it can be a name or a type itself.
        let mut entries: Vec<(Type, Option<Type>)> = Vec::new();
        let mut is_variadic = false;
        while !self.eat(")") {
            if is_variadic {
                return self
                    .position()
                    .syntax("can only use ... with final parameter in list");
            }
            let first = self.parameter_type(&mut is_variadic)?;
            let ty = if self.at(",") || self.at(")") {
                None
            } else {
                Some(if self.at("...") {
                    self.parameter_type(&mut is_variadic)?
                } else {
                    self.ty()?
                })
            };
            if is_variadic && !may_be_variadic {
                let position = first.position;
                return position.syntax("can only use ... with final parameter in list");
            }
            entries.push((first, ty));
            if !self.at(")") {
                self.expect(",")?;
            }
        }
        if entries.iter().all(|(_, ty)| ty.is_none()) {
            let types = entries.into_iter();
            let parameters = types.map(|(ty, _)| Parameter { name: None, ty }).collect();
            return Ok((parameters, is_variadic));
        }
        let mut parameters = Vec::new();
        let mut ty = None;
        for (name, own) in entries.into_iter().rev() {
            ty = own.or(ty);
            let Some(ty) = ty.clone() else {
                return name.position.syntax("mixed named and unnamed parameters");
            };
            let text = match name.kind {
                TypeKind::Name(text) if !text.contains('.') => text,
                _ => return name.position.syntax("mixed named and unnamed parameters"),
            };
            let name = Some(Name {
                text,
                position: name.position,
            });
            parameters.push(Parameter { name, ty });
        }
        parameters.reverse();
        Ok((parameters, is_variadic))
    }

    /// Parses a type that may follow `...`, which makes it that of a slice.
    fn parameter_type(&mut self, is_variadic: &mut bool) -> Result<Type> {
        let position = self.position();
        if !self.eat("...") {
            let following = self.tokens.get(self.next + 1).map(|token| &token.kind);
            // This may be a name, which an array or slice can follow.
            if let TokenKind::Identifier(_) = self.token().kind
                && following == Some(&TokenKind::Symbol("["))
                && !self.at_generic_type()
            {
                let kind = TypeKind::Name(self.name()?.text);
                return Ok(Type { position, kind });
            }
            return self.ty();
        }
        *is_variadic = true;
        let kind = TypeKind::Slice(Rc::new(self.ty()?));
        Ok(Type { position, kind })
    }

    /// Parses `[type, type]`.
    fn type_arguments(&mut self) -> Result<Vec<Type>> {
        self.expect("[")?;
        let mut types = Vec::new();
        while !self.eat("]") {
            types.push(self.ty()?);
            if !self.at("]") {
                self.expect(",")?;
            }
        }
        Ok(types)
    }

    fn ty(&mut self) -> Result<Type> {
        self.nested(Self::type_kind)
    }

    /// Parses the element type after `[length]`, where the length may be missing.
    fn list_type(&mut self) -> Result<TypeKind> {
        self.expect("[")?;
        if self.eat("]") {
            return Ok(TypeKind::Slice(Rc::new(self.ty()?)));
        }
        let length = if self.eat("...") {
            None
        } else {
            Some(Rc::new(self.expression()?))
        };
        self.expect("]")?;
        Ok(TypeKind::Array(length, Rc::new(self.ty()?)))
    }

    fn type_kind(&mut self) -> Result<Type> {
        let position = self.position();
        match self.token().kind {
            TokenKind::Identifier(_) => {
                let mut name = self.name()?;
                if self.eat(".") {
                    name.text = format!("{}.{}", name.text, self.name()?.text);
                }
                let kind = if self.at("[") {
                    TypeKind::Generic(name.text, Rc::new(self.type_arguments()?))
                } else {
                    TypeKind::Name(name.text)
                };
                Ok(Type { position, kind })
            }
            TokenKind::Symbol("[") => {
                let kind = self.list_type()?;
                Ok(Type { position, kind })
            }
            TokenKind::Symbol("*") => {
                self.advance();
                let kind = TypeKind::Pointer(Rc::new(self.ty()?));
                Ok(Type { position, kind })
            }
            TokenKind::Symbol("(") => {
                self.advance();
                let ty = self.ty()?;
                self.expect(")")?;
                Ok(ty)
            }
            TokenKind::Symbol("<-") => {
                self.advance();
                if !self.eat_keyword("chan") {
                    return self.unexpected("`chan`");
                }
                let kind = TypeKind::Channel(Direction::Receive, Rc::new(self.ty()?));
                Ok(Type { position, kind })
            }
            TokenKind::Keyword("chan") => {
                self.advance();
                let direction = if self.eat("<-") {
                    Direction::Send
                } else {
                    Direction::Both
                };
                let kind = TypeKind::Channel(direction, Rc::new(self.ty()?));
                Ok(Type { position, kind })
            }
            TokenKind::Keyword("func") => {
                self.advance();
                let kind = TypeKind::Function(Rc::new(self.signature()?));
                Ok(Type { position, kind })
            }
            TokenKind::Keyword("interface") => {
                self.advance();
                let kind = TypeKind::Interface(Rc::new(self.interface()?));
                Ok(Type { position, kind })
            }
            TokenKind::Keyword("map") => {
                self.advance();
                self.expect("[")?;
                let key = Rc::new(self.ty()?);
                self.expect("]")?;
                let kind = TypeKind::Map(key, Rc::new(self.ty()?));
                Ok(Type { position, kind })
            }
            TokenKind::Keyword("struct") => {
                self.advance();
                let kind = TypeKind::Structure(Rc::new(self.fields()?));
                Ok(Type { position, kind })
            }
            _ => self.unexpected("a type"),
        }
    }

    // Statements

    /// Parses statements in braces, and returns the position of the closing one as well.
    fn block(&mut self) -> Result<(Vec<Statement>, Position)> {
        self.expect("{")?;
        let statements = self.nested(|parser| parser.with_header(false, Self::statements))?;
        let end = self.position();
        self.expect("}")?;
        Ok((statements, end))
    }

    /// Parses statements up to `}`, `case` or `default`.
    fn statements(&mut self) -> Result<Vec<Statement>> {
        let mut statements = Vec::new();
        while !self.at_list_end() {
            if self.at_statement_end() {
                self.advance();
                continue;
            }
            statements.push(self.statement()?);
            if !self.at_list_end() {
                self.end_statement("}")?;
            }
        }
        Ok(statements)
    }

    fn at_list_end(&self) -> bool {
        self.at("}")
            || self.at_keyword("case")
            || self.at_keyword("default")
            || self.token().kind == TokenKind::End
    }

    fn statement(&mut self) -> Result<Statement> {
        let position = self.position();
        let TokenKind::Keyword(keyword) = self.token().kind else {
            if self.at("{") {
                let kind = StatementKind::Block(self.block()?.0);
                return Ok(Statement { position, kind });
            }
            let statement = self.simple_statement(false)?;
            return self.label(statement);
        };
        if matches!(
            keyword,
            "func" | "struct" | "map" | "chan" | "interface" | "range"
        ) {
            return self.simple_statement(false);
        }
        self.advance();
        let kind = match keyword {
            "const" => StatementKind::Constants(self.constants()?),
            "var" => StatementKind::Variables(self.variables()?),
            "if" => return self.nested(|parser| parser.if_statement(position)),
            "for" => self.nested(Self::for_statement)?,
            "switch" => self.nested(Self::switch_statement)?,
            "break" => StatementKind::Break(self.optional_label()?),
            "continue" => StatementKind::Continue(self.optional_label()?),
            "fallthrough" => StatementKind::Fallthrough,
            "return" if self.at_statement_end() || self.at("}") => {
                StatementKind::Return(Vec::new())
            }
            "return" => StatementKind::Return(self.expressions()?),
            "type" => StatementKind::Types(self.types()?),
            "go" => StatementKind::Go(self.expression()?),
            "select" => StatementKind::Select(self.nested(Self::select_clauses)?),
            "defer" => {
                self.has_defer = true;
                StatementKind::Defer(self.expression()?)
            }
            "goto" => return position.unsupported("`goto`"),
            _ => return position.syntax(format!("unexpected `{keyword}`, expected a statement")),
        };
        Ok(Statement { position, kind })
    }

    fn optional_label(&mut self) -> Result<Option<Name>> {
        match self.token().kind {
            TokenKind::Identifier(_) => self.name().map(Some),
            _ => Ok(None),
        }
    }

    /// Parses the statement after a label, if the one just parsed is a label.
    fn label(&mut self, statement: Statement) -> Result<Statement> {
        let position = statement.position;
        let StatementKind::Expression(Expression {
            kind: ExpressionKind::Name(text),
            ..
        }) = &statement.kind
        else {
            return Ok(statement);
        };
        if !self.at(":") {
            return Ok(statement);
        }
        let text = text.clone();
        self.advance();
        while self.token().kind == TokenKind::LineEnd {
            self.advance();
        }
        let labeled = if self.at_list_end() || self.at(";") {
            Statement {
                position,
                kind: StatementKind::Empty,
            }
        } else {
            self.nested(Self::statement)?
        };
        Ok(Statement {
            position,
            kind: StatementKind::Labeled(Name { text, position }, Box::new(labeled)),
        })
    }

    /// Parses an expression, an assignment or a short declaration, or the part of a `for`
    /// statement with `range` if there may be one.
    fn simple_statement(&mut self, may_be_range: bool) -> Result<Statement> {
        let position = self.position();
        let range = |targets, is_definition, value| {
            StatementKind::Range(Box::new(Range {
                targets,
                is_definition,
                value,
            }))
        };
        if may_be_range && self.eat_keyword("range") {
            let kind = range(Vec::new(), false, self.expression()?);
            return Ok(Statement { position, kind });
        }
        let mut targets = self.expressions()?;
        let is_definition = self.at(":=");
        if is_definition || self.at("=") {
            self.advance();
            if may_be_range && self.eat_keyword("range") {
                let kind = range(targets, is_definition, self.expression()?);
                return Ok(Statement { position, kind });
            }
            let values = self.expressions()?;
            let kind = if is_definition {
                StatementKind::Define(targets, values)
            } else {
                StatementKind::Assign(targets, values)
            };
            return Ok(Statement { position, kind });
        }
        let (Some(target), true) = (targets.pop(), targets.is_empty()) else {
            return self.unexpected("`:=`, `=` or `,`");
        };
        let operator = self.position();
        let step = [("++", BinaryOp::Add), ("--", BinaryOp::Subtract)];
        let kind = if let Some(op) = self.eat_operator(&step) {
            let one = Expression {
                position: operator,
                kind: ExpressionKind::Literal(Literal::Integer(1.into())),
                height: 1,
            };
            StatementKind::Update(target, op, one)
        } else if let Some(op) = self.eat_operator(UPDATE_OPS) {
            StatementKind::Update(target, op, self.expression()?)
        } else if self.eat("<-") {
            StatementKind::Send(target, self.expression()?)
        } else {
            StatementKind::Expression(target)
        };
        Ok(Statement { position, kind })
    }

    fn eat_operator(&mut self, operators: &[(&str, BinaryOp)]) -> Option<BinaryOp> {
        let &(_, op) = operators.iter().find(|(symbol, _)| self.at(symbol))?;
        self.advance();
        Some(op)
    }

    /// Parses `init; value` up to a brace, both of which can be missing.
    fn header(&mut self) -> Result<(Option<Statement>, Option<Expression>)> {
        let mut first = None;
        if !self.at("{") && !self.at_statement_end() {
            first = Some(self.simple_statement(false)?);
        }
        if !self.at_statement_end() {
            return Ok((None, first.map(as_value).transpose()?));
        }
        self.advance();
        if self.at("{") {
            return Ok((first, None));
        }
        let value = as_value(self.simple_statement(false)?)?;
        Ok((first, Some(value)))
    }

    fn if_statement(&mut self, position: Position) -> Result<Statement> {
        let (init, condition) = self.with_header(true, Self::header)?;
        let Some(condition) = condition else {
            return self.position().syntax("missing condition in if statement");
        };
        let (then_body, _) = self.block()?;
        let mut otherwise = None;
        if self.eat_keyword("else") {
            if !self.at("{") && !self.at_keyword("if") {
                return self.unexpected("`if` or a block");
            }
            otherwise = Some(self.nested(Self::statement)?);
        }
        let kind = StatementKind::If(Box::new(If {
            init,
            condition,
            then_body,
            otherwise,
        }));
        Ok(Statement { position, kind })
    }

    fn for_statement(&mut self) -> Result<StatementKind> {
        let mut statement = self.with_header(true, Self::for_header)?;
        statement.body = self.block()?.0;
        Ok(StatementKind::For(Box::new(statement)))
    }

    /// Parses what is between `for` and the body, which stays empty.
    fn for_header(&mut self) -> Result<For> {
        let mut init = None;
        let mut condition = None;
        let mut post = None;
        if !self.at("{") && !self.at_statement_end() {
            init = Some(self.simple_statement(true)?);
        }
        if let Some(StatementKind::Range(_)) = init.as_ref().map(|init| &init.kind) {
            // Nothing but the body follows.
        } else if self.at("{") {
            // `for condition { }`
            condition = init.take().map(as_value).transpose()?;
        } else {
            if !self.at_statement_end() {
                return self.unexpected("`{`");
            }
            self.advance();
            if self.at("{") {
                return self.position().syntax("expected for loop condition");
            }
            if !self.at_statement_end() {
                condition = Some(as_value(self.simple_statement(false)?)?);
            }
            if !self.at_statement_end() {
                return self.unexpected("`;`");
            }
            self.advance();
            if !self.at("{") {
                let statement = self.simple_statement(false)?;
                if matches!(statement.kind, StatementKind::Define(..)) {
                    let position = statement.position;
                    return position.syntax("cannot declare in post statement of for loop");
                }
                post = Some(statement);
            }
        }
        Ok(For {
            init,
            condition,
            post,
            body: Vec::new(),
        })
    }

    fn select_clauses(&mut self) -> Result<Vec<SelectClause>> {
        self.expect("{")?;
        let mut clauses: Vec<SelectClause> = Vec::new();
        while !self.eat("}") {
            let position = self.position();
            let action = if self.eat_keyword("case") {
                Some(self.communication()?)
            } else if self.eat_keyword("default") {
                if clauses.iter().any(|clause| clause.action.is_none()) {
                    return position.semantic("multiple defaults in select");
                }
                None
            } else {
                return self.unexpected("`case`, `default` or `}`");
            };
            self.expect(":")?;
            let body = self.with_header(false, Self::statements)?;
            clauses.push(SelectClause {
                position,
                action,
                body,
            });
        }
        Ok(clauses)
    }

    fn communication(&mut self) -> Result<Communication> {
        let statement = self.simple_statement(false)?;
        let (targets, is_definition, mut values) = match statement.kind {
            StatementKind::Send(channel, value) => return Ok(Communication::Send(channel, value)),
            StatementKind::Expression(value) => (Vec::new(), false, vec![value]),
            StatementKind::Define(targets, values) => (targets, true, values),
            StatementKind::Assign(targets, values) => (targets, false, values),
            _ => (Vec::new(), false, Vec::new()),
        };
        let value = values.pop().filter(|_| values.is_empty());
        let (Some(value), true) = (value.and_then(received), targets.len() <= 2) else {
            let message = "select case must be receive, send or assign recv";
            return statement.position.semantic(message);
        };
        Ok(Communication::Receive(Range {
            targets,
            is_definition,
            value,
        }))
    }

    fn switch_statement(&mut self) -> Result<StatementKind> {
        let (init, last) = self.with_header(true, Self::switch_header)?;
        self.expect("{")?;
        let mut clauses = Vec::new();
        let mut has_default = false;
        while !self.eat("}") {
            let position = self.position();
            let values = if self.eat_keyword("case") {
                self.expressions()?
            } else if self.eat_keyword("default") {
                if has_default {
                    return position.semantic("multiple defaults in switch");
                }
                has_default = true;
                Vec::new()
            } else {
                return self.unexpected("`case`, `default` or `}`");
            };
            self.expect(":")?;
            let body = self.statements()?;
            clauses.push(Clause {
                position,
                values,
                body,
            });
        }
        let Some(last) = last else {
            let tag = None;
            return Ok(StatementKind::Switch(Box::new(Switch {
                init,
                tag,
                clauses,
            })));
        };
        let position = last.position;
        let guard = |value: Expression| match value.kind {
            ExpressionKind::Assert(value, None) => Ok(*value),
            _ => Err(value),
        };
        let (name, value) = match last.kind {
            StatementKind::Expression(value) => match guard(value) {
                Ok(value) => (None, value),
                Err(tag) => {
                    let tag = Some(tag);
                    return Ok(StatementKind::Switch(Box::new(Switch {
                        init,
                        tag,
                        clauses,
                    })));
                }
            },
            StatementKind::Define(mut targets, mut values) => {
                let (target, value) = (targets.pop(), values.pop().map(guard));
                match (target, value) {
                    (
                        Some(Expression {
                            kind: ExpressionKind::Name(text),
                            position,
                            ..
                        }),
                        Some(Ok(value)),
                    ) if targets.is_empty() && values.is_empty() => {
                        (Some(Name { text, position }), value)
                    }
                    _ => return position.syntax("cannot use a statement as value"),
                }
            }
            _ => return position.syntax("cannot use a statement as value"),
        };
        Ok(StatementKind::TypeSwitch(Box::new(TypeSwitch {
            init,
            name,
            value,
            clauses,
        })))
    }

    /// Parses `init; value` up to a brace, where the value can declare a variable.
    fn switch_header(&mut self) -> Result<(Option<Statement>, Option<Statement>)> {
        let mut first = None;
        if !self.at("{") && !self.at_statement_end() {
            first = Some(self.simple_statement(false)?);
        }
        if !self.at_statement_end() {
            return Ok((None, first));
        }
        self.advance();
        let last = if self.at("{") {
            None
        } else {
            Some(self.simple_statement(false)?)
        };
        Ok((first, last))
    }

    // Expressions

    fn expressions(&mut self) -> Result<Vec<Expression>> {
        let mut expressions = vec![self.expression()?];
        while self.eat(",") {
            expressions.push(self.expression()?);
        }
        Ok(expressions)
    }

    fn expression(&mut self) -> Result<Expression> {
        let expression = self.nested(|parser| parser.binary(0))?;
        self.tallest = self.tallest.max(expression.height);
        Ok(expression)
    }

    /// Parses operators that are at least as strong as those at `level`.
    fn binary(&mut self, level: usize) -> Result<Expression> {
        let Some(operators) = BINARY_OPS.get(level) else {
            return self.unary();
        };
        let mut lhs = self.binary(level + 1)?;
        loop {
            let position = self.position();
            let Some(op) = self.eat_operator(operators) else {
                return Ok(lhs);
            };
            let rhs = self.binary(level + 1)?;
            let height = lhs.height.max(rhs.height);
            let kind = ExpressionKind::Binary(op, Box::new(lhs), Box::new(rhs));
            lhs = expression(position, kind, height)?;
        }
    }

    fn unary(&mut self) -> Result<Expression> {
        let position = self.position();
        let op = match self.token().kind {
            TokenKind::Symbol("+") => UnaryOp::Plus,
            TokenKind::Symbol("-") => UnaryOp::Negate,
            TokenKind::Symbol("!") => UnaryOp::Not,
            TokenKind::Symbol("^") => UnaryOp::Complement,
            TokenKind::Symbol(symbol @ ("*" | "&")) => {
                self.advance();
                let operand = self.nested(Self::unary)?;
                let height = operand.height;
                let kind = if symbol == "*" {
                    ExpressionKind::Dereference(Box::new(operand))
                } else {
                    ExpressionKind::Address(Box::new(operand))
                };
                return expression(position, kind, height);
            }
            TokenKind::Symbol("<-") if !self.at_channel_type() => {
                self.advance();
                let channel = self.nested(Self::unary)?;
                let height = channel.height;
                let kind = ExpressionKind::Receive(Box::new(channel));
                return expression(position, kind, height);
            }
            _ => return self.postfix(),
        };
        self.advance();
        let operand = self.nested(Self::unary)?;
        let height = operand.height;
        expression(
            position,
            ExpressionKind::Unary(op, Box::new(operand)),
            height,
        )
    }

    /// Whether a type like `<-chan int` follows.
    fn at_channel_type(&self) -> bool {
        let next = self.tokens.get(self.next + 1).map(|token| &token.kind);
        self.at("<-") && next == Some(&TokenKind::Keyword("chan"))
    }

    fn postfix(&mut self) -> Result<Expression> {
        let mut value = self.operand()?;
        loop {
            let start = value.position;
            let mut height = value.height;
            let kind = if self.eat(".") {
                if self.eat("(") {
                    let ty = if self.eat_keyword("type") {
                        None
                    } else {
                        Some(self.ty()?)
                    };
                    self.expect(")")?;
                    ExpressionKind::Assert(Box::new(value), ty)
                } else {
                    let name = self.name()?;
                    ExpressionKind::Select(Box::new(value), name.text)
                }
            } else if self.eat("(") {
                let (arguments, is_spread) = self.with_header(false, Self::arguments)?;
                let heights = arguments.iter().map(|argument| argument.height);
                height = height.max(heights.max().unwrap_or(0));
                ExpressionKind::Call(Box::new(value), arguments, is_spread)
            } else if self.eat("[") {
                let kind = self.with_header(false, |parser| parser.index(value))?;
                height = height.max(match &kind {
                    ExpressionKind::Index(_, index) => index.height,
                    ExpressionKind::Instance(_, types) => {
                        types.iter().map(|ty| ty.height).max().unwrap_or(0)
                    }
                    ExpressionKind::Slice(_, bounds) => {
                        let heights = bounds.iter().flatten().map(|bound| bound.height);
                        heights.max().unwrap_or(0)
                    }
                    _ => 0,
                });
                kind
            } else {
                return Ok(value);
            };
            value = expression(start, kind, height)?;
            if self.at("{")
                && !self.is_header
                && matches!(
                    value.kind,
                    ExpressionKind::Index(..) | ExpressionKind::Instance(..)
                )
                && let Some(ty) = as_type(&value)
            {
                value = self.composite(ty)?;
            }
        }
    }

    /// Parses what follows `(` in a call.
    fn arguments(&mut self) -> Result<(Vec<Expression>, bool)> {
        let mut arguments = Vec::new();
        let mut is_spread = false;
        while !self.eat(")") {
            arguments.push(self.expression()?);
            is_spread = self.eat("...");
            if !self.at(")") {
                self.expect(",")?;
                if is_spread && !self.at(")") {
                    return self.unexpected("`)`");
                }
            }
        }
        Ok((arguments, is_spread))
    }

    /// Parses what follows `[` after a value.
    fn index(&mut self, value: Expression) -> Result<ExpressionKind> {
        let mut bounds = [None, None, None];
        let mut colons = 0;
        loop {
            if !self.at(":") && !self.at("]") {
                bounds[colons] = Some(Box::new(self.expression()?));
            }
            if let (0, Some(_), true) = (colons, &bounds[0], self.at(",")) {
                let mut types: Vec<Expression> = bounds[0].take().map(|b| *b).into_iter().collect();
                while self.eat(",") && !self.at("]") {
                    types.push(self.expression()?);
                }
                self.expect("]")?;
                return Ok(ExpressionKind::Instance(Box::new(value), types));
            }
            if colons == 2 || !self.eat(":") {
                break;
            }
            colons += 1;
        }
        let position = self.position();
        self.expect("]")?;
        let value = Box::new(value);
        match (colons, bounds) {
            (0, [Some(index), ..]) => Ok(ExpressionKind::Index(value, index)),
            (0, _) => position.syntax("expected operand"),
            (2, [_, None, _]) => position.syntax("middle index required in 3-index slice"),
            (2, [_, _, None]) => position.syntax("final index required in 3-index slice"),
            (_, bounds) => Ok(ExpressionKind::Slice(value, bounds)),
        }
    }

    /// Parses the elements of a composite literal in braces.
    fn elements(&mut self) -> Result<Vec<Element>> {
        self.with_header(false, Self::element_list)
    }

    fn element_list(&mut self) -> Result<Vec<Element>> {
        self.expect("{")?;
        let mut elements = Vec::new();
        while !self.eat("}") {
            let mut key = None;
            let mut value = self.element_value()?;
            if self.at(":") {
                self.advance();
                key = Some(value);
                value = self.element_value()?;
            }
            elements.push(Element { key, value });
            if !self.at("}") {
                self.expect(",")?;
            }
        }
        Ok(elements)
    }

    fn element_value(&mut self) -> Result<ElementValue> {
        let position = self.position();
        if self.at("{") {
            let elements = self.nested(Self::elements)?;
            return Ok(ElementValue::Elements(position, elements));
        }
        self.expression().map(ElementValue::Expression)
    }

    fn operand(&mut self) -> Result<Expression> {
        let position = self.position();
        let kind = match &self.token().kind {
            TokenKind::Identifier(name) => {
                let name = name.clone();
                self.advance();
                if self.at("{") && !self.is_header {
                    let kind = TypeKind::Name(name);
                    return self.composite(Type { position, kind });
                }
                return expression(position, ExpressionKind::Name(name), 0);
            }
            TokenKind::Literal(literal) => ExpressionKind::Literal(literal.clone()),
            TokenKind::Symbol("(") => {
                self.advance();
                let inner = self.with_header(false, Self::expression)?;
                self.expect(")")?;
                let height = inner.height;
                return expression(position, ExpressionKind::Group(Box::new(inner)), height);
            }
            TokenKind::Symbol("[")
            | TokenKind::Keyword("chan" | "func" | "interface" | "map" | "struct") => {
                // This reports the types that are not supported.
                let ty = self.ty()?;
                if self.at("{") {
                    if let TypeKind::Function(signature) = ty.kind {
                        return self.literal(position, signature);
                    }
                    return self.composite(ty);
                }
                return expression(position, ExpressionKind::Type(ty), 0);
            }
            _ if self.at_channel_type() => {
                let ty = self.ty()?;
                if self.at("(") {
                    // Go receives from the result of a conversion to `chan` here.
                    let what = "conversions after `<-` without parentheses around the type";
                    return position.unsupported(what);
                }
                return expression(position, ExpressionKind::Type(ty), 0);
            }
            _ => return self.unexpected("an expression"),
        };
        self.advance();
        expression(position, kind, 0)
    }

    fn composite(&mut self, ty: Type) -> Result<Expression> {
        let position = ty.position;
        let elements = self.nested(Self::elements)?;
        let height = elements.iter().map(element_height).max().unwrap_or(0);
        expression(position, ExpressionKind::Composite(ty, elements), height)
    }

    /// Parses the body of a function literal.
    fn literal(&mut self, position: Position, signature: Rc<Signature>) -> Result<Expression> {
        let Ok(signature) = Rc::try_unwrap(signature) else {
            return self.unexpected("an expression");
        };
        // Expressions in the body count as parts of this one.
        let outer = std::mem::take(&mut self.tallest);
        let outer_defer = std::mem::take(&mut self.has_defer);
        let (body, end) = self.block()?;
        let has_defer = std::mem::replace(&mut self.has_defer, outer_defer);
        let height = self.tallest;
        self.tallest = self.tallest.max(outer);
        let text = "func".to_owned();
        let function = Function {
            name: Name { text, position },
            receiver: None,
            type_parameters: Vec::new(),
            signature,
            body,
            has_body: true,
            has_defer,
            end,
        };
        expression(
            position,
            ExpressionKind::Function(Box::new(function)),
            height,
        )
    }
}

fn element_height(element: &Element) -> usize {
    let height = |value: &ElementValue| match value {
        ElementValue::Expression(value) => value.height,
        ElementValue::Elements(_, elements) => {
            1 + elements.iter().map(element_height).max().unwrap_or(0)
        }
    };
    let key = element.key.as_ref().map_or(0, height);
    key.max(height(&element.value))
}

/// Creates an expression, given the greatest height of its parts.
fn expression(position: Position, kind: ExpressionKind, height: usize) -> Result<Expression> {
    if height >= MAXIMUM_DEPTH {
        return too_deep(position);
    }
    Ok(Expression {
        position,
        kind,
        height: height + 1,
    })
}

/// Turns the expression for a generic type into a type.
pub(crate) fn as_type(value: &Expression) -> Option<Type> {
    let position = value.position;
    let kind = match &value.kind {
        ExpressionKind::Name(name) => TypeKind::Name(name.clone()),
        ExpressionKind::Select(package, name) => match &package.kind {
            ExpressionKind::Name(package) => TypeKind::Name(format!("{package}.{name}")),
            _ => return None,
        },
        ExpressionKind::Type(ty) => return Some(ty.clone()),
        ExpressionKind::Group(inner) => return as_type(inner),
        ExpressionKind::Dereference(inner) => TypeKind::Pointer(Rc::new(as_type(inner)?)),
        ExpressionKind::Index(base, argument) => generic(base, std::slice::from_ref(argument))?,
        ExpressionKind::Instance(base, arguments) => {
            let arguments: Vec<_> = arguments.iter().collect();
            generic(base, &arguments)?
        }
        _ => return None,
    };
    Some(Type { position, kind })
}

fn generic<E: std::borrow::Borrow<Expression>>(
    base: &Expression,
    arguments: &[E],
) -> Option<TypeKind> {
    let ExpressionKind::Name(name) = &base.kind else {
        return None;
    };
    let types = arguments.iter().map(|argument| as_type(argument.borrow()));
    let types = types.collect::<Option<Vec<_>>>()?;
    Some(TypeKind::Generic(name.clone(), Rc::new(types)))
}

fn too_deep<T>(position: Position) -> Result<T> {
    position.unsupported("code nested this deeply")
}

/// Returns the channel that an expression receives from.
fn received(value: Expression) -> Option<Expression> {
    match value.kind {
        ExpressionKind::Group(inner) => received(*inner),
        ExpressionKind::Receive(channel) => Some(*channel),
        _ => None,
    }
}

/// Returns the expression that a statement consists of.
fn as_value(statement: Statement) -> Result<Expression> {
    match statement.kind {
        StatementKind::Expression(value) => Ok(value),
        _ => statement.position.syntax("cannot use a statement as value"),
    }
}
