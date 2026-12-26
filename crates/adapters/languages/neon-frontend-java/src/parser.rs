//! Parses tokens into the syntax tree.

use crate::ast::{
    BinaryOp, Case, Class, Expression, ExpressionKind, Field, Literal, Loop, Method, Parameter,
    Statement, StatementKind, Switch, UnaryOp, Variable,
};
use crate::error::{JavaError, Position};
use crate::lexer::{Token, TokenKind};
use crate::types::JavaType;

type Result<T> = std::result::Result<T, JavaError>;

/// How deeply statements and expressions may nest. Every later stage recurses
/// over the tree, so this keeps them from exhausting the stack.
const MAXIMUM_DEPTH: usize = 200;

/// Parses a source file.
pub(crate) fn parse(tokens: Vec<Token>) -> Result<Vec<Class>> {
    parse_as(tokens, false)
}

/// Parses the source of the library, which may declare native methods.
pub(crate) fn parse_library(tokens: Vec<Token>) -> Result<Vec<Class>> {
    parse_as(tokens, true)
}

fn parse_as(tokens: Vec<Token>, is_library: bool) -> Result<Vec<Class>> {
    let mut parser = Parser {
        tokens,
        next: 0,
        depth: 0,
        tallest: 0,
        is_in_label: false,
        is_library,
    };
    parser.source_file()
}

#[derive(Default)]
struct Modifiers {
    is_public: bool,
    is_private: bool,
    is_static: bool,
    is_final: bool,
    is_native: bool,
}

struct Parser {
    tokens: Vec<Token>,
    /// The index of the next token; never past the final `End`.
    next: usize,
    /// How many statements and expressions surround the next token.
    depth: usize,
    /// The height of the tallest expression built since this was last reset.
    tallest: usize,
    /// Whether a `->` ends the current expression instead of starting a lambda.
    is_in_label: bool,
    is_library: bool,
}

impl Parser {
    // Token access

    fn kind_at(&self, offset: usize) -> &TokenKind {
        self.tokens
            .get(self.next + offset)
            .map_or(&TokenKind::End, |token| &token.kind)
    }

    fn peek(&self) -> &TokenKind {
        self.kind_at(0)
    }

    fn position(&self) -> Position {
        self.tokens[self.next].position
    }

    fn bump(&mut self) {
        if self.next + 1 < self.tokens.len() {
            self.next += 1;
        }
    }

    fn is_symbol_at(&self, offset: usize, symbol: &str) -> bool {
        matches!(self.kind_at(offset), TokenKind::Symbol(text) if *text == symbol)
    }

    fn is_symbol(&self, symbol: &str) -> bool {
        self.is_symbol_at(0, symbol)
    }

    fn eat(&mut self, symbol: &str) -> bool {
        let found = self.is_symbol(symbol);
        if found {
            self.bump();
        }
        found
    }

    fn expect(&mut self, symbol: &str) -> Result<()> {
        if self.eat(symbol) {
            Ok(())
        } else {
            self.expected(&format!("`{symbol}`"))
        }
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        let found = matches!(self.peek(), TokenKind::Keyword(text) if *text == keyword);
        if found {
            self.bump();
        }
        found
    }

    fn expected<T>(&self, what: &str) -> Result<T> {
        self.position()
            .syntax(format!("expected {what}, found {}", self.peek()))
    }

    fn identifier(&mut self) -> Result<String> {
        let TokenKind::Identifier(name) = self.peek() else {
            return self.expected("a name");
        };
        let name = name.clone();
        self.bump();
        Ok(name)
    }

    fn primitive_type(&mut self) -> Option<JavaType> {
        let TokenKind::Keyword(word) = self.peek() else {
            return None;
        };
        let ty = JavaType::from_keyword(word)?;
        self.bump();
        Some(ty)
    }

