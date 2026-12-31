//! Parses tokens into the syntax tree.

use crate::ast::{
    Access, BaseType, BinaryOp, Binding, Block, Case, Catch, Class, ClassForm, Constructor,
    Expression, ExpressionKind, Field, File, ForEach, Import, Lambda, LambdaBody, LambdaParameter,
    Literal, Loop, Method, MethodReference, Parameter, Pattern, Qualifier, Record, Statement,
    StatementKind, Switch, Try, TypeArgument, TypeName, TypeParameter, UnaryOp, Variable,
};
use crate::error::{JavaError, Position};
use std::collections::HashMap;

use crate::lexer::{self, Token, TokenKind};
use crate::types::JavaType;

type Result<T> = std::result::Result<T, JavaError>;

/// How deeply statements and expressions may nest. Every later stage recurses
/// over the tree, so this keeps them from exhausting the stack.
const MAXIMUM_DEPTH: usize = 200;

/// Annotations that need no declaration. They only inform `javac` and other tools, except for
/// `@Override`.
const KNOWN_ANNOTATIONS: &[&str] = &[
    "Deprecated",
    "Documented",
    "FunctionalInterface",
    "Inherited",
    "Native",
    "Override",
    "Repeatable",
    "Retention",
    "SafeVarargs",
    "SuppressWarnings",
    "Target",
];

/// Where a source file comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Program,
    /// A library that the program uses. Methods that cannot be parsed are left out.
    Dependency,
    /// The part of Java's library that NeonMulti provides, which may declare native methods.
    Library,
}

/// Parses a source file.
pub(crate) fn parse(tokens: Vec<Token>, origin: Origin) -> Result<File> {
    Parser::new(tokens, origin).source_file()
}

#[derive(Default)]
struct Modifiers {
    is_public: bool,
    is_protected: bool,
    is_private: bool,
    is_static: bool,
    is_final: bool,
    is_native: bool,
    is_abstract: bool,
    is_default: bool,
    is_synchronized: bool,
    is_volatile: bool,
    is_transient: bool,
    is_sealed: bool,
    /// Whether it has `non-sealed`.
    is_open: bool,
    /// Where `@Override` is, if it is there.
    override_position: Option<Position>,
}

impl Modifiers {
    fn access(&self) -> Access {
        match (self.is_public, self.is_protected, self.is_private) {
            (true, ..) => Access::Public,
            (_, true, _) => Access::Protected,
            (.., true) => Access::Private,
            _ => Access::Package,
        }
    }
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
    origin: Origin,
    /// The names of the package and of the classes around the next token.
    path: Vec<String>,
    /// For each class around the next token, what anonymous classes in it need to know.
    surroundings: Vec<Surroundings>,
    /// How many names the compiler has made up.
    name_count: usize,
    /// The classes within methods that are visible, with their unique names.
    local_classes: Vec<(String, String)>,
    annotations: Vec<(Position, Vec<String>)>,
    /// The type of the variable whose initial value starts at a token.
    expected_type: Option<(usize, TypeName)>,
}

/// The class around anonymous classes.
#[derive(Default)]
struct Surroundings {
    /// The anonymous classes so far.
    classes: Vec<Class>,
    /// How many classes within methods have each name.
    counts: HashMap<String, usize>,
    lambda_count: usize,
    /// How many classes within methods around this one are visible.
    first_local_class: usize,
    method: Option<usize>,
    is_static: bool,
}

impl Surroundings {
    /// The unique name of the next class within a method. As in Java, classes with different
    /// names are counted separately, and those without one just get a number.
    fn next_name(&mut self, simple_name: &str) -> String {
        let count = self.counts.entry(simple_name.to_owned()).or_default();
        *count += 1;
        format!("{count}{simple_name}")
    }
}

impl Parser {
    const fn new(tokens: Vec<Token>, origin: Origin) -> Self {
        Self {
            tokens,
            next: 0,
            depth: 0,
            tallest: 0,
            is_in_label: false,
            origin,
            path: Vec::new(),
            surroundings: Vec::new(),
            name_count: 0,
            local_classes: Vec::new(),
            annotations: Vec::new(),
            expected_type: None,
        }
    }

    /// Creates a parser for code that the compiler adds because of the declaration at
    /// `position`.
    fn generated(position: Position, text: &str) -> Result<Self> {
        let mut tokens = lexer::tokenize(text, position.file)?;
        for token in &mut tokens {
            token.position = position;
        }
        Ok(Self::new(tokens, Origin::Program))
    }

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

