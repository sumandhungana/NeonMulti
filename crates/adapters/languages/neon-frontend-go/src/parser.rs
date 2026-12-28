//! Turns tokens into the syntax tree.

use std::rc::Rc;

use crate::ast::{
    BinaryOp, Clause, ConstantSource, ConstantSpec, Element, ElementValue, Expression,
    ExpressionKind, File, For, Function, If, Import, Literal, Name, Parameter, Range, Statement,
    StatementKind, Switch, Type, TypeKind, UnaryOp, VariableSpec,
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
    }
    .file()
}

struct Parser {
    /// Ends with [`TokenKind::End`].
    tokens: Vec<Token>,
    next: usize,
    depth: usize,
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
        if self.at("{") {
            return self.position().unsupported("composite literals");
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
        let mut file = File {
            imports: Vec::new(),
            constants: Vec::new(),
            variables: Vec::new(),
            functions: Vec::new(),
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
                "type" => return position.unsupported("type declarations"),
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

    fn function(&mut self) -> Result<Function> {
        if self.at("(") {
            return self.position().unsupported("methods");
        }
        let name = self.name()?;
        if self.at("[") {
            return self.position().unsupported("generic functions");
        }
        let (parameters, is_variadic) = self.parameters(true)?;
        let results = if self.at("(") {
            self.parameters(false)?.0
        } else if self.at("{") || self.at_statement_end() {
            Vec::new()
        } else {
            let ty = self.ty()?;
            vec![Parameter { name: None, ty }]
        };
        if !self.at("{") {
            return name.position.syntax("missing function body");
        }
        let (body, end) = self.block()?;
        Ok(Function {
            name,
            parameters,
            is_variadic,
            results,
            body,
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
                Some(self.parameter_type(&mut is_variadic)?)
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
            let TypeKind::Name(text) = name.kind else {
                return name.position.syntax("mixed named and unnamed parameters");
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
        let what = match self.token().kind {
            TokenKind::Identifier(_) => {
                let name = self.name()?;
                if self.at(".") {
                    return position.unsupported("types of packages");
                }
                if self.at("[") {
                    return position.unsupported("generic types");
                }
                let kind = TypeKind::Name(name.text);
                return Ok(Type { position, kind });
            }
            TokenKind::Symbol("[") => {
                let kind = self.list_type()?;
                return Ok(Type { position, kind });
            }
            TokenKind::Symbol("*") => "pointers",
            TokenKind::Symbol("(") => "types in parentheses",
            TokenKind::Symbol("<-") | TokenKind::Keyword("chan") => "channels",
            TokenKind::Keyword("func") => "functions as values",
            TokenKind::Keyword("interface") => "interfaces",
            TokenKind::Keyword("map") => "maps",
            TokenKind::Keyword("struct") => "structures",
            _ => return self.unexpected("a type"),
        };
        position.unsupported(what)
    }

    // Statements

    /// Parses statements in braces, and returns the position of the closing one as well.
    fn block(&mut self) -> Result<(Vec<Statement>, Position)> {
        self.expect("{")?;
        let statements = self.nested(Self::statements)?;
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
            "type" => return position.unsupported("type declarations"),
            "go" => return position.unsupported("goroutines"),
            "defer" | "goto" | "select" => {
                return position.unsupported(format!("`{keyword}`"));
            }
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
        } else if self.at("<-") {
            return operator.unsupported("channels");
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
        let (init, condition) = self.header()?;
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
        let (body, _) = self.block()?;
        Ok(StatementKind::For(Box::new(For {
            init,
            condition,
            post,
            body,
        })))
    }

    fn switch_statement(&mut self) -> Result<StatementKind> {
        let (init, tag) = self.header()?;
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
            clauses.push(Clause { values, body });
        }
        Ok(StatementKind::Switch(Box::new(Switch {
            init,
            tag,
            clauses,
        })))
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
        self.nested(|parser| parser.binary(0))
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
            TokenKind::Symbol("*" | "&") => return position.unsupported("pointers"),
            TokenKind::Symbol("<-") => return position.unsupported("channels"),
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

    fn postfix(&mut self) -> Result<Expression> {
        let mut value = self.operand()?;
        loop {
            let position = self.position();
            let start = value.position;
            let mut height = value.height;
            let kind = if self.eat(".") {
                if self.at("(") {
                    return position.unsupported("type assertions");
                }
                let name = self.name()?;
                ExpressionKind::Select(Box::new(value), name.text)
            } else if self.eat("(") {
                let mut arguments = Vec::new();
                let mut is_spread = false;
                while !self.eat(")") {
                    let argument = self.expression()?;
                    height = height.max(argument.height);
                    arguments.push(argument);
                    is_spread = self.eat("...");
                    if !self.at(")") {
                        self.expect(",")?;
                        if is_spread && !self.at(")") {
                            return self.unexpected("`)`");
                        }
                    }
                }
                ExpressionKind::Call(Box::new(value), arguments, is_spread)
            } else if self.eat("[") {
                let kind = self.index(value)?;
                height = height.max(match &kind {
                    ExpressionKind::Index(_, index) => index.height,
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
        }
    }

    /// Parses what follows `[` after a value.
    fn index(&mut self, value: Expression) -> Result<ExpressionKind> {
        let mut bounds = [None, None, None];
        let mut colons = 0;
        loop {
            if !self.at(":") && !self.at("]") {
                bounds[colons] = Some(Box::new(self.expression()?));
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
        self.expect("{")?;
        let mut elements = Vec::new();
        while !self.eat("}") {
            let mut key = None;
            let mut value = self.element_value()?;
            if self.at(":") {
                let ElementValue::Expression(index) = value else {
                    return self.unexpected("`,` or `}`");
                };
                self.advance();
                key = Some(index);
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
            TokenKind::Identifier(name) => ExpressionKind::Name(name.clone()),
            TokenKind::Literal(literal) => ExpressionKind::Literal(literal.clone()),
            TokenKind::Symbol("(") => {
                self.advance();
                let inner = self.expression()?;
                self.expect(")")?;
                let height = inner.height;
                return expression(position, ExpressionKind::Group(Box::new(inner)), height);
            }
            TokenKind::Symbol("[")
            | TokenKind::Keyword("chan" | "func" | "interface" | "map" | "struct") => {
                // This reports the types that are not supported.
                let ty = self.ty()?;
                if self.at("{") {
                    let elements = self.nested(Self::elements)?;
                    let height = elements.iter().map(element_height).max().unwrap_or(0);
                    return expression(position, ExpressionKind::Composite(ty, elements), height);
                }
                return expression(position, ExpressionKind::Type(ty), 0);
            }
            _ => return self.unexpected("an expression"),
        };
        self.advance();
        expression(position, kind, 0)
    }
}

fn element_height(element: &Element) -> usize {
    let key = element.key.as_ref().map_or(0, |key| key.height);
    let value = match &element.value {
        ElementValue::Expression(value) => value.height,
        ElementValue::Elements(_, elements) => {
            1 + elements.iter().map(element_height).max().unwrap_or(0)
        }
    };
    key.max(value)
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

fn too_deep<T>(position: Position) -> Result<T> {
    position.unsupported("code nested this deeply")
}

/// Returns the expression that a statement consists of.
fn as_value(statement: Statement) -> Result<Expression> {
    match statement.kind {
        StatementKind::Expression(value) => Ok(value),
        _ => statement.position.syntax("cannot use a statement as value"),
    }
}