    /// Runs `parse` one level deeper.
    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.depth += 1;
        if self.depth > MAXIMUM_DEPTH {
            return self.position().unsupported("code nested this deeply");
        }
        let result = parse(self);
        self.depth -= 1;
        result
    }

    // Declarations

    fn source_file(&mut self) -> Result<Vec<Class>> {
        if self.eat_keyword("package") {
            self.qualified_name()?;
            self.expect(";")?;
        }
        loop {
            let position = self.position();
            if self.eat_keyword("import") {
                self.eat_keyword("static");
                let name = self.qualified_name()?;
                if name.first().is_none_or(|first| first != "java") {
                    return position.unsupported("imports from outside the Java library");
                }
                if self.eat(".") {
                    self.expect("*")?;
                }
                self.expect(";")?;
            } else if !self.eat(";") {
                break;
            }
        }
        let mut classes = Vec::new();
        while *self.peek() != TokenKind::End {
            if !self.eat(";") {
                classes.push(self.class()?);
            }
        }
        Ok(classes)
    }

    /// Reads names separated by dots, stopping before a dot that no name follows.
    fn qualified_name(&mut self) -> Result<Vec<String>> {
        let mut names = vec![self.identifier()?];
        while self.is_symbol(".") && matches!(self.kind_at(1), TokenKind::Identifier(_)) {
            self.bump();
            names.push(self.identifier()?);
        }
        Ok(names)
    }

    fn modifiers(&mut self) -> Result<Modifiers> {
        let mut modifiers = Modifiers::default();
        loop {
            let position = self.position();
            let flag = match self.peek() {
                TokenKind::Keyword("public") => &mut modifiers.is_public,
                TokenKind::Keyword("private") => &mut modifiers.is_private,
                TokenKind::Keyword("static") => &mut modifiers.is_static,
                TokenKind::Keyword("final") => &mut modifiers.is_final,
                TokenKind::Keyword("native") if self.is_library => &mut modifiers.is_native,
                // Neither affects what this subset can express.
                TokenKind::Keyword("protected" | "strictfp") => {
                    self.bump();
                    continue;
                }
                TokenKind::Keyword(
                    word @ ("abstract" | "native" | "synchronized" | "transient" | "volatile"
                    | "default"),
                ) => return position.unsupported(format!("the modifier `{word}`")),
                TokenKind::Symbol("@") => return position.unsupported("annotations"),
                _ => return Ok(modifiers),
            };
            if *flag {
                return position.syntax("repeated modifier");
            }
            *flag = true;
            self.bump();
        }
    }

    fn class(&mut self) -> Result<Class> {
        self.modifiers()?;
        let position = self.position();
        match self.peek() {
            TokenKind::Keyword("interface") => return position.unsupported("interfaces"),
            TokenKind::Keyword("enum") => return position.unsupported("enums"),
            TokenKind::Identifier(name) if name == "record" => {
                return position.unsupported("records");
            }
            _ => {}
        }
        if !self.eat_keyword("class") {
            return self.expected("a class");
        }
        let position = self.position();
        let name = self.identifier()?;
        match self.peek() {
            TokenKind::Symbol("<") => return self.position().unsupported("generic classes"),
            TokenKind::Keyword("extends" | "implements") => {
                return self.position().unsupported("inheritance");
            }
            _ => {}
        }
        self.expect("{")?;
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        while !self.eat("}") {
            if !self.eat(";") {
                self.member(&mut fields, &mut methods)?;
            }
        }
        Ok(Class {
            name,
            position,
            fields,
            methods,
        })
    }

    fn member(&mut self, fields: &mut Vec<Field>, methods: &mut Vec<Method>) -> Result<()> {
        let start = self.position();
        let modifiers = self.modifiers()?;
        match self.peek() {
            TokenKind::Keyword("class" | "interface" | "enum") => {
                return self.position().unsupported("nested classes");
            }
            TokenKind::Symbol("{") => return self.position().unsupported("initializer blocks"),
            TokenKind::Symbol("<") => return self.position().unsupported("generic methods"),
            TokenKind::Identifier(_) if self.is_symbol_at(1, "(") => {
                return self.position().unsupported("constructors");
            }
            _ => {}
        }
        let result = if self.eat_keyword("void") {
            None
        } else {
            Some(self.supported_type("as method and field types")?)
        };
        let position = self.position();
        let name = self.identifier()?;
        if self.is_symbol("[") {
            return position.unsupported("arrays");
        }
        if !self.is_symbol("(") {
            let Some(ty) = result else {
                return self.expected("`(`");
            };
            if !modifiers.is_static {
                return position.unsupported("instance fields (add `static`)");
            }
            return self.fields(&modifiers, ty, position, name, fields);
        }
        if !modifiers.is_static {
            return start.unsupported("instance methods (add `static`)");
        }
        self.expect("(")?;
        let mut parameters = Vec::new();
        if !self.eat(")") {
            loop {
                parameters.push(self.parameter()?);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        // Without `try`, declaring exceptions has no effect.
        if self.eat_keyword("throws") {
            self.qualified_name()?;
            while self.eat(",") {
                self.qualified_name()?;
            }
        }
        let body = if modifiers.is_native {
            self.expect(";")?;
            None
        } else {
            Some(self.block()?)
        };
        methods.push(Method {
            name,
            position,
            is_public: modifiers.is_public,
            is_private: modifiers.is_private,
            parameters,
            result,
            body,
        });
        Ok(())
    }

    /// Parses the rest of a field declaration after the first name.
    fn fields(
        &mut self,
        modifiers: &Modifiers,
        ty: JavaType,
        mut position: Position,
        mut name: String,
        fields: &mut Vec<Field>,
    ) -> Result<()> {
        loop {
            let value = if self.eat("=") {
                Some(self.expression()?)
            } else {
                None
            };
            if modifiers.is_final && value.is_none() {
                return position.unsupported("final fields without an initial value");
            }
            fields.push(Field {
                name,
                position,
                is_private: modifiers.is_private,
                is_final: modifiers.is_final,
                ty,
                value,
            });
            if !self.eat(",") {
                return self.expect(";");
            }
            position = self.position();
            name = self.identifier()?;
            if self.is_symbol("[") {
                return position.unsupported("arrays");
            }
        }
    }

    fn parameter(&mut self) -> Result<Parameter> {
        let is_final = self.eat_keyword("final");
        let start = self.position();
        let is_string = matches!(self.peek(), TokenKind::Identifier(name) if name == "String");
        let mut ty = None;
        let mut is_array = false;
        if is_string {
            self.bump();
            is_array = self.array_brackets()? || self.eat("...");
        } else {
            ty = Some(self.supported_type("as parameter types")?);
        }
        let position = self.position();
        let name = self.identifier()?;
        is_array |= is_string && self.array_brackets()?;
        if is_string && !is_array {
            return start.unsupported("`String` as a parameter type");
        }
        Ok(Parameter {
            name,
            position,
            is_final,
            ty,
        })
    }

    /// Reads one `[]`, if there is one.
    fn array_brackets(&mut self) -> Result<bool> {
        if !self.eat("[") {
            return Ok(false);
        }
        self.expect("]")?;
        Ok(true)
    }

    /// Reads a primitive type, naming the unsupported type otherwise.
    fn supported_type(&mut self, usage: &str) -> Result<JavaType> {
        let position = self.position();
        let Some(ty) = self.primitive_type() else {
            return match self.peek() {
                TokenKind::Identifier(name) => position.unsupported(format!("`{name}` {usage}")),
                _ => self.expected("a type"),
            };
        };
        if self.is_symbol("[") || self.is_symbol("...") {
            return position.unsupported("arrays");
        }
        Ok(ty)
    }

    // Statements

    fn block(&mut self) -> Result<Vec<Statement>> {
        self.expect("{")?;
        let mut statements = Vec::new();
        while !self.eat("}") {
            if *self.peek() == TokenKind::End {
                return self.expected("`}`");
            }
            statements.push(self.block_statement()?);
        }
        Ok(statements)
    }

    fn block_statement(&mut self) -> Result<Statement> {
        match self.declaration()? {
            Some(declaration) => {
                self.expect(";")?;
                Ok(declaration)
            }
            None => self.statement(),
        }
    }

    /// Whether a `yield` statement starts here. A variable of that name can still
    /// be assigned.
    fn is_yield(&self) -> bool {
        let is_step = |offset| self.is_symbol_at(offset, "++") || self.is_symbol_at(offset, "--");
        matches!(self.peek(), TokenKind::Identifier(name) if name == "yield")
            && match self.kind_at(1) {
                TokenKind::Symbol("++" | "--") => !self.is_symbol_at(2, ";") || is_step(2),
                TokenKind::Symbol(symbol) => matches!(*symbol, "(" | "+" | "-" | "!" | "~"),
                TokenKind::End => false,
                _ => true,
            }
    }

    /// Parses a switch after the keyword.
    fn switch(&mut self, is_expression: bool) -> Result<Switch> {
        let value = self.parenthesized()?;
        self.expect("{")?;
        let mut cases: Vec<Case> = Vec::new();
        let mut has_arrows = false;
        while !self.eat("}") {
            let position = self.position();
            let mut labels = Vec::new();
            let is_default = self.eat_keyword("default");
            if !is_default {
                if !self.eat_keyword("case") {
                    return self.expected("`case`, `default` or `}`");
                }
                let outer = std::mem::replace(&mut self.is_in_label, true);
                labels.push(self.nested(Self::conditional)?);
                while self.eat(",") {
                    labels.push(self.nested(Self::conditional)?);
                }
                self.is_in_label = outer;
            }
            let is_arrow = self.is_symbol("->");
            if !is_arrow && !self.is_symbol(":") {
                return self.expected("`:` or `->`");
            }
            if !cases.is_empty() && is_arrow != has_arrows {
                return self
                    .position()
                    .syntax("cases with `:` and `->` cannot be mixed");
            }
            has_arrows = is_arrow;
            self.bump();
            let outer = std::mem::replace(&mut self.is_in_label, false);
            let body = if is_arrow {
                vec![self.arrow_body(is_expression)?]
            } else {
                let mut body = Vec::new();
                while !self.is_symbol("}")
                    && !matches!(self.peek(), TokenKind::Keyword("case" | "default"))
                {
                    body.push(self.block_statement()?);
                }
                body
            };
            self.is_in_label = outer;
            cases.push(Case {
                position,
                labels,
                is_default,
                body,
            });
        }
        Ok(Switch {
            value,
            has_arrows,
            cases,
        })
    }

    fn arrow_body(&mut self, is_expression: bool) -> Result<Statement> {
        if self.is_symbol("{") || matches!(self.peek(), TokenKind::Keyword("throw")) {
            return self.statement();
        }
        let position = self.position();
        let kind = if is_expression {
            StatementKind::Yield(self.expression()?)
        } else {
            StatementKind::Expression(self.statement_expression()?)
        };
        self.expect(";")?;
        Ok(Statement { position, kind })
    }

    /// Whether a name here is a type, because a variable name follows it.
    fn is_reference_declaration(&self) -> bool {
        let mut offset = 1;
        if !matches!(self.peek(), TokenKind::Identifier(_)) {
            return false;
        }
        while self.is_symbol_at(offset, ".")
            && matches!(self.kind_at(offset + 1), TokenKind::Identifier(_))
        {
            offset += 2;
        }
        let is_array = self.is_symbol_at(offset, "[") && self.is_symbol_at(offset + 1, "]");
        let is_generic = self.is_symbol_at(offset, "<")
            && matches!(self.kind_at(offset + 1), TokenKind::Identifier(_))
            && (self.is_symbol_at(offset + 2, ">") || self.is_symbol_at(offset + 2, ","));
        is_array || is_generic || matches!(self.kind_at(offset), TokenKind::Identifier(_))
    }

    /// Parses a variable declaration without the semicolon, if there is one.
    fn declaration(&mut self) -> Result<Option<Statement>> {
        if self.is_yield() {
            return Ok(None);
        }
        let position = self.position();
        let is_final = self.eat_keyword("final");
        let start = self.position();
        let is_var = matches!(self.peek(), TokenKind::Identifier(name) if name == "var")
            && matches!(self.kind_at(1), TokenKind::Identifier(_));
        let ty = if is_var {
            self.bump();
            None
        } else if self.is_reference_declaration() {
            let name = self.qualified_name()?.join(".");
            return start.unsupported(format!("variables of type `{name}`"));
        } else if let Some(ty) = self.primitive_type() {
            if self.is_symbol("[") {
                return start.unsupported("arrays");
            }
            Some(ty)
        } else if is_final {
            return self.expected("a type");
        } else {
            return match self.peek() {
                TokenKind::Keyword("class" | "interface" | "enum" | "abstract") => {
                    start.unsupported("local classes")
                }
                _ => Ok(None),
            };
        };
        let mut variables = Vec::new();
        loop {
            let position = self.position();
            let name = self.identifier()?;
            if self.is_symbol("[") {
                return position.unsupported("arrays");
            }
            let value = if self.eat("=") {
                Some(self.expression()?)
            } else {
                None
            };
            variables.push(Variable {
                name,
                position,
                value,
            });
            if !self.eat(",") {
                break;
            }
        }
        if is_var && variables.len() > 1 {
            return position.semantic("`var` can only declare one variable");
        }
        let kind = StatementKind::Declare {
            ty,
            is_final,
            variables,
        };
        Ok(Some(Statement { position, kind }))
    }

    fn statement(&mut self) -> Result<Statement> {
        self.nested(|parser| {
            let position = parser.position();
            let kind = parser.statement_kind()?;
            Ok(Statement { position, kind })
        })
    }

    fn statement_kind(&mut self) -> Result<StatementKind> {
        let position = self.position();
        match *self.peek() {
            TokenKind::Symbol("{") => return self.block().map(StatementKind::Block),
            TokenKind::Symbol(";") => {
                self.bump();
                return Ok(StatementKind::Empty);
            }
            TokenKind::Identifier(_) => {
                if self.is_symbol_at(1, ":") {
                    let mut labels = Vec::new();
                    while self.is_symbol_at(1, ":") {
                        labels.push(self.identifier()?);
                        self.bump();
                    }
                    return match self.loop_statement(labels)? {
                        Some(statement) => Ok(statement),
                        None => position.unsupported("labels on statements other than loops"),
                    };
                }
                if self.is_yield() {
                    self.bump();
                    let value = self.expression()?;
                    self.expect(";")?;
                    return Ok(StatementKind::Yield(value));
                }
            }
            TokenKind::Keyword(word @ ("try" | "throw" | "synchronized" | "assert")) => {
                return position.unsupported(format!("`{word}`"));
            }
            _ => {}
        }
        if let Some(statement) = self.loop_statement(Vec::new())? {
            return Ok(statement);
        }
        if self.eat_keyword("switch") {
            return self.switch(false).map(StatementKind::Switch);
        }
        if self.eat_keyword("if") {
            let condition = self.parenthesized()?;
            let then_body = Box::new(self.statement()?);
            let else_body = if self.eat_keyword("else") {
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            return Ok(StatementKind::If {
                condition,
                then_body,
                else_body,
            });
        }
        let statement = if self.eat_keyword("break") {
            StatementKind::Break(self.optional_label()?)
        } else if self.eat_keyword("continue") {
            StatementKind::Continue(self.optional_label()?)
        } else if self.eat_keyword("return") {
            StatementKind::Return(if self.is_symbol(";") {
                None
            } else {
                Some(self.expression()?)
            })
        } else {
            StatementKind::Expression(self.statement_expression()?)
        };
        self.expect(";")?;
        Ok(statement)
    }

    fn optional_label(&mut self) -> Result<Option<String>> {
        if self.is_symbol(";") {
            Ok(None)
        } else {
            self.identifier().map(Some)
        }
    }

    fn parenthesized(&mut self) -> Result<Expression> {
        self.expect("(")?;
        let expression = self.expression()?;
        self.expect(")")?;
        Ok(expression)
    }

    /// Parses a loop, or returns `None` if there is none.
    fn loop_statement(&mut self, labels: Vec<String>) -> Result<Option<StatementKind>> {
        let mut initializers = Vec::new();
        let mut condition = None;
        let mut update = Vec::new();
        let mut is_condition_last = false;
        let body;
        if self.eat_keyword("while") {
            condition = Some(self.parenthesized()?);
            body = self.statement()?;
        } else if self.eat_keyword("do") {
            body = self.statement()?;
            if !self.eat_keyword("while") {
                return self.expected("`while`");
            }
            condition = Some(self.parenthesized()?);
            is_condition_last = true;
            self.expect(";")?;
        } else if self.eat_keyword("for") {
            self.expect("(")?;
            if !self.eat(";") {
                let start = self.position();
                if let Some(declaration) = self.declaration()? {
                    if self.is_symbol(":") {
                        return start.unsupported("`for` over a collection");
                    }
                    initializers.push(declaration);
                } else {
                    initializers = self
                        .statement_expressions()?
                        .into_iter()
                        .map(|expression| Statement {
                            position: expression.position,
                            kind: StatementKind::Expression(expression),
                        })
                        .collect();
                }
                self.expect(";")?;
            }
            if !self.eat(";") {
                condition = Some(self.expression()?);
                self.expect(";")?;
            }
            if !self.is_symbol(")") {
                update = self.statement_expressions()?;
            }
            self.expect(")")?;
            body = self.statement()?;
        } else {
            return Ok(None);
        }
        Ok(Some(StatementKind::Loop(Box::new(Loop {
            labels,
            initializers,
            condition,
            is_condition_last,
            update,
            body,
        }))))
    }

    fn statement_expressions(&mut self) -> Result<Vec<Expression>> {
        let mut expressions = vec![self.statement_expression()?];
        while self.eat(",") {
            expressions.push(self.statement_expression()?);
        }
        Ok(expressions)
    }

    /// Parses an expression of a kind that may stand on its own.
    fn statement_expression(&mut self) -> Result<Expression> {
        let expression = self.expression()?;
        match expression.kind {
            ExpressionKind::Assign { .. }
            | ExpressionKind::Step { .. }
            | ExpressionKind::Call { .. } => Ok(expression),
            _ => expression.position.syntax("not a statement"),
        }
    }

    // Expressions

    /// Builds an expression, limiting the height of the tree. Repeated binary
    /// operators make trees high without nesting in the text.
    fn build(&mut self, position: Position, kind: ExpressionKind) -> Result<Expression> {
        let height = |expressions: &[&Expression]| {
            expressions
                .iter()
                .map(|expression| expression.depth)
                .max()
                .unwrap_or(0)
        };
        let depth = 1 + match &kind {
            ExpressionKind::Literal(_) | ExpressionKind::Name(_) | ExpressionKind::Step { .. } => 0,
            ExpressionKind::Call { arguments, .. } => height(&arguments.iter().collect::<Vec<_>>()),
            ExpressionKind::Unary(_, operand)
            | ExpressionKind::Cast(_, operand)
            | ExpressionKind::Assign { value: operand, .. } => operand.depth,
            ExpressionKind::Binary(_, lhs, rhs) => height(&[lhs, rhs]),
            // Includes all expressions in the statements of the cases.
            ExpressionKind::Switch(_) => self.tallest,
            ExpressionKind::Conditional(condition, then_value, else_value) => {
                height(&[condition, then_value, else_value])
            }
        };
        if depth > MAXIMUM_DEPTH {
            return position.unsupported("expressions with this many operators");
        }
        self.tallest = self.tallest.max(depth);
        Ok(Expression {
            position,
            kind,
            depth,
        })
    }

    fn expression(&mut self) -> Result<Expression> {
        self.nested(Self::assignment)
    }

    fn assignment(&mut self) -> Result<Expression> {
        let target = self.conditional()?;
        let op = match self.peek() {
            TokenKind::Symbol("=") => None,
            TokenKind::Symbol(symbol) => {
                let op = symbol
                    .strip_suffix('=')
                    .and_then(binary_operator)
                    .filter(|(_, precedence)| *precedence >= BITWISE_OR);
                match op {
                    // `<=` and the like also end with `=`.
                    Some((op, _)) if !matches!(*symbol, "<=" | ">=" | "==" | "!=") => Some(op),
                    _ => return Ok(target),
                }
            }
            _ => return Ok(target),
        };
        let position = self.position();
        let ExpressionKind::Name(name) = target.kind else {
            return target.position.syntax("only variables can be assigned");
        };
        self.bump();
        let value = Box::new(self.expression()?);
        // Point at the variable for plain errors about it, and at the operator
        // for division.
        let position = if op.is_some() {
            position
        } else {
            target.position
        };
        let kind = ExpressionKind::Assign {
            target: name,
            op,
            value,
        };
        self.build(position, kind)
    }

    fn conditional(&mut self) -> Result<Expression> {
        let condition = self.binary(0)?;
        let position = self.position();
        if !self.eat("?") {
            return Ok(condition);
        }
        let then_value = self.expression()?;
        self.expect(":")?;
        let else_value = self.nested(Self::conditional)?;
        let kind = ExpressionKind::Conditional(
            Box::new(condition),
            Box::new(then_value),
            Box::new(else_value),
        );
        self.build(position, kind)
    }

    /// Parses operators that bind at least as tightly as `minimum`.
    fn binary(&mut self, minimum: u8) -> Result<Expression> {
        let mut lhs = self.unary()?;
        loop {
            let position = self.position();
            let (op, precedence) = match self.peek() {
                TokenKind::Keyword("instanceof") => return position.unsupported("`instanceof`"),
                TokenKind::Symbol(symbol) => match binary_operator(symbol) {
                    Some(operator) => operator,
                    None => return Ok(lhs),
                },
                _ => return Ok(lhs),
            };
            if precedence < minimum {
                return Ok(lhs);
            }
            self.bump();
            let rhs = self.binary(precedence + 1)?;
            let kind = ExpressionKind::Binary(op, Box::new(lhs), Box::new(rhs));
            lhs = self.build(position, kind)?;
        }
    }

    fn unary(&mut self) -> Result<Expression> {
        self.nested(Self::unary_inner)
    }

    fn unary_inner(&mut self) -> Result<Expression> {
        let position = self.position();
        let op = match self.peek() {
            TokenKind::Symbol("+") => UnaryOp::Plus,
            TokenKind::Symbol("-") => {
                let minimum = match self.kind_at(1) {
                    TokenKind::MinimumInt => Literal::Int(i32::MIN),
                    TokenKind::MinimumLong => Literal::Long(i64::MIN),
                    _ => {
                        self.bump();
                        let operand = Box::new(self.unary()?);
                        let kind = ExpressionKind::Unary(UnaryOp::Minus, operand);
                        return self.build(position, kind);
                    }
                };
                self.bump();
                self.bump();
                return self.build(position, ExpressionKind::Literal(minimum));
            }
            TokenKind::Symbol("!") => UnaryOp::Not,
            TokenKind::Symbol("~") => UnaryOp::Complement,
            TokenKind::Symbol(symbol @ ("++" | "--")) => {
                let is_increment = *symbol == "++";
                self.bump();
                let target = self.unary()?;
                return self.step(target, is_increment, true);
            }
            TokenKind::Symbol("(") => {
                if let TokenKind::Keyword(word) = self.kind_at(1)
                    && let Some(ty) = JavaType::from_keyword(word)
                {
                    self.bump();
                    self.bump();
                    if self.is_symbol("[") {
                        return position.unsupported("arrays");
                    }
                    self.expect(")")?;
                    let operand = Box::new(self.unary()?);
                    return self.build(position, ExpressionKind::Cast(ty, operand));
                }
                return self.postfix();
            }
            _ => return self.postfix(),
        };
        self.bump();
        let operand = Box::new(self.unary()?);
        self.build(position, ExpressionKind::Unary(op, operand))
    }

    fn step(
        &mut self,
        target: Expression,
        is_increment: bool,
        is_prefix: bool,
    ) -> Result<Expression> {
        let ExpressionKind::Name(name) = target.kind else {
            return target.position.syntax("only variables can be assigned");
        };
        let kind = ExpressionKind::Step {
            target: name,
            is_increment,
            is_prefix,
        };
        self.build(target.position, kind)
    }

    fn postfix(&mut self) -> Result<Expression> {
        let mut expression = self.primary()?;
        loop {
            let position = self.position();
            if self.eat("++") {
                expression = self.step(expression, true, false)?;
            } else if self.eat("--") {
                expression = self.step(expression, false, false)?;
            } else if self.is_symbol("[") {
                return position.unsupported("arrays");
            } else if self.is_symbol(".") {
                return position.unsupported("members of values");
            } else if self.is_symbol("::") {
                return position.unsupported("method references");
            } else {
                return Ok(expression);
            }
        }
    }

    fn primary(&mut self) -> Result<Expression> {
        let position = self.position();
        match self.peek().clone() {
            TokenKind::Literal(literal) => {
                self.bump();
                self.build(position, ExpressionKind::Literal(literal))
            }
            TokenKind::MinimumInt | TokenKind::MinimumLong => {
                position.semantic("integer number too large")
            }
            TokenKind::Symbol("(") => {
                self.bump();
                if self.is_symbol(")") {
                    return position.unsupported("lambda expressions");
                }
                let expression = self.expression()?;
                self.expect(")")?;
                if self.is_symbol("->") && !self.is_in_label {
                    return position.unsupported("lambda expressions");
                }
                Ok(expression)
            }
            TokenKind::Identifier(_) => {
                let mut names = self.qualified_name()?;
                if self.is_symbol("->") && !self.is_in_label {
                    return position.unsupported("lambda expressions");
                }
                let kind = if self.eat("(") {
                    let name = names.pop().unwrap_or_default();
                    let mut arguments = Vec::new();
                    if !self.eat(")") {
                        loop {
                            arguments.push(self.expression()?);
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    ExpressionKind::Call {
                        qualifier: names,
                        name,
                        arguments,
                    }
                } else {
                    ExpressionKind::Name(names)
                };
                self.build(position, kind)
            }
            TokenKind::Keyword(word @ ("new" | "null" | "this" | "super")) => {
                position.unsupported(format!("`{word}`"))
            }
            TokenKind::Keyword("switch") => {
                self.bump();
                let outer = std::mem::replace(&mut self.tallest, 0);
                let switch = Box::new(self.switch(true)?);
                let expression = self.build(position, ExpressionKind::Switch(switch))?;
                self.tallest = outer.max(expression.depth);
                Ok(expression)
            }
            _ => self.expected("an expression"),
        }
    }
}

/// The precedence of `|`, the lowest among operators that combine with `=`.
const BITWISE_OR: u8 = 2;

/// Finds a binary operator and how tightly it binds.
fn binary_operator(symbol: &str) -> Option<(BinaryOp, u8)> {
    Some(match symbol {
        "||" => (BinaryOp::Or, 0),
        "&&" => (BinaryOp::And, 1),
        "|" => (BinaryOp::BitOr, BITWISE_OR),
        "^" => (BinaryOp::BitXor, 3),
        "&" => (BinaryOp::BitAnd, 4),
        "==" => (BinaryOp::Equal, 5),
        "!=" => (BinaryOp::NotEqual, 5),
        "<" => (BinaryOp::Less, 6),
        "<=" => (BinaryOp::LessEqual, 6),
        ">" => (BinaryOp::Greater, 6),
        ">=" => (BinaryOp::GreaterEqual, 6),
        "<<" => (BinaryOp::ShiftLeft, 7),
        ">>" => (BinaryOp::ShiftRight, 7),
        ">>>" => (BinaryOp::ShiftRightUnsigned, 7),
        "+" => (BinaryOp::Add, 8),
        "-" => (BinaryOp::Subtract, 8),
        "*" => (BinaryOp::Multiply, 9),
        "/" => (BinaryOp::Divide, 9),
        "%" => (BinaryOp::Remainder, 9),
        _ => return None,
    })
}