    /// Reads the name of a new variable. `_` stands for one that nothing can use.
    fn variable_name(&mut self) -> Result<String> {
        if self.eat_keyword("_") {
            return Ok(self.new_name());
        }
        self.identifier()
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

    fn source_file(&mut self) -> Result<File> {
        let mut package = Vec::new();
        if self.eat_keyword("package") {
            package = self.qualified_name()?;
            self.expect(";")?;
            self.path.clone_from(&package);
        }
        let mut imports = Vec::new();
        loop {
            let position = self.position();
            if self.eat_keyword("import") {
                let is_static = self.eat_keyword("static");
                let path = self.qualified_name()?;
                let is_for_all = self.eat(".");
                if is_for_all {
                    self.expect("*")?;
                }
                self.expect(";")?;
                if path.len() < 2 && (is_static || !is_for_all) {
                    return position.syntax("an import needs the name of a package or class");
                }
                imports.push(Import {
                    position,
                    path,
                    is_static,
                    is_for_all,
                });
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
        Ok(File {
            package,
            imports,
            classes,
            annotations: std::mem::take(&mut self.annotations),
            is_dependency: self.origin == Origin::Dependency,
            failure: None,
            trace_name: None,
        })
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
            let access = [
                modifiers.is_public,
                modifiers.is_protected,
                modifiers.is_private,
            ];
            let has_access = access.contains(&true);
            let flag = match self.peek() {
                TokenKind::Keyword("public" | "protected" | "private") if has_access => {
                    return position
                        .syntax("only one of `public`, `protected` and `private` is allowed");
                }
                TokenKind::Keyword("public") => &mut modifiers.is_public,
                TokenKind::Keyword("protected") => &mut modifiers.is_protected,
                TokenKind::Keyword("private") => &mut modifiers.is_private,
                TokenKind::Keyword("static") => &mut modifiers.is_static,
                TokenKind::Keyword("final") => &mut modifiers.is_final,
                TokenKind::Keyword("native") if self.origin == Origin::Library => {
                    &mut modifiers.is_native
                }
                TokenKind::Keyword("abstract") => &mut modifiers.is_abstract,
                TokenKind::Keyword("default") => &mut modifiers.is_default,
                // All calculations are exact in this sense since Java 17.
                TokenKind::Keyword("strictfp") => {
                    self.bump();
                    continue;
                }
                TokenKind::Keyword("synchronized") if !self.is_symbol_at(1, "(") => {
                    &mut modifiers.is_synchronized
                }
                // All threads see every change in order anyway.
                TokenKind::Keyword("volatile") => &mut modifiers.is_volatile,
                TokenKind::Keyword("transient") => &mut modifiers.is_transient,
                TokenKind::Keyword("native") => {
                    return position.unsupported("the modifier `native`");
                }
                TokenKind::Identifier(name) if name == "sealed" && self.is_modifier_before(1) => {
                    &mut modifiers.is_sealed
                }
                TokenKind::Identifier(name)
                    if name == "non"
                        && self.is_symbol_at(1, "-")
                        && matches!(self.kind_at(2), TokenKind::Identifier(name) if name == "sealed")
                        && self.is_modifier_before(3) =>
                {
                    self.bump();
                    self.bump();
                    &mut modifiers.is_open
                }
                TokenKind::Symbol("@") if !self.is_annotation_type(0) => {
                    self.annotation(&mut modifiers)?;
                    continue;
                }
                _ => return Ok(modifiers),
            };
            if *flag {
                return position.syntax("repeated modifier");
            }
            *flag = true;
            self.bump();
        }
    }

    /// Whether a class or another modifier follows, so that `sealed` in front of it is not a name.
    fn is_modifier_before(&self, offset: usize) -> bool {
        matches!(
            self.kind_at(offset),
            TokenKind::Keyword(
                "class"
                    | "interface"
                    | "abstract"
                    | "final"
                    | "public"
                    | "protected"
                    | "private"
                    | "static"
                    | "strictfp"
            )
        )
    }

    /// Whether `@interface` starts at an offset.
    fn is_annotation_type(&self, offset: usize) -> bool {
        self.is_symbol_at(offset, "@")
            && matches!(self.kind_at(offset + 1), TokenKind::Keyword("interface"))
    }

    /// The offset after an annotation that starts at another one.
    fn annotation_end(&self, mut offset: usize) -> usize {
        offset += 2;
        while self.is_symbol_at(offset, ".") {
            offset += 2;
        }
        if self.is_symbol_at(offset, "(") {
            let mut depth = 0_usize;
            while *self.kind_at(offset) != TokenKind::End {
                if self.is_symbol_at(offset, "(") {
                    depth += 1;
                } else if self.is_symbol_at(offset, ")") {
                    depth -= 1;
                }
                offset += 1;
                if depth == 0 {
                    break;
                }
            }
        }
        offset
    }

    /// Reads the modifiers of a variable, and returns whether it is final.
    fn variable_modifiers(&mut self) -> Result<bool> {
        self.annotations()?;
        let is_final = self.eat_keyword("final");
        self.annotations()?;
        Ok(is_final)
    }

    /// Reads annotations where `@Override` cannot be.
    fn annotations(&mut self) -> Result<()> {
        while self.is_symbol("@") && !self.is_annotation_type(0) {
            self.annotation(&mut Modifiers::default())?;
        }
        Ok(())
    }

    /// Reads an annotation. Except for `@Override`, they have no effect.
    fn annotation(&mut self, modifiers: &mut Modifiers) -> Result<()> {
        let position = self.position();
        self.bump();
        let mut name = self.qualified_name()?;
        if let ["java", "lang", rest @ ..] =
            &name.iter().map(|name| &**name).collect::<Vec<_>>()[..]
            && let Some(last) = rest.last()
        {
            name = vec![(*last).to_owned()];
        }
        if name == ["Override"] {
            modifiers.override_position = Some(position);
        }
        if name.len() > 1 || !KNOWN_ANNOTATIONS.contains(&&*name[0]) {
            self.annotations.push((position, name));
        }
        if self.eat("(") {
            let mut depth = 1;
            while depth > 0 {
                match self.peek() {
                    TokenKind::Symbol("(") => depth += 1,
                    TokenKind::Symbol(")") => depth -= 1,
                    TokenKind::End => return self.expected("`)`"),
                    _ => {}
                }
                self.bump();
            }
        }
        Ok(())
    }

    fn class(&mut self) -> Result<Class> {
        let position = self.position();
        let modifiers = self.modifiers()?;
        if modifiers.is_synchronized || modifiers.is_volatile || modifiers.is_transient {
            return position.syntax("this modifier is only for fields or methods");
        }
        if modifiers.is_private || modifiers.is_protected || modifiers.is_static {
            return position.syntax("this modifier is only for classes within others");
        }
        self.class_after_modifiers(&modifiers)
    }

    fn class_after_modifiers(&mut self, modifiers: &Modifiers) -> Result<Class> {
        let position = self.position();
        let is_record = self.is_record();
        let is_enum = !is_record && self.eat_keyword("enum");
        let is_annotation = self.eat("@");
        let is_interface = self.eat_keyword("interface");
        if is_record {
            self.bump();
        } else if !is_enum && !is_interface && !self.eat_keyword("class") {
            return self.expected("a class");
        }
        if (is_enum && modifiers.is_final) || ((is_enum || is_record) && modifiers.is_abstract) {
            return position.syntax("enums and records cannot have this modifier");
        }
        if (modifiers.is_sealed || modifiers.is_open)
            && (is_enum || is_record || is_annotation || modifiers.is_final)
            || (modifiers.is_sealed && modifiers.is_open)
        {
            return position.syntax("`sealed` and `non-sealed` are not allowed here");
        }
        let position = self.position();
        let name = self.identifier()?;
        let type_parameters = self.type_parameters()?;
        if is_enum && !type_parameters.is_empty() {
            return position.syntax("an enum cannot have type parameters");
        }
        let form = if is_enum {
            ClassForm::Enum
        } else if is_record {
            ClassForm::Record(Box::new(self.record_header(modifiers.access())?))
        } else {
            ClassForm::Plain
        };
        let is_plain = !is_enum && !is_record;
        let mut superclass = None;
        let mut interfaces = Vec::new();
        if is_plain && !is_interface && self.eat_keyword("extends") {
            superclass = Some(self.base_type()?);
        }
        if self.eat_keyword(if is_interface {
            "extends"
        } else {
            "implements"
        }) {
            interfaces.push(self.base_type()?);
            while self.eat(",") {
                interfaces.push(self.base_type()?);
            }
        }
        let mut permits = Vec::new();
        if modifiers.is_sealed
            && matches!(self.peek(), TokenKind::Identifier(name) if name == "permits")
        {
            self.bump();
            permits.push(self.base_type()?);
            while self.eat(",") {
                permits.push(self.base_type()?);
            }
        }
        self.expect("{")?;
        if is_annotation {
            // Nothing can ask for the members, which only exist for tools and reflection.
            self.skip_block()?;
        }
        let mut class = Class {
            simple_name: name.clone(),
            name,
            is_inner: false,
            environment: String::new(),
            position,
            form,
            access: modifiers.access(),
            type_parameters,
            is_interface,
            is_abstract: modifiers.is_abstract || is_interface,
            is_final: modifiers.is_final || is_record,
            is_sealed: modifiers.is_sealed,
            is_open: modifiers.is_open,
            permits,
            superclass,
            interfaces,
            fields: Vec::new(),
            static_blocks: Vec::new(),
            instance_blocks: Vec::new(),
            constructors: Vec::new(),
            methods: Vec::new(),
            nested: Vec::new(),
        };
        self.path.push(class.name.clone());
        self.enter_class();
        if is_enum {
            self.enum_constants(&mut class)?;
        }
        if let Some(record) = class.record() {
            let field = |component: &Parameter| Field {
                name: component.name.clone(),
                position: component.position,
                access: Access::Private,
                is_final: true,
                is_static: false,
                ty: component.ty.clone(),
                value: None,
            };
            class.fields = record.components.iter().map(field).collect();
        }
        if !is_annotation {
            self.members(&mut class)?;
        }
        if is_record {
            add_record_methods(&mut class)?;
        }
        self.path.pop();
        let surroundings = self.surroundings.pop().unwrap_or_default();
        class.nested.extend(surroundings.classes);
        Ok(class)
    }

    /// Skips everything up to the brace that closes a block, after the one that opens it.
    fn skip_block(&mut self) -> Result<()> {
        let mut depth = 1;
        while depth > 0 {
            match self.peek() {
                TokenKind::Symbol("{") => depth += 1,
                TokenKind::Symbol("}") => depth -= 1,
                TokenKind::End => return self.expected("`}`"),
                _ => {}
            }
            self.bump();
        }
        Ok(())
    }

    /// Reads the body of a method or constructor. In a dependency, one that cannot be parsed is
    /// skipped, and only matters if the program uses it.
    fn body(&mut self) -> Result<(Vec<Statement>, Option<JavaError>)> {
        let state = (self.next, self.depth, self.tallest, self.is_in_label);
        let (path, local_classes) = (self.path.len(), self.local_classes.len());
        let surroundings = self.surroundings.len();
        let classes = self.surroundings.last().map_or(0, |own| own.classes.len());
        match self.block() {
            Err(problem) if self.origin == Origin::Dependency => {
                (self.next, self.depth, self.tallest, self.is_in_label) = state;
                self.path.truncate(path);
                self.local_classes.truncate(local_classes);
                self.surroundings.truncate(surroundings);
                if let Some(own) = self.surroundings.last_mut() {
                    own.classes.truncate(classes);
                }
                self.expect("{")?;
                self.skip_block()?;
                Ok((Vec::new(), Some(problem)))
            }
            result => Ok((result?, None)),
        }
    }

    /// Reads members up to the closing brace.
    fn members(&mut self, class: &mut Class) -> Result<()> {
        while !self.eat("}") {
            if !self.eat(";") {
                self.member(class)?;
            }
        }
        Ok(())
    }

    /// Whether a record is declared here. `record` can also be a name.
    fn is_record(&self) -> bool {
        matches!(self.peek(), TokenKind::Identifier(name) if name == "record")
            && matches!(self.kind_at(1), TokenKind::Identifier(_))
            && (self.is_symbol_at(2, "(") || self.is_symbol_at(2, "<"))
    }

    /// Reads the components of a record.
    fn record_header(&mut self, access: Access) -> Result<Record> {
        let position = self.position();
        self.expect("(")?;
        let components = self.parameter_list()?;
        for component in &components {
            if component.is_final {
                return component
                    .position
                    .syntax("the components of a record cannot have modifiers");
            }
            if matches!(
                &*component.name,
                "clone"
                    | "finalize"
                    | "getClass"
                    | "hashCode"
                    | "notify"
                    | "notifyAll"
                    | "toString"
                    | "wait"
            ) {
                return component.position.semantic(format!(
                    "a component of a record cannot have the name `{}`",
                    component.name
                ));
            }
        }
        let constructor = Constructor {
            position,
            access,
            parameters: components.clone(),
            throws: Vec::new(),
            body: component_assignments(position, &components)?,
            problem: None,
        };
        Ok(Record {
            components,
            constructor,
        })
    }

    /// Reads the constants of an enum and adds what every enum has.
    fn enum_constants(&mut self, class: &mut Class) -> Result<()> {
        let own_type = TypeName {
            position: class.position,
            base: BaseType::Class(vec![class.name.clone()]),
            arguments: None,
            outer: None,
            dimensions: 0,
        };
        if let Some(surroundings) = self.surroundings.last_mut() {
            surroundings.is_static = true;
        }
        let mut ordinal = 0;
        while !self.is_symbol(";") && !self.is_symbol("}") {
            self.annotations()?;
            let position = self.position();
            let name = self.identifier()?;
            let arguments = if self.eat("(") {
                self.arguments()?
            } else {
                Vec::new()
            };
            let body = if self.eat("{") {
                Some(self.constant_body(class, position)?)
            } else {
                None
            };
            let kind = ExpressionKind::EnumConstant {
                name: name.clone(),
                ordinal,
                arguments,
                body,
            };
            class.fields.push(Field {
                name,
                position,
                access: Access::Public,
                is_final: true,
                is_static: true,
                ty: own_type.clone(),
                value: Some(self.build(position, kind)?),
            });
            ordinal += 1;
            if !self.eat(",") {
                break;
            }
        }
        if !self.eat(";") && !self.is_symbol("}") {
            return self.expected("`,`, `;` or `}`");
        }
        // Without other objects, an enum may leave methods to its constants.
        class.is_abstract = !class.nested.is_empty() && class.nested.len() == class.fields.len();
        class.is_final = class.nested.is_empty();

        let names: Vec<&str> = class.fields.iter().map(|field| &*field.name).collect();
        let text = format!(
            "private static final {name}[] $VALUES = {{{names}}};
             public static {name}[] values() {{
                 {name}[] $copy = new {name}[$VALUES.length];
                 for (int $i = 0; $i < $copy.length; $i++) $copy[$i] = $VALUES[$i];
                 return $copy;
             }}
             public static {name} valueOf(String $name) {{
                 for ({name} $value : $VALUES) if ($value.name().equals($name)) return $value;
                 $missing($name, \"{path}\");
                 return null;
             }}",
            name = class.name,
            names = names.join(", "),
            path = self.path.join("."),
        );
        add_members(class, &text)
    }

    /// Reads the body of an enum constant after the opening brace. Returns the name of
    /// the class for it, which is a number as in Java, so that programs cannot use it.
    fn constant_body(&mut self, class: &mut Class, position: Position) -> Result<String> {
        let body = self.class_body(position, ClassForm::ConstantBody, None)?;
        let name = body.name.clone();
        class.nested.push(body);
        Ok(name)
    }

    /// Reads the body of a class without a name after the opening brace.
    fn class_body(
        &mut self,
        position: Position,
        form: ClassForm,
        superclass: Option<TypeName>,
    ) -> Result<Class> {
        let name = self
            .surroundings
            .last_mut()
            .map(|surroundings| surroundings.next_name(""))
            .unwrap_or_default();
        let is_inner = matches!(
            form,
            ClassForm::Anonymous {
                is_static: false,
                ..
            }
        );
        let mut body = Class {
            simple_name: String::new(),
            environment: String::new(),
            is_inner,
            name: name.clone(),
            position,
            form,
            access: Access::Package,
            type_parameters: Vec::new(),
            is_interface: false,
            is_abstract: false,
            is_final: true,
            is_sealed: false,
            is_open: false,
            permits: Vec::new(),
            superclass,
            interfaces: Vec::new(),
            fields: Vec::new(),
            static_blocks: Vec::new(),
            instance_blocks: Vec::new(),
            constructors: Vec::new(),
            methods: Vec::new(),
            nested: Vec::new(),
        };
        self.path.push(name);
        self.enter_class();
        self.nested(|parser| parser.members(&mut body))?;
        self.path.pop();
        let surroundings = self.surroundings.pop().unwrap_or_default();
        body.nested.extend(surroundings.classes);
        Ok(body)
    }

    fn member(&mut self, class: &mut Class) -> Result<()> {
        let mut modifiers = self.modifiers()?;
        if let Some(surroundings) = self.surroundings.last_mut() {
            surroundings.is_static = modifiers.is_static;
            surroundings.method = None;
        }
        let position = self.position();
        let start = self.position();
        let is_for_fields = modifiers.is_volatile || modifiers.is_transient;
        let type_parameters = self.type_parameters()?;
        let is_record = self.is_record();
        // Everything that is handled here is neither a field nor a method.
        let is_constructor = matches!(self.peek(), TokenKind::Identifier(name) if *name == class.name)
            && (self.is_symbol_at(1, "(") || self.is_symbol_at(1, "{"));
        let is_other = is_record
            || is_constructor
            || matches!(
                self.peek(),
                TokenKind::Keyword("class" | "interface" | "enum") | TokenKind::Symbol("{" | "@")
            );
        if is_other && (is_for_fields || modifiers.is_synchronized) {
            return position.syntax("this modifier is only for fields or methods");
        }
        match self.peek() {
            TokenKind::Identifier(name)
                if !type_parameters.is_empty()
                    && *name == class.name
                    && self.is_symbol_at(1, "(") =>
            {
                return start.unsupported("generic constructors");
            }
            _ if is_record
                || matches!(
                    self.peek(),
                    TokenKind::Keyword("class" | "interface" | "enum") | TokenKind::Symbol("@")
                ) =>
            {
                let mut nested = self.nested(|parser| parser.class_after_modifiers(&modifiers))?;
                if class.is_interface {
                    nested.access = Access::Public;
                    if let ClassForm::Record(record) = &mut nested.form {
                        record.constructor.access = Access::Public;
                    }
                }
                nested.is_inner = matches!(nested.form, ClassForm::Plain)
                    && !(nested.is_interface || modifiers.is_static || class.is_interface);
                class.nested.push(nested);
                return Ok(());
            }
            TokenKind::Symbol("{") => {
                if class.is_interface || class.record().is_some() && !modifiers.is_static {
                    return position.syntax("initializer blocks are not allowed here");
                }
                if modifiers.access() != Access::Package
                    || modifiers.is_final
                    || modifiers.is_abstract
                {
                    return position.syntax("an initializer block cannot have this modifier");
                }
                let field_count = class.fields.len();
                let block = Block {
                    position,
                    field_count,
                    body: self.block()?,
                };
                if modifiers.is_static {
                    class.static_blocks.push(block);
                } else {
                    class.instance_blocks.push(block);
                }
                return Ok(());
            }
            TokenKind::Identifier(name)
                if *name == class.name && class.record().is_some() && self.is_symbol_at(1, "{") =>
            {
                self.bump();
                let (mut body, problem) = self.body()?;
                if let Some(record) = class.record() {
                    let parameters = record.components.clone();
                    body.extend(component_assignments(position, &parameters)?);
                    class.constructors.push(Constructor {
                        position,
                        access: modifiers.access(),
                        parameters,
                        throws: Vec::new(),
                        body,
                        problem,
                    });
                }
                return Ok(());
            }
            TokenKind::Identifier(name) if self.is_symbol_at(1, "(") => {
                if *name != class.name || class.is_interface {
                    return position.syntax("a method needs a result type");
                }
                if modifiers.is_static || modifiers.is_final {
                    return position.syntax("a constructor cannot have this modifier");
                }
                if class.is_enum() && (modifiers.is_public || modifiers.is_protected) {
                    return position.syntax("the constructors of an enum are private");
                }
                self.bump();
                self.bump();
                let (parameters, throws) = self.parameters()?;
                let (body, problem) = self.body()?;
                class.constructors.push(Constructor {
                    position,
                    access: if class.is_enum() {
                        Access::Private
                    } else {
                        modifiers.access()
                    },
                    parameters,
                    throws,
                    body,
                    problem,
                });
                return Ok(());
            }
            _ => {}
        }
        let result = if self.eat_keyword("void") {
            None
        } else {
            Some(self.ty()?)
        };
        let position = self.position();
        let name = self.identifier()?;
        if !self.eat("(") {
            if !type_parameters.is_empty() {
                return self.expected("`(`");
            }
            let Some(ty) = result else {
                return self.expected("`(`");
            };
            if class.is_interface {
                modifiers.is_public = true;
                modifiers.is_static = true;
                modifiers.is_final = true;
                if let Some(surroundings) = self.surroundings.last_mut() {
                    surroundings.is_static = true;
                }
            }
            if class.record().is_some() && !modifiers.is_static {
                return position.syntax("fields of a record besides its components must be static");
            }
            if modifiers.is_synchronized || modifiers.is_volatile && modifiers.is_final {
                return position.syntax("a field cannot have these modifiers");
            }
            return self.fields(&modifiers, &ty, position, name, &mut class.fields);
        }
        let (parameters, throws) = self.parameters()?;
        if class.is_interface {
            modifiers.is_public = !modifiers.is_private;
            let has_body = modifiers.is_default || modifiers.is_static || modifiers.is_private;
            modifiers.is_abstract = !has_body;
        }
        if is_for_fields || modifiers.is_synchronized && class.is_interface {
            return position.syntax("a method cannot have this modifier");
        }
        if modifiers.is_abstract
            && (modifiers.is_static
                || modifiers.is_private
                || modifiers.is_final
                || modifiers.is_synchronized)
        {
            return position.syntax("an abstract method cannot have these modifiers");
        }
        if let Some(surroundings) = self.surroundings.last_mut() {
            surroundings.method = Some(class.methods.len());
        }
        let mut problem = None;
        let body = if modifiers.is_native || modifiers.is_abstract {
            self.expect(";")?;
            None
        } else {
            let mut body;
            (body, problem) = self.body()?;
            if modifiers.is_synchronized {
                let kind = if modifiers.is_static {
                    ExpressionKind::ClassLiteral(None)
                } else {
                    ExpressionKind::This
                };
                let lock = self.build(position, kind)?;
                body = vec![self.synchronized(position, lock, body)?];
            }
            Some(body)
        };
        class.methods.push(Method {
            name,
            position,
            access: modifiers.access(),
            is_static: modifiers.is_static,
            is_abstract: modifiers.is_abstract,
            is_final: modifiers.is_final,
            override_position: modifiers.override_position,
            type_parameters,
            parameters,
            result,
            throws,
            body,
            problem,
        });
        Ok(())
    }

    /// Reads parameters and a `throws` clause after the opening parenthesis.
    fn parameters(&mut self) -> Result<(Vec<Parameter>, Vec<TypeName>)> {
        let parameters = self.parameter_list()?;
        let mut throws = Vec::new();
        if self.eat_keyword("throws") {
            throws.push(self.base_type()?);
            while self.eat(",") {
                throws.push(self.base_type()?);
            }
        }
        Ok((parameters, throws))
    }

    /// Reads parameters after the opening parenthesis.
    fn parameter_list(&mut self) -> Result<Vec<Parameter>> {
        let mut parameters = Vec::new();
        if !self.eat(")") {
            loop {
                let parameter = self.parameter()?;
                let (position, is_variable) = (parameter.position, parameter.is_variable);
                parameters.push(parameter);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
                if is_variable {
                    return position.syntax("only the last parameter can have `...`");
                }
            }
        }
        Ok(parameters)
    }

    /// Parses the rest of a field declaration after the first name.
    fn fields(
        &mut self,
        modifiers: &Modifiers,
        ty: &TypeName,
        mut position: Position,
        mut name: String,
        fields: &mut Vec<Field>,
    ) -> Result<()> {
        loop {
            let mut field_type = ty.clone();
            self.brackets(&mut field_type);
            let value = if self.eat("=") {
                self.expect_type(Some(&field_type));
                Some(self.initial_value()?)
            } else {
                None
            };
            fields.push(Field {
                name,
                position,
                access: modifiers.access(),
                is_final: modifiers.is_final,
                is_static: modifiers.is_static,
                ty: field_type,
                value,
            });
            if !self.eat(",") {
                return self.expect(";");
            }
            position = self.position();
            name = self.identifier()?;
        }
    }

    fn parameter(&mut self) -> Result<Parameter> {
        let is_final = self.variable_modifiers()?;
        let mut ty = self.ty()?;
        self.annotations()?;
        let is_variable = self.eat("...");
        ty.dimensions += usize::from(is_variable);
        let position = self.position();
        let name = self.identifier()?;
        if !is_variable {
            self.brackets(&mut ty);
        }
        Ok(Parameter {
            name,
            position,
            is_final,
            ty,
            is_variable,
        })
    }

    /// Reads a type.
    fn ty(&mut self) -> Result<TypeName> {
        let mut ty = self.base_type()?;
        self.brackets(&mut ty);
        Ok(ty)
    }

    /// Reads a type without `[]`.
    fn base_type(&mut self) -> Result<TypeName> {
        self.annotations()?;
        let position = self.position();
        let base = match self.peek() {
            TokenKind::Identifier(name) if name == "String" => {
                self.bump();
                BaseType::Basic(JavaType::String)
            }
            TokenKind::Identifier(_) => {
                let path = self.qualified_name()?;
                BaseType::Class(self.with_unique_name(path))
            }
            _ => match self.primitive_type() {
                Some(ty) => BaseType::Basic(ty),
                None => return self.expected("a type"),
            },
        };
        let mut arguments = self.optional_arguments()?;
        let mut outer = None;
        let mut base = base;
        if arguments.is_some()
            && self.is_symbol(".")
            && matches!(self.kind_at(1), TokenKind::Identifier(_))
            && let BaseType::Class(path) = &mut base
        {
            self.bump();
            outer = Some(Box::new(TypeName {
                position,
                base: BaseType::Class(path.clone()),
                arguments,
                outer: None,
                dimensions: 0,
            }));
            path.push(self.identifier()?);
            arguments = self.optional_arguments()?;
            if self.is_symbol(".") {
                return position.unsupported("types this deep in generic classes");
            }
        }
        Ok(TypeName {
            position,
            base,
            arguments,
            outer,
            dimensions: 0,
        })
    }

    fn optional_arguments(&mut self) -> Result<Option<Vec<TypeArgument>>> {
        if self.is_symbol("<") {
            self.nested(Self::type_arguments).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Reads the type variables that a class or method declares, if there are any.
    fn type_parameters(&mut self) -> Result<Vec<TypeParameter>> {
        let mut parameters = Vec::new();
        if !self.eat("<") {
            return Ok(parameters);
        }
        loop {
            self.annotations()?;
            let position = self.position();
            let name = self.identifier()?;
            if self.local_classes.iter().any(|(other, _)| *other == name) {
                return position.unsupported("hiding the name of a class within a method");
            }
            let mut bounds = Vec::new();
            if self.eat_keyword("extends") {
                bounds.push(self.base_type()?);
                while self.eat("&") {
                    bounds.push(self.base_type()?);
                }
            }
            parameters.push(TypeParameter {
                name,
                position,
                bounds,
            });
            if !self.eat(",") {
                self.close_arguments()?;
                return Ok(parameters);
            }
        }
    }

    /// Reads type arguments with the angle brackets around them.
    fn type_arguments(&mut self) -> Result<Vec<TypeArgument>> {
        self.expect("<")?;
        let mut arguments = Vec::new();
        if self.eat(">") {
            return Ok(arguments);
        }
        loop {
            arguments.push(if !self.eat("?") {
                TypeArgument::Type(self.ty()?)
            } else if self.eat_keyword("extends") {
                TypeArgument::Extends(self.ty()?)
            } else if self.eat_keyword("super") {
                TypeArgument::Super(self.ty()?)
            } else {
                TypeArgument::Any
            });
            if !self.eat(",") {
                self.close_arguments()?;
                return Ok(arguments);
            }
        }
    }

    /// Reads `>`, which can be the first part of an operator such as `>>`.
    fn close_arguments(&mut self) -> Result<()> {
        let rest = match self.peek() {
            TokenKind::Symbol(">>") => ">",
            TokenKind::Symbol(">>>") => ">>",
            TokenKind::Symbol(">=") => "=",
            TokenKind::Symbol(">>=") => ">=",
            _ => return self.expect(">"),
        };
        self.tokens[self.next].kind = TokenKind::Symbol(rest);
        Ok(())
    }

    /// Finds the end of what could be type arguments at an offset. Without any, that is the
    /// offset itself.
    fn after_type_arguments(&self, start: usize) -> Option<usize> {
        let mut offset = start;
        let mut depth = 0_usize;
        loop {
            match self.kind_at(offset) {
                TokenKind::Symbol("<") => depth += 1,
                _ if depth == 0 => return Some(offset),
                TokenKind::Symbol(symbol @ (">" | ">>" | ">>>")) => {
                    depth = depth.checked_sub(symbol.len())?;
                }
                TokenKind::Identifier(_)
                | TokenKind::Symbol("." | "," | "?" | "[" | "]")
                | TokenKind::Keyword("extends" | "super") => {}
                TokenKind::Keyword(word) if JavaType::from_keyword(word).is_some() => {}
                TokenKind::Symbol("@") => {
                    offset = self.annotation_end(offset);
                    continue;
                }
                _ => return None,
            }
            offset += 1;
            if depth == 0 {
                return Some(offset);
            }
        }
    }

    /// Like `after_type_arguments`, but includes the name of an inner class after them.
    fn after_inner_type(&self, start: usize) -> Option<usize> {
        let end = self.after_type_arguments(start)?;
        let is_inner = end > start
            && self.is_symbol_at(end, ".")
            && matches!(self.kind_at(end + 1), TokenKind::Identifier(_));
        if is_inner {
            self.after_type_arguments(end + 2)
        } else {
            Some(end)
        }
    }

    /// Reads any number of `[]` after a type or name.
    fn brackets(&mut self, ty: &mut TypeName) {
        while self.is_symbol("[") && self.is_symbol_at(1, "]") {
            ty.dimensions += 1;
            self.bump();
            self.bump();
        }
    }

    /// Whether a supported type in parentheses follows, which makes a cast.
    fn is_cast(&self) -> bool {
        let is_primitive = |offset| {
            matches!(self.kind_at(offset), TokenKind::Keyword(word)
                if JavaType::from_keyword(word).is_some())
        };
        if is_primitive(1) {
            return true;
        }
        let mut offset = 1;
        loop {
            if !matches!(self.kind_at(offset), TokenKind::Identifier(_)) {
                return false;
            }
            offset += 1;
            if !self.is_symbol_at(offset, ".") {
                break;
            }
            offset += 1;
        }
        let Some(mut offset) = self.after_inner_type(offset) else {
            return false;
        };
        while self.is_symbol_at(offset, "[") && self.is_symbol_at(offset + 1, "]") {
            offset += 2;
        }
        // Otherwise it is an expression in parentheses, perhaps before an operator.
        self.is_symbol_at(offset, ")")
            && match self.kind_at(offset + 1) {
                TokenKind::Identifier(_) | TokenKind::Literal(_) => true,
                TokenKind::Keyword(word) => matches!(*word, "this" | "new" | "switch" | "super"),
                TokenKind::Symbol(symbol) => matches!(*symbol, "(" | "!" | "~"),
                _ => false,
            }
    }

    /// Reads the elements of an array between braces.
    fn elements(&mut self, ty: Option<TypeName>) -> Result<Expression> {
        let position = self.position();
        self.expect("{")?;
        let mut elements = Vec::new();
        while !self.eat("}") {
            elements.push(self.initial_value()?);
            if !self.eat(",") {
                self.expect("}")?;
                break;
            }
        }
        self.build(position, ExpressionKind::Elements(ty, elements))
    }

    /// Reads the initial value of a variable or element.
    fn initial_value(&mut self) -> Result<Expression> {
        if self.is_symbol("{") {
            self.nested(|parser| parser.elements(None))
        } else {
            self.expression()
        }
    }

    /// Remembers the type of the variable whose initial value comes next.
    fn expect_type(&mut self, ty: Option<&TypeName>) {
        self.expected_type = ty.map(|ty| (self.next, ty.clone()));
    }

    /// The type arguments that `<>` stands for in an anonymous class: those of the variable that
    /// it is the value of, if that has the same class. Other cases need inference.
    fn diamond(&self, start: usize, ty: &TypeName) -> Option<Vec<TypeArgument>> {
        let (index, expected) = self.expected_type.as_ref()?;
        let (BaseType::Class(own), BaseType::Class(other)) = (&ty.base, &expected.base) else {
            return None;
        };
        let arguments = expected.arguments.as_ref()?;
        let is_exact = |argument: &TypeArgument| matches!(argument, TypeArgument::Type(_));
        let is_same = *index == start && own == other && expected.dimensions == 0;
        (is_same && arguments.iter().all(is_exact)).then(|| arguments.clone())
    }

    /// Parses the creation of an object or array after `new`.
    fn creation(&mut self, position: Position) -> Result<Expression> {
        let start = self.next.saturating_sub(1);
        let mut ty = self.base_type()?;
        let diamond = if ty.arguments.as_ref().is_some_and(Vec::is_empty) {
            self.diamond(start, &ty)
        } else {
            None
        };
        if self.eat("(") {
            let arguments = self.arguments()?;
            if self.eat("{") {
                if diamond.is_some() {
                    ty.arguments = diamond;
                }
                let (method, is_static) = self
                    .surroundings
                    .last()
                    .map_or((None, true), |outer| (outer.method, outer.is_static));
                let form = ClassForm::Anonymous { method, is_static };
                let outer = std::mem::replace(&mut self.is_in_label, false);
                let class = self.class_body(position, form, Some(ty.clone()))?;
                self.is_in_label = outer;
                let name = class.name.clone();
                if let Some(surroundings) = self.surroundings.last_mut() {
                    surroundings.classes.push(class);
                }
                let kind = ExpressionKind::NewAnonymous {
                    ty,
                    arguments,
                    class: name,
                };
                return self.build(position, kind);
            }
            return self.build(position, ExpressionKind::New(ty, arguments));
        }
        if !self.is_symbol("[") {
            return self.expected("`(` or `[`");
        }
        if self.is_symbol_at(1, "]") {
            self.brackets(&mut ty);
            return self.elements(Some(ty));
        }
        let mut lengths = Vec::new();
        while self.is_symbol("[") && !self.is_symbol_at(1, "]") {
            self.bump();
            lengths.push(self.expression()?);
            self.expect("]")?;
        }
        ty.dimensions = lengths.len();
        self.brackets(&mut ty);
        self.build(position, ExpressionKind::NewArray(ty, lengths))
    }

    // Statements

    fn block(&mut self) -> Result<Vec<Statement>> {
        self.expect("{")?;
        let outer = self.local_classes.len();
        let mut statements = Vec::new();
        while !self.eat("}") {
            if *self.peek() == TokenKind::End {
                return self.expected("`}`");
            }
            statements.push(self.block_statement()?);
        }
        self.local_classes.truncate(outer);
        Ok(statements)
    }

    /// Parses the rest of `outer.new Inner(...)`, from the dot. This is a function of its own to
    /// keep the stack small for nested expressions.
    fn qualified_new(&mut self, position: Position, outer: Expression) -> Result<Expression> {
        self.expect(".")?;
        self.bump();
        let ty = self.base_type()?;
        self.expect("(")?;
        let arguments = self.arguments()?;
        if self.is_symbol("{") {
            return position.unsupported("anonymous classes that belong to another object");
        }
        let kind = ExpressionKind::QualifiedNew {
            outer: Box::new(outer),
            ty,
            arguments,
        };
        self.build(position, kind)
    }

    /// Parses the names that an expression begins with.
    fn names(&mut self) -> Result<Vec<String>> {
        let names = self.qualified_name()?;
        if names.len() == 1 && self.is_symbol("(") {
            return Ok(names);
        }
        Ok(self.with_unique_name(names))
    }

    /// Replaces the name of a class within a method by its unique name. That begins with a
    /// digit, which `MethodChecker` ignores where the name turns out to be a variable.
    fn with_unique_name(&self, mut path: Vec<String>) -> Vec<String> {
        let mut classes = self.local_classes.iter().rev();
        if let Some(first) = path.first_mut()
            && let Some((_, unique)) = classes.find(|(name, _)| name == first)
        {
            first.clone_from(unique);
        }
        path
    }

    /// Finds the name of a class that is declared here, within a method.
    fn local_class_name(&self) -> Option<String> {
        let mut offset = 0;
        loop {
            match self.kind_at(offset) {
                TokenKind::Keyword("final" | "abstract" | "static" | "strictfp") => offset += 1,
                TokenKind::Symbol("@") => offset = self.annotation_end(offset),
                _ => break,
            }
        }
        let is_record = matches!(self.kind_at(offset), TokenKind::Identifier(name) if name == "record")
            && (self.is_symbol_at(offset + 2, "(") || self.is_symbol_at(offset + 2, "<"));
        let is_class = matches!(
            self.kind_at(offset),
            TokenKind::Keyword("class" | "interface" | "enum")
        );
        match self.kind_at(offset + 1) {
            TokenKind::Identifier(name) if is_record || is_class => Some(name.clone()),
            _ => None,
        }
    }

    fn enter_class(&mut self) {
        self.surroundings.push(Surroundings {
            first_local_class: self.local_classes.len(),
            ..Surroundings::default()
        });
    }

    /// Checks that a name is not that of a class within a method that is visible here. In a class
    /// there it could hide the other one, but unique names do not tell them apart.
    fn check_not_local_class(&self, position: Position, name: &str) -> Result<()> {
        let is_same = |(other, _): &(String, String)| other == name;
        let first = self
            .surroundings
            .last()
            .map_or(0, |class| class.first_local_class);
        match self.local_classes.iter().rposition(is_same) {
            Some(index) if index >= first => {
                position.semantic(format!("class `{name}` is already defined"))
            }
            Some(_) => position.unsupported("hiding the name of a class within a method"),
            None => Ok(()),
        }
    }

    /// Parses the declaration of a class within a method.
    fn local_class(&mut self, simple_name: String) -> Result<Statement> {
        let position = self.position();
        let modifiers = self.modifiers()?;
        if modifiers.is_static {
            return position.syntax("a class within a method cannot be `static`");
        }
        self.check_not_local_class(position, &simple_name)?;
        let (name, method, is_static) = match self.surroundings.last_mut() {
            Some(outer) => (outer.next_name(&simple_name), outer.method, outer.is_static),
            None => return position.unsupported("classes here"),
        };
        // It is visible within itself.
        self.local_classes.push((simple_name, name.clone()));
        let mut class = self.nested(|parser| parser.class_after_modifiers(&modifiers))?;
        class.name.clone_from(&name);
        if matches!(class.form, ClassForm::Plain) && !class.is_interface {
            class.form = ClassForm::Local { method, is_static };
            class.is_inner = !is_static;
            class.environment = format!("$environment.{name}");
        }
        if let Some(surroundings) = self.surroundings.last_mut() {
            surroundings.classes.push(class);
        }
        let kind = StatementKind::Class(name);
        Ok(Statement { position, kind })
    }

    fn block_statement(&mut self) -> Result<Statement> {
        if let Some(name) = self.local_class_name() {
            return self.local_class(name);
        }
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
            let mut patterns = Vec::new();
            let mut guard = None;
            let mut is_default = self.eat_keyword("default");
            if !is_default {
                if !self.eat_keyword("case") {
                    return self.expected("`case`, `default` or `}`");
                }
                let outer = std::mem::replace(&mut self.is_in_label, true);
                loop {
                    let is_after_null = matches!(
                        labels[..],
                        [Expression {
                            kind: ExpressionKind::Literal(Literal::Null),
                            ..
                        }]
                    );
                    if is_after_null && self.eat_keyword("default") {
                        is_default = true;
                        break;
                    }
                    if self.is_pattern() {
                        patterns.push(self.pattern(true)?);
                    } else {
                        labels.push(self.nested(Self::conditional)?);
                    }
                    if !self.eat(",") {
                        break;
                    }
                }
                if !patterns.is_empty()
                    && matches!(self.peek(), TokenKind::Identifier(name) if name == "when")
                {
                    self.bump();
                    guard = Some(self.nested(Self::conditional)?);
                }
                self.is_in_label = outer;
                if !patterns.is_empty() && !labels.is_empty() {
                    return position.syntax("a case cannot have both constants and patterns");
                }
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
                // Unlike variables, classes are not visible in the cases below.
                let outer_classes = self.local_classes.len();
                let mut body = Vec::new();
                while !self.is_symbol("}")
                    && !matches!(self.peek(), TokenKind::Keyword("case" | "default"))
                {
                    body.push(self.block_statement()?);
                }
                self.local_classes.truncate(outer_classes);
                body
            };
            self.is_in_label = outer;
            cases.push(Case {
                position,
                labels,
                patterns,
                guard,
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

    /// Whether a `case` continues with a pattern instead of a constant.
    fn is_pattern(&self) -> bool {
        let mut offset = match self.peek() {
            TokenKind::Keyword("final") | TokenKind::Symbol("@") => return true,
            TokenKind::Keyword(word) => return JavaType::from_keyword(word).is_some(),
            TokenKind::Identifier(_) => 1,
            _ => return false,
        };
        while self.is_symbol_at(offset, ".")
            && matches!(self.kind_at(offset + 1), TokenKind::Identifier(_))
        {
            offset += 2;
        }
        let Some(mut offset) = self.after_inner_type(offset) else {
            return false;
        };
        while self.is_symbol_at(offset, "[") && self.is_symbol_at(offset + 1, "]") {
            offset += 2;
        }
        self.is_symbol_at(offset, "(") || self.is_variable_name(offset)
    }

    /// Parses a pattern. After `instanceof`, a type does not need a variable.
    fn pattern(&mut self, needs_name: bool) -> Result<Pattern> {
        let start = self.position();
        let is_final = self.variable_modifiers()?;
        let ty = self.ty()?;
        if self.is_symbol("(") {
            if is_final {
                return start.syntax("a record pattern cannot be `final`");
            }
            self.bump();
            let mut components = Vec::new();
            while !self.eat(")") {
                if !components.is_empty() {
                    self.expect(",")?;
                }
                components.push(self.nested(Self::component_pattern)?);
            }
            return Ok(Pattern::Record {
                position: start,
                ty,
                components,
            });
        }
        let binding = if needs_name || self.is_variable_name(0) {
            self.binding(is_final)?
        } else {
            None
        };
        Ok(Pattern::Type {
            ty: Some(ty),
            binding,
        })
    }

    /// Parses a pattern for a component of a record, which can also be `_` or begin with `var`.
    fn component_pattern(&mut self) -> Result<Pattern> {
        let is_var = matches!(self.peek(), TokenKind::Identifier(name) if name == "var")
            && self.is_variable_name(1);
        if is_var {
            self.bump();
        }
        if is_var || matches!(self.peek(), TokenKind::Keyword("_")) {
            return Ok(Pattern::Type {
                ty: None,
                binding: self.binding(false)?,
            });
        }
        self.pattern(true)
    }

    /// Reads the variable of a pattern, which does not exist for `_`.
    fn binding(&mut self, is_final: bool) -> Result<Option<Binding>> {
        if self.eat_keyword("_") {
            return Ok(None);
        }
        let position = self.position();
        Ok(Some(Binding {
            name: self.identifier()?,
            position,
            is_final,
        }))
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
        let Some(mut offset) = self.after_inner_type(offset) else {
            return false;
        };
        while self.is_symbol_at(offset, "[") && self.is_symbol_at(offset + 1, "]") {
            offset += 2;
        }
        self.is_variable_name(offset)
    }

    fn is_variable_name(&self, offset: usize) -> bool {
        matches!(
            self.kind_at(offset),
            TokenKind::Identifier(_) | TokenKind::Keyword("_")
        )
    }

    /// Parses a variable declaration without the semicolon, if there is one.
    fn declaration(&mut self) -> Result<Option<Statement>> {
        if self.is_yield() {
            return Ok(None);
        }
        let position = self.position();
        let is_final = self.variable_modifiers()?;
        let start = self.position();
        let is_var = matches!(self.peek(), TokenKind::Identifier(name) if name == "var")
            && self.is_variable_name(1);
        let ty = if is_var {
            self.bump();
            None
        } else if self.is_reference_declaration()
            || matches!(self.peek(), TokenKind::Keyword(word)
                if JavaType::from_keyword(word).is_some())
        {
            Some(self.ty()?)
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
            let name = self.variable_name()?;
            let own_type = match &ty {
                Some(ty) if self.is_symbol("[") => {
                    let mut ty = ty.clone();
                    self.brackets(&mut ty);
                    Some(ty)
                }
                _ => None,
            };
            let value = if self.eat("=") {
                self.expect_type(own_type.as_ref().or(ty.as_ref()));
                Some(self.initial_value()?)
            } else {
                None
            };
            variables.push(Variable {
                name,
                ty: own_type,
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
            TokenKind::Keyword(word @ ("this" | "super")) if self.is_symbol_at(1, "(") => {
                self.bump();
                self.bump();
                let arguments = self.arguments()?;
                self.expect(";")?;
                return Ok(StatementKind::ConstructorCall {
                    is_super: word == "super",
                    arguments,
                });
            }
            TokenKind::Keyword("synchronized") => {
                self.bump();
                self.expect("(")?;
                let lock = self.expression()?;
                self.expect(")")?;
                let is_value = matches!(lock.kind, ExpressionKind::Literal(_))
                    && !matches!(lock.kind, ExpressionKind::Literal(Literal::Text(_)));
                if is_value {
                    return position.semantic("only an object can be used as a lock");
                }
                let body = self.block()?;
                let statement = self.synchronized(position, lock, body)?;
                return Ok(statement.kind);
            }
            TokenKind::Keyword("assert") => {
                self.bump();
                let condition = self.expression()?;
                let message = if self.eat(":") {
                    Some(self.expression()?)
                } else {
                    None
                };
                self.expect(";")?;
                return Ok(StatementKind::Assert(condition, message));
            }
            _ => {}
        }
        if let Some(statement) = self.loop_statement(Vec::new())? {
            return Ok(statement);
        }
        if self.eat_keyword("try") {
            return self.try_statement();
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
        } else if self.eat_keyword("throw") {
            StatementKind::Throw(self.expression()?)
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

    /// Reads the resources of a `try` after the opening parenthesis. Returns a declaration for
    /// each with the name of the variable.
    fn resources(&mut self) -> Result<Vec<(Statement, String)>> {
        let mut resources = Vec::new();
        loop {
            let position = self.position();
            let declaration = self.declaration()?;
            let declaration = match declaration {
                Some(declaration) => declaration,
                None => {
                    // A variable that exists already.
                    let value = self.expression()?;
                    let variable = Variable {
                        name: self.new_name(),
                        ty: None,
                        position,
                        value: Some(value),
                    };
                    let kind = StatementKind::Declare {
                        ty: None,
                        is_final: true,
                        variables: vec![variable],
                    };
                    Statement { position, kind }
                }
            };
            let StatementKind::Declare { ty, variables, .. } = declaration.kind else {
                return position.syntax("expected a variable declaration");
            };
            let [variable] = &variables[..] else {
                return position.syntax("each resource needs a declaration of its own");
            };
            if variable.value.is_none() {
                return variable
                    .position
                    .syntax("a resource needs an initial value");
            }
            let name = variable.name.clone();
            let kind = StatementKind::Declare {
                ty,
                is_final: true,
                variables,
            };
            resources.push((Statement { position, kind }, name));
            if self.eat(")") {
                return Ok(resources);
            }
            self.expect(";")?;
            if self.eat(")") {
                return Ok(resources);
            }
        }
    }

    /// A name for a variable that the program does not mention.
    fn new_name(&mut self) -> String {
        self.name_count += 1;
        format!("$resource{}", self.name_count)
    }

    /// Creates the statement that runs `body` and closes a resource afterwards, whatever
    /// happens. If both throw, the first exception remembers the second.
    fn with_resource(
        &mut self,
        position: Position,
        name: &str,
        body: Vec<Statement>,
    ) -> Result<Statement> {
        let [first, thrown, second] = [(); 3].map(|()| self.new_name());
        let text = format!(
            "{{
                 Throwable {first} = null;
                 try {{ }} catch (Throwable {thrown}) {{
                     {first} = {thrown};
                     throw {thrown};
                 }} finally {{
                     if ({name} != null) {{
                         if ({first} != null) {{
                             try {{ {name}.close(); }}
                             catch (Throwable {second}) {{ {first}.addSuppressed({second}); }}
                         }} else {name}.close();
                     }}
                 }}
             }}"
        );
        let mut statements = Self::generated(position, &text)?.block()?;
        if let Some(Statement {
            kind: StatementKind::Try(statement),
            ..
        }) = statements.last_mut()
        {
            statement.body = body;
        }
        let kind = StatementKind::Block(statements);
        Ok(Statement { position, kind })
    }

    /// Creates a statement that executes others while it holds a lock.
    fn synchronized(
        &mut self,
        position: Position,
        lock: Expression,
        body: Vec<Statement>,
    ) -> Result<Statement> {
        let name = self.new_name();
        let text = format!(
            "{{
                 final Object {name} = null;
                 java.lang.Thread.$enter({name});
                 try {{ }} finally {{ java.lang.Thread.$exit({name}); }}
             }}"
        );
        let mut statements = Self::generated(position, &text)?.block()?;
        if let Some(Statement {
            kind: StatementKind::Declare { variables, .. },
            ..
        }) = statements.first_mut()
            && let Some(variable) = variables.first_mut()
        {
            variable.value = Some(lock);
        }
        if let Some(Statement {
            kind: StatementKind::Try(statement),
            ..
        }) = statements.last_mut()
        {
            statement.body = body;
        }
        let kind = StatementKind::Block(statements);
        Ok(Statement { position, kind })
    }

    /// Finds out whether a type and `.class` follow.
    fn is_class_literal(&self) -> bool {
        let mut offset = 1;
        while self.is_symbol_at(offset, ".")
            && matches!(self.kind_at(offset + 1), TokenKind::Identifier(_))
        {
            offset += 2;
        }
        while self.is_symbol_at(offset, "[") && self.is_symbol_at(offset + 1, "]") {
            offset += 2;
        }
        self.is_symbol_at(offset, ".")
            && matches!(self.kind_at(offset + 1), TokenKind::Keyword("class"))
    }

    /// Parses the rest of a `try` statement after the keyword.
    fn try_statement(&mut self) -> Result<StatementKind> {
        let position = self.position();
        let resources = if self.eat("(") {
            self.resources()?
        } else {
            Vec::new()
        };
        let mut body = self.block()?;
        let has_resources = !resources.is_empty();
        for (declaration, name) in resources.into_iter().rev() {
            body = vec![declaration, self.with_resource(position, &name, body)?];
        }
        let mut catches = Vec::new();
        while self.eat_keyword("catch") {
            self.expect("(")?;
            let is_final = self.variable_modifiers()?;
            let mut types = vec![self.base_type()?];
            while self.eat("|") {
                types.push(self.base_type()?);
            }
            let position = self.position();
            let name = self.variable_name()?;
            self.expect(")")?;
            catches.push(Catch {
                types,
                is_final,
                name,
                position,
                body: self.block()?,
            });
        }
        let finally = if self.eat_keyword("finally") {
            Some(self.block()?)
        } else {
            None
        };
        if catches.is_empty() && finally.is_none() && has_resources {
            return Ok(StatementKind::Block(body));
        }
        if catches.is_empty() && finally.is_none() {
            return self.expected("`catch` or `finally`");
        }
        Ok(StatementKind::Try(Box::new(Try {
            body,
            catches,
            finally,
        })))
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
                    if self.eat(":") {
                        return self.for_each(labels, start, declaration).map(Some);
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

    /// Parses the rest of a loop over an array after the colon.
    fn for_each(
        &mut self,
        labels: Vec<String>,
        start: Position,
        declaration: Statement,
    ) -> Result<StatementKind> {
        let StatementKind::Declare {
            ty,
            is_final,
            mut variables,
        } = declaration.kind
        else {
            return start.syntax("expected a variable declaration");
        };
        let variable = match (variables.pop(), variables.is_empty()) {
            (Some(variable), true) if variable.value.is_none() => variable,
            _ => return start.syntax("a loop over an array declares one variable without a value"),
        };
        let collection = self.expression()?;
        self.expect(")")?;
        Ok(StatementKind::ForEach(Box::new(ForEach {
            labels,
            ty: variable.ty.or(ty),
            is_final,
            name: variable.name,
            position: variable.position,
            collection,
            body: self.statement()?,
        })))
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
            | ExpressionKind::Call { .. }
            | ExpressionKind::MethodCall { .. }
            | ExpressionKind::SuperCall { .. }
            | ExpressionKind::New(..)
            | ExpressionKind::NewAnonymous { .. }
            | ExpressionKind::QualifiedNew { .. } => Ok(expression),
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
            ExpressionKind::Literal(_)
            | ExpressionKind::Name(_)
            | ExpressionKind::This
            | ExpressionKind::OuterThis(_)
            | ExpressionKind::ClassLiteral(_)
            | ExpressionKind::Super => 0,
            ExpressionKind::Call { arguments, .. }
            | ExpressionKind::SuperCall { arguments, .. }
            | ExpressionKind::New(_, arguments)
            | ExpressionKind::NewArray(_, arguments)
            | ExpressionKind::EnumConstant { arguments, .. }
            | ExpressionKind::NewAnonymous { arguments, .. }
            | ExpressionKind::Elements(_, arguments) => {
                height(&arguments.iter().collect::<Vec<_>>())
            }
            ExpressionKind::MethodCall {
                receiver,
                arguments,
                ..
            }
            | ExpressionKind::QualifiedNew {
                outer: receiver,
                arguments,
                ..
            } => height(&arguments.iter().chain([&**receiver]).collect::<Vec<_>>()),
            ExpressionKind::Unary(_, operand)
            | ExpressionKind::Cast(_, operand)
            | ExpressionKind::Member(operand, _)
            | ExpressionKind::InstanceOf { value: operand, .. }
            | ExpressionKind::Step {
                target: operand, ..
            } => operand.depth,
            ExpressionKind::Binary(_, lhs, rhs)
            | ExpressionKind::Index(lhs, rhs)
            | ExpressionKind::Assign {
                target: lhs,
                value: rhs,
                ..
            } => height(&[lhs, rhs]),
            ExpressionKind::MethodReference(reference) => match &reference.qualifier {
                Qualifier::Expression(expression) => expression.depth,
                Qualifier::Type(_) | Qualifier::Super => 0,
            },
            // Includes all expressions in the statements within.
            ExpressionKind::Switch(_) | ExpressionKind::Lambda(_) => self.tallest,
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
        let target = assignable(target)?;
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
            target: Box::new(target),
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
                TokenKind::Keyword("instanceof") if RELATIONAL < minimum => return Ok(lhs),
                TokenKind::Keyword("instanceof") => {
                    self.bump();
                    lhs = self.instance_of(position, lhs)?;
                    continue;
                }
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

    /// Parses what follows `instanceof`.
    fn instance_of(&mut self, position: Position, value: Expression) -> Result<Expression> {
        // `case a instanceof T when` cannot occur, so a name is always that of a variable.
        let kind = ExpressionKind::InstanceOf {
            value: Box::new(value),
            pattern: self.pattern(false)?,
        };
        self.build(position, kind)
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
                if self.is_cast() {
                    self.bump();
                    let ty = self.ty()?;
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
        let position = target.position;
        let kind = ExpressionKind::Step {
            target: Box::new(assignable(target)?),
            is_increment,
            is_prefix,
        };
        self.build(position, kind)
    }

    fn postfix(&mut self) -> Result<Expression> {
        let mut expression = self.primary()?;
        loop {
            let position = self.position();
            if self.eat("++") {
                expression = self.step(expression, true, false)?;
            } else if self.eat("--") {
                expression = self.step(expression, false, false)?;
            } else if self.eat("[") {
                let index = self.expression()?;
                self.expect("]")?;
                let kind = ExpressionKind::Index(Box::new(expression), Box::new(index));
                expression = self.build(position, kind)?;
            } else if self.is_symbol(".")
                && matches!(self.kind_at(1), TokenKind::Keyword("this"))
                && let ExpressionKind::Name(path) = &mut expression.kind
            {
                let path = std::mem::take(path);
                let position = expression.position;
                self.bump();
                self.bump();
                expression = self.build(position, ExpressionKind::OuterThis(path))?;
            } else if self.is_symbol(".") && matches!(self.kind_at(1), TokenKind::Keyword("new")) {
                expression = self.qualified_new(position, expression)?;
            } else if self.eat(".") {
                let position = self.position();
                let type_arguments = self.explicit_arguments()?;
                let name = self.identifier()?;
                if !type_arguments.is_empty() && !self.is_symbol("(") {
                    return self.expected("`(`");
                }
                let kind = if let (true, ExpressionKind::Name(path)) =
                    (!type_arguments.is_empty(), &mut expression.kind)
                {
                    let qualifier = std::mem::take(path);
                    self.expect("(")?;
                    ExpressionKind::Call {
                        qualifier,
                        type_arguments,
                        name,
                        arguments: self.arguments()?,
                    }
                } else if self.eat("(") {
                    ExpressionKind::MethodCall {
                        receiver: Box::new(expression),
                        type_arguments,
                        name,
                        arguments: self.arguments()?,
                    }
                } else {
                    ExpressionKind::Member(Box::new(expression), name)
                };
                expression = self.build(position, kind)?;
            } else if self.is_symbol("::") {
                expression = self.method_reference(Qualifier::Expression(expression))?;
            } else {
                return Ok(expression);
            }
        }
    }

    /// Reads the type arguments of a method in front of its name, if there are any.
    fn explicit_arguments(&mut self) -> Result<Vec<TypeName>> {
        let position = self.position();
        let mut types = Vec::new();
        if self.is_symbol("<") {
            for argument in self.nested(Self::type_arguments)? {
                let TypeArgument::Type(ty) = argument else {
                    return position.syntax("a wildcard cannot be used here");
                };
                types.push(ty);
            }
        }
        Ok(types)
    }

    /// Parses the rest of a method reference from `::` on.
    fn method_reference(&mut self, qualifier: Qualifier) -> Result<Expression> {
        self.expect("::")?;
        let position = self.position();
        let type_arguments = self.explicit_arguments()?;
        let name = if self.eat_keyword("new") {
            None
        } else {
            Some(self.identifier()?)
        };
        let reference = MethodReference {
            qualifier,
            type_arguments,
            name,
        };
        self.build(
            position,
            ExpressionKind::MethodReference(Box::new(reference)),
        )
    }

    /// Whether a type follows that only a method reference can begin with, such as `int[]` or
    /// `List<String>`.
    fn is_type_reference(&self) -> bool {
        let mut offset = match self.peek() {
            TokenKind::Keyword(word) if JavaType::from_keyword(word).is_some() => 1,
            TokenKind::Identifier(_) => {
                let mut offset = 1;
                while self.is_symbol_at(offset, ".")
                    && matches!(self.kind_at(offset + 1), TokenKind::Identifier(_))
                {
                    offset += 2;
                }
                offset
            }
            _ => return false,
        };
        let start = offset;
        if let Some(end) = self.after_type_arguments(offset) {
            offset = end;
        }
        while self.is_symbol_at(offset, "[") && self.is_symbol_at(offset + 1, "]") {
            offset += 2;
        }
        offset > start && self.is_symbol_at(offset, "::")
    }

    /// Whether the parameters of a lambda expression begin here.
    fn is_lambda(&self) -> bool {
        if self.is_in_label && !self.is_symbol("(") {
            return false;
        }
        if self.is_variable_name(0) {
            return self.is_symbol_at(1, "->");
        }
        let mut offset = 1;
        loop {
            match self.kind_at(offset) {
                TokenKind::Symbol(")") => break,
                TokenKind::Identifier(_)
                | TokenKind::Keyword(_)
                | TokenKind::Symbol("," | "." | "<" | ">" | ">>" | ">>>" | "?" | "&" | "[" | "]") =>
                {
                    offset += 1;
                }
                TokenKind::Symbol("@") => offset = self.annotation_end(offset),
                _ => return false,
            }
        }
        self.is_symbol("(") && self.is_symbol_at(offset + 1, "->") && !self.is_in_label
    }

    fn lambda(&mut self) -> Result<Expression> {
        let position = self.position();
        let mut parameters = Vec::new();
        if self.eat("(") {
            while !self.eat(")") {
                if !parameters.is_empty() {
                    self.expect(",")?;
                }
                let is_final = self.variable_modifiers()?;
                let is_var = matches!(self.peek(), TokenKind::Identifier(name) if name == "var")
                    && self.is_variable_name(1);
                let is_named = self.is_symbol_at(1, ",") || self.is_symbol_at(1, ")");
                let ty = if is_var {
                    self.bump();
                    None
                } else if is_named {
                    None
                } else {
                    Some(self.ty()?)
                };
                let position = self.position();
                parameters.push(LambdaParameter {
                    name: self.variable_name()?,
                    position,
                    is_final,
                    ty,
                });
            }
        } else {
            parameters.push(LambdaParameter {
                name: self.variable_name()?,
                position,
                is_final: false,
                ty: None,
            });
        }
        self.expect("->")?;
        let outer = std::mem::replace(&mut self.tallest, 0);
        let body = if self.is_symbol("{") {
            LambdaBody::Block(self.nested(Self::block)?)
        } else {
            LambdaBody::Expression(self.expression()?)
        };
        let mut number = 0;
        if let Some(surroundings) = self.surroundings.last_mut() {
            number = surroundings.lambda_count;
            surroundings.lambda_count += 1;
        }
        let lambda = Box::new(Lambda {
            number,
            parameters,
            body,
        });
        let expression = self.build(position, ExpressionKind::Lambda(lambda))?;
        self.tallest = outer.max(expression.depth);
        Ok(expression)
    }

    /// Reads arguments after the opening parenthesis.
    fn arguments(&mut self) -> Result<Vec<Expression>> {
        let outer = std::mem::replace(&mut self.is_in_label, false);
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
        self.is_in_label = outer;
        Ok(arguments)
    }

    fn primary(&mut self) -> Result<Expression> {
        let position = self.position();
        if self.is_lambda() {
            return self.lambda();
        }
        if self.is_type_reference() {
            let ty = self.ty()?;
            return self.method_reference(Qualifier::Type(ty));
        }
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
                let outer = std::mem::replace(&mut self.is_in_label, false);
                let expression = self.expression()?;
                self.is_in_label = outer;
                self.expect(")")?;
                Ok(expression)
            }
            TokenKind::Identifier(_) | TokenKind::Keyword(_) if self.is_class_literal() => {
                let ty = self.ty()?;
                self.expect(".")?;
                self.bump();
                self.build(position, ExpressionKind::ClassLiteral(Some(ty)))
            }
            TokenKind::Identifier(_) => {
                let mut names = self.names()?;
                let kind = if self.eat("(") {
                    let name = names.pop().unwrap_or_default();
                    ExpressionKind::Call {
                        qualifier: names,
                        type_arguments: Vec::new(),
                        name,
                        arguments: self.arguments()?,
                    }
                } else {
                    ExpressionKind::Name(names)
                };
                self.build(position, kind)
            }
            TokenKind::Keyword("new") => {
                self.bump();
                self.creation(position)
            }
            TokenKind::Keyword("this") => {
                self.bump();
                self.build(position, ExpressionKind::This)
            }
            TokenKind::Keyword("super") => {
                self.bump();
                if self.is_symbol("::") {
                    return self.method_reference(Qualifier::Super);
                }
                self.expect(".")?;
                let name = self.identifier()?;
                if !self.eat("(") {
                    let object = Box::new(self.build(position, ExpressionKind::Super)?);
                    return self.build(position, ExpressionKind::Member(object, name));
                }
                let arguments = self.arguments()?;
                self.build(position, ExpressionKind::SuperCall { name, arguments })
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

/// Adds members that the compiler writes to a class.
fn add_members(class: &mut Class, text: &str) -> Result<()> {
    let mut parser = Parser::generated(class.position, text)?;
    while *parser.peek() != TokenKind::End {
        parser.member(class)?;
    }
    Ok(())
}

/// Creates the statements that assign a record's fields at the end of its constructor.
fn component_assignments(position: Position, components: &[Parameter]) -> Result<Vec<Statement>> {
    let assignments: String = components
        .iter()
        .map(|component| format!("this.{0} = {0}; ", component.name))
        .collect();
    Parser::generated(position, &format!("{{ {assignments}}}"))?.block()
}

/// Adds the methods that a record has unless it declares them itself.
fn add_record_methods(class: &mut Class) -> Result<()> {
    let components = match class.record() {
        Some(record) => record.components.clone(),
        None => return Ok(()),
    };
    let declares = |class: &Class, name: &str| {
        let mut methods = class.methods.iter();
        methods.any(|method| method.name == name && method.parameters.is_empty())
    };
    for component in &components {
        if !declares(class, &component.name) {
            let name = &component.name;
            add_members(
                class,
                &format!("public void {name}() {{ return this.{name}; }}"),
            )?;
            if let Some(accessor) = class.methods.last_mut() {
                accessor.result = Some(component.ty.clone());
            }
        }
    }

    let record = class.name.clone();
    if !declares(class, "toString") {
        let mut text = String::new();
        for (index, component) in components.iter().enumerate() {
            let separator = if index == 0 { "" } else { ", " };
            // Arrays are shown like any other object.
            let cast = if component.ty.dimensions > 0 {
                "(Object) "
            } else {
                ""
            };
            text += &format!("{separator}{0}=\" + {cast}this.{0} + \"", component.name);
        }
        let text = format!("public String toString() {{ return \"{record}[{text}]\"; }}");
        add_members(class, &text)?;
    }
    if !declares(class, "hashCode") {
        let steps: String = components
            .iter()
            .map(|component| format!("$hash = $hash * 31 + $hash(this.{}); ", component.name))
            .collect();
        let text = format!("public int hashCode() {{ int $hash = 0; {steps}return $hash; }}");
        add_members(class, &text)?;
    }
    let takes_object = |parameter: &Parameter| {
        parameter.ty.dimensions == 0
            && matches!(&parameter.ty.base, BaseType::Class(path) if *path == ["Object"])
    };
    let has_equals = class.methods.iter().any(|method| {
        method.name == "equals"
            && matches!(&method.parameters[..], [parameter] if takes_object(parameter))
    });
    if !has_equals {
        let steps: String = components
            .iter()
            .map(|component| {
                let name = &component.name;
                format!("if (!$same(this.{name}, $that.{name})) return false; ")
            })
            .collect();
        let text = format!(
            "public boolean equals(Object $other) {{
                 if (!($other instanceof {record} $that)) return false;
                 {steps}
                 return true;
             }}"
        );
        add_members(class, &text)?;
    }
    Ok(())
}

/// Checks that an expression can be the target of an assignment.
fn assignable(target: Expression) -> Result<Expression> {
    match target.kind {
        ExpressionKind::Name(_) | ExpressionKind::Member(..) | ExpressionKind::Index(..) => {
            Ok(target)
        }
        _ => target.position.syntax("only variables can be assigned"),
    }
}

/// The precedence of `|`, the lowest among operators that combine with `=`.
const BITWISE_OR: u8 = 2;

/// The precedence of `<` and `instanceof`.
const RELATIONAL: u8 = 6;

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
