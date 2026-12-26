//! Checks the rules of the language and produces HIR.
//!
//! Besides types, this covers the rules on reachability and on variables being
//! assigned before use. The latter is slightly stricter than Java in that
//! assignments within `&&`, `||` and `?:` count only if they always happen.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{FunctionIndex, GlobalIndex, LocalId, LoopId};
use neon_nir::{Constant, IntPredicate, SourceFileId, SourceLocation, Type};

use crate::ast::{self, BinaryOp, Expression, ExpressionKind, Literal, Method};
use crate::classes::{Callee, ClassIndex, Classes, Intrinsic};
use crate::error::{JavaError, Position};
use crate::fold::{fold, integer_value};
use crate::statements::{Expected, JumpTarget, State, merge};
use crate::types::JavaType;
use crate::values::{
    add_pieces, array_get, array_length, assignable, binary, cast, compare, conditional_type,
    constant, convert, expression, join, print_text, print_value, runtime_statement, sequence,
    string, unary,
};
use crate::{lexer, parser, types};

pub(crate) type Result<T> = std::result::Result<T, JavaError>;

/// The part of the Java library that NeonMulti provides.
const LIBRARY: &str = include_str!("../library/lang.java");

/// Shown as the source file of library code.
const LIBRARY_PATH: &str = "<neon>/java/lang.java";

/// Checks a source file.
pub(crate) fn check(path: &str, program: &[ast::Class]) -> Result<hir::Program> {
    let library = parser::parse_library(lexer::tokenize(LIBRARY)?)?;
    let classes = Classes::new(program, &library)?;

    let mut functions = Vec::new();
    let mut main = None;
    let indices = || (0..classes.list.len()).map(ClassIndex);
    for index in indices().take(program.len()) {
        for method in &classes.list[index.0].source.methods {
            if method.is_main() && main.is_none() {
                main = Some((index, FunctionIndex(functions.len())));
            }
            functions.push(MethodChecker::new(&classes, index).method(method)?);
        }
    }
    let mut globals = classes.globals.clone();
    for index in indices() {
        let initializer = MethodChecker::new(&classes, index).initializer(&mut globals)?;
        functions.extend(initializer);
    }
    // Compiling a library method can request others.
    let mut next = 0;
    loop {
        let request = match classes.requests.borrow().get(next) {
            Some(request) => (request.class, request.method),
            None => break,
        };
        functions.push(MethodChecker::new(&classes, request.0).method(request.1)?);
        next += 1;
    }

    let mut source_files = vec![path.to_owned()];
    if next > 0 {
        source_files.push(LIBRARY_PATH.to_owned());
    }
    let mut entry = Vec::new();
    if let Some((class, main)) = main {
        entry.extend(classes.list[class.0].initializer);
        entry.push(FunctionIndex(functions.len()));
        functions.push(start(main));
    }
    Ok(hir::Program {
        name: program
            .first()
            .map_or_else(|| "empty".to_owned(), |class| class.name.clone()),
        source_files,
        heap_types: types::heap_types(),
        globals,
        functions,
        entry,
    })
}

/// The function that passes the program's arguments to `main`.
fn start(main: FunctionIndex) -> hir::Function {
    let arguments = hir::Expression {
        ty: JavaType::String.array().map(JavaType::nir),
        kind: hir::ExpressionKind::RuntimeCall(&runtime::JAVA_ARGUMENTS, Vec::new()),
        location: None,
    };
    let call = hir::Expression {
        ty: None,
        kind: hir::ExpressionKind::Call(main, vec![arguments]),
        location: None,
    };
    hir::Function {
        name: "<start>".to_owned(),
        parameter_count: 0,
        locals: Vec::new(),
        result: None,
        body: vec![hir::Statement::Expression(call)],
    }
}

struct Local {
    ty: JavaType,
    is_final: bool,
    /// The value of a final variable that Java treats as a constant.
    constant: Option<hir::ExpressionKind>,
}

/// Part of a text that `+` joins.
pub(crate) enum Piece {
    Text(Vec<u16>),
    Value(JavaType, hir::Expression),
}

/// The result of `+`, or of any other expression.
pub(crate) enum Joined {
    Value(JavaType, hir::Expression),
    Text(Vec<Piece>),
}

/// What an assignment changes. Operands are held in variables, so that they are
/// evaluated only once.
enum Place {
    Variable(Variable),
    /// An array and an index.
    Element(hir::Expression, hir::Expression),
}

/// What a name without a class refers to.
#[derive(Clone, Copy)]
pub(crate) enum Name {
    Local(LocalId),
    /// A variable whose initial value is being checked.
    BeingDeclared,
}

/// A variable that an expression refers to.
#[derive(Clone, Copy)]
enum Variable {
    Local(LocalId),
    Field(ClassIndex, usize),
}

pub(crate) struct MethodChecker<'c, 'a> {
    classes: &'c Classes<'a>,
    class: ClassIndex,
    /// While initializing a field, its position. Later ones cannot be read yet.
    field: Option<usize>,
    /// Whether this only looks for constants, so that no code may be requested.
    is_probing: bool,
    pub(crate) result: Option<JavaType>,
    locals: Vec<Local>,
    pub(crate) hir_locals: Vec<hir::Local>,
    /// The visible local names.
    pub(crate) scope: Vec<(&'a str, Name)>,
    pub(crate) state: State,
    pub(crate) targets: Vec<JumpTarget<'a>>,
    pub(crate) target_count: usize,
}

impl<'c, 'a> MethodChecker<'c, 'a> {
    pub(crate) fn new(classes: &'c Classes<'a>, class: ClassIndex) -> Self {
        Self {
            classes,
            class,
            field: None,
            is_probing: false,
            result: None,
            locals: Vec::new(),
            hir_locals: Vec::new(),
            scope: Vec::new(),
            state: Some(Vec::new()),
            targets: Vec::new(),
            target_count: 0,
        }
    }

    fn location(&self, position: Position) -> Option<SourceLocation> {
        // The program is the first source file, and the library the second.
        let file = u32::from(self.classes.list[self.class.0].is_library);
        Some(SourceLocation {
            file: SourceFileId::from_raw(file),
            line: position.line,
            column: position.column,
        })
    }

    /// Evaluates the initial value of a field, if it is a constant expression.
    /// Includes `null`, which is not a constant expression but can be treated alike.
    pub(crate) fn constant(
        mut self,
        value: &'a Expression,
        ty: JavaType,
    ) -> Option<hir::ExpressionKind> {
        self.is_probing = true;
        let value = self.assigned_expression(value, ty).ok()?.kind;
        let is_constant = matches!(
            value,
            hir::ExpressionKind::Constant(_) | hir::ExpressionKind::DataArray(..)
        );
        is_constant.then_some(value)
    }

    /// Checks the initial values of all fields. Returns a function that computes
    /// them unless they are all constant, and adds the variable that keeps it from
    /// running twice.
    fn initializer(mut self, globals: &mut Vec<hir::Global>) -> Result<Option<hir::Function>> {
        let class = &self.classes.list[self.class.0];
        let mut body = Vec::new();
        for (index, field) in class.fields.iter().enumerate() {
            self.field = Some(index);
            if let Some(value) = &field.source.value {
                let value = self.assigned_expression(value, field.source.ty)?;
                if let Some(global) = field.global {
                    let kind = hir::ExpressionKind::AssignGlobal(global, Box::new(value));
                    body.push(hir::Statement::Expression(expression(
                        field.source.ty.nir(),
                        kind,
                    )));
                }
            }
        }
        if class.initializer.is_none() {
            return Ok(None);
        }
        let name = format!("{}.<clinit>()", class.source.name);
        let started = GlobalIndex(globals.len());
        globals.push(hir::Global {
            name: format!("{name} started"),
            initial: Constant::Bool(false),
        });
        // Set first, so that code called from here can use the class.
        let start =
            hir::ExpressionKind::AssignGlobal(started, Box::new(constant(Constant::Bool(true))));
        body.insert(0, hir::Statement::Expression(expression(Type::Bool, start)));
        Ok(Some(hir::Function {
            name,
            parameter_count: 0,
            locals: self.hir_locals,
            result: None,
            body: vec![hir::Statement::If {
                condition: expression(Type::Bool, hir::ExpressionKind::Global(started)),
                then_body: Vec::new(),
                else_body: body,
            }],
        }))
    }

    fn method(mut self, method: &'a Method) -> Result<hir::Function> {
        self.result = method.result;
        let mut types = Vec::new();
        for parameter in &method.parameters {
            let ty = parameter.ty;
            let local =
                self.declare(&parameter.name, parameter.position, ty, parameter.is_final)?;
            self.assign(local);
            types.push(ty.to_string());
        }
        let parameter_count = self.locals.len();
        let body = match &method.body {
            Some(body) => self.block(body)?,
            None => Vec::new(),
        };
        if self.state.is_some() && method.result.is_some() {
            return method.position.semantic(format!(
                "method `{}` does not return a value on every path",
                method.name
            ));
        }
        Ok(hir::Function {
            name: format!(
                "{}.{}({})",
                self.classes.list[self.class.0].source.name,
                method.name,
                types.join(", ")
            ),
            parameter_count,
            locals: self.hir_locals,
            result: method.result.map(JavaType::nir),
            body,
        })
    }

    // Variables

    pub(crate) fn declare(
        &mut self,
        name: &'a str,
        position: Position,
        ty: JavaType,
        is_final: bool,
    ) -> Result<LocalId> {
        self.require_new(name, position)?;
        let id = self.new_local(name, ty, is_final);
        self.scope.push((name, Name::Local(id)));
        Ok(id)
    }

    pub(crate) fn require_new(&self, name: &str, position: Position) -> Result<()> {
        if self.scope.iter().any(|(other, _)| *other == name) {
            return position.semantic(format!("variable `{name}` is already defined"));
        }
        Ok(())
    }

    pub(crate) fn new_local(&mut self, name: &str, ty: JavaType, is_final: bool) -> LocalId {
        let id = LocalId(self.locals.len());
        self.locals.push(Local {
            ty,
            is_final,
            constant: None,
        });
        self.hir_locals.push(hir::Local {
            name: name.to_owned(),
            ty: ty.nir(),
        });
        id
    }

    pub(crate) fn set_type(&mut self, local: LocalId, ty: JavaType) {
        self.locals[local.0].ty = ty;
        self.hir_locals[local.0].ty = ty.nir();
    }

    /// Remembers the value of a final variable if Java treats it as a constant.
    pub(crate) fn set_constant(&mut self, local: LocalId, value: &hir::Expression) {
        self.locals[local.0].constant = match &value.kind {
            hir::ExpressionKind::Constant(Constant::NullRef(_)) => None,
            kind @ (hir::ExpressionKind::Constant(_) | hir::ExpressionKind::DataArray(..)) => {
                Some(kind.clone())
            }
            _ => None,
        };
    }

    pub(crate) fn assign(&mut self, local: LocalId) {
        if let Some(assigned) = &mut self.state {
            if assigned.len() <= local.0 {
                assigned.resize(local.0 + 1, false);
            }
            assigned[local.0] = true;
        }
    }

    /// Finds the variable that names separated by dots begin with, and how many of
    /// the names belong to it. The others are members of its value.
    fn find(&self, path: &[String], position: Position) -> Result<(Variable, usize)> {
        let first = &path[0];
        match self.scope.iter().rev().find(|(name, _)| name == first) {
            Some((_, Name::Local(local))) => return Ok((Variable::Local(*local), 1)),
            Some((_, Name::BeingDeclared)) => {
                return position.unsupported("variables used in their own initial value");
            }
            None => {}
        }
        if let Some(field) = self.find_field(self.class, first) {
            return Ok((Variable::Field(self.class, field), 1));
        }
        let [class, name, ..] = path else {
            return position.semantic(format!("variable `{first}` is not defined"));
        };
        let Some(index) = self.classes.find(class, self.class) else {
            return position.unsupported(format!("the field `{}`", path.join(".")));
        };
        let info = &self.classes.list[index.0];
        match self.find_field(index, name) {
            Some(field) if info.fields[field].source.is_private && index != self.class => {
                position.semantic(format!("field `{class}.{name}` is private"))
            }
            Some(field) => Ok((Variable::Field(index, field), 2)),
            None if info.is_library => position.unsupported(format!("the field `{class}.{name}`")),
            None => position.semantic(format!("class `{class}` has no field `{name}`")),
        }
    }

    /// Checks a variable with members, given as names separated by dots.
    fn named(
        &mut self,
        path: &[String],
        position: Position,
    ) -> Result<(JavaType, hir::Expression)> {
        let (variable, count) = self.find(path, position)?;
        let (mut ty, value) = self.read(variable, &path[..count], position)?;
        let mut value = self.initialized(variable, value);
        for name in &path[count..] {
            (ty, value) = self.member(position, ty, value, name)?;
        }
        Ok((ty, value))
    }

    /// Checks access to a member of a value.
    fn member(
        &mut self,
        position: Position,
        ty: JavaType,
        value: hir::Expression,
        name: &str,
    ) -> Result<(JavaType, hir::Expression)> {
        if ty.element().is_none() || name != "length" {
            return position.semantic(format!("{ty} has no field `{name}`"));
        }
        let mut statements = Vec::new();
        let array = self.hold(ty, value, &mut statements);
        statements.push(self.check_null(&array)?);
        let length = array_length(array);
        Ok((JavaType::Int, sequence(statements, length)))
    }

    fn find_field(&self, class: ClassIndex, name: &str) -> Option<usize> {
        let fields = &self.classes.list[class.0].fields;
        fields.iter().position(|field| field.source.name == name)
    }

    /// Finds a variable that must have a value.
    /// Checks that a variable has a value and returns an expression for it, which
    /// expects its class to be initialized.
    fn read(
        &self,
        variable: Variable,
        path: &[String],
        position: Position,
    ) -> Result<(JavaType, hir::Expression)> {
        match variable {
            Variable::Local(local) => {
                let is_assigned = |state: &Vec<bool>| state.get(local.0).copied().unwrap_or(false);
                if self.state.as_ref().is_some_and(|state| !is_assigned(state)) {
                    let name = path.join(".");
                    return position
                        .semantic(format!("variable `{name}` might not have been assigned"));
                }
                Ok(self.local(local))
            }
            Variable::Field(class, index) => {
                let is_early = self.field.is_some_and(|current| index >= current);
                if is_early && path.len() == 1 {
                    return position.semantic(format!(
                        "field `{}` is used before it is initialized",
                        path.join(".")
                    ));
                }
                let field = &self.classes.list[class.0].fields[index];
                let ty = field.source.ty;
                Ok(match (field.constant.clone(), field.global) {
                    (None, Some(global)) => (
                        ty,
                        expression(ty.nir(), hir::ExpressionKind::Global(global)),
                    ),
                    (Some(value), _) => (ty, expression(ty.nir(), value)),
                    // Only seen while looking for constants, which ignores errors.
                    (None, None) => return position.semantic("this field is not constant"),
                })
            }
        }
    }

    /// Finds a variable that must be assignable.
    /// Checks the target of an assignment and returns it with its type. Statements
    /// that have to run before the new value is computed are added to `before`.
    fn place(
        &mut self,
        target: &'a Expression,
        before: &mut Vec<hir::Statement>,
    ) -> Result<(Place, JavaType)> {
        let position = target.position;
        let path = match &target.kind {
            ExpressionKind::Index(array, index) => {
                let (array, index, ty) = self.element(array, index, before)?;
                return Ok((Place::Element(array, index), ty));
            }
            ExpressionKind::Name(path) => path,
            _ => return position.syntax("only variables can be assigned"),
        };
        let (variable, count) = self.find(path, position)?;
        let name = path.join(".");
        if count < path.len() {
            return position.semantic(format!("`{name}` cannot be assigned"));
        }
        let (is_final, ty) = match variable {
            Variable::Local(local) => {
                let local = &self.locals[local.0];
                (local.is_final, local.ty)
            }
            Variable::Field(class, index) => {
                let field = self.classes.list[class.0].fields[index].source;
                (field.is_final, field.ty)
            }
        };
        if is_final {
            return position.semantic(format!("cannot assign the final variable `{name}`"));
        }
        Ok((Place::Variable(variable), ty))
    }

    /// Checks an array and an index and holds both in variables. Returns the type of
    /// the elements as well.
    fn element(
        &mut self,
        array: &'a Expression,
        index: &'a Expression,
        before: &mut Vec<hir::Statement>,
    ) -> Result<(hir::Expression, hir::Expression, JavaType)> {
        let (ty, value) = self.expression(array)?;
        let Some(element) = ty.element() else {
            return array.position.semantic(format!("{ty} is not an array"));
        };
        let array = self.hold(ty, value, before);
        let index = self.int(index, "an array index")?;
        let index = self.hold(JavaType::Int, index, before);
        Ok((array, index, element))
    }

    /// Checks a value that has to be an `int` after promotion.
    fn int(&mut self, source: &'a Expression, usage: &str) -> Result<hir::Expression> {
        let (ty, value) = self.expression(source)?;
        if ty.promoted() != JavaType::Int {
            return source
                .position
                .semantic(format!("{usage} must be an int, not {ty}"));
        }
        Ok(convert(value, ty, JavaType::Int))
    }

    /// Creates the assignment of a place. It produces the new value.
    fn assign_place(
        &mut self,
        place: Place,
        ty: JavaType,
        value: hir::Expression,
    ) -> hir::Expression {
        match place {
            Place::Variable(variable) => self.store(variable, ty, value, false),
            Place::Element(array, index) => {
                let index = Box::new(convert(index, JavaType::Int, JavaType::Long));
                let kind = hir::ExpressionKind::ArraySet(Box::new(array), index, Box::new(value));
                expression(ty.nir(), kind)
            }
        }
    }

    /// Checks an assignment without an operator.
    fn assignment(
        &mut self,
        target: &'a Expression,
        value: &'a Expression,
    ) -> Result<(JavaType, hir::Expression)> {
        let mut before = Vec::new();
        let (place, ty) = self.place(target, &mut before)?;
        let mut value = self.assigned_expression(value, ty)?;
        // The class is initialized, and the element looked up, after the value is
        // evaluated.
        match &place {
            Place::Variable(Variable::Field(class, _)) => {
                if let Some(initialization) = self.initialization(*class) {
                    value = self.hold(ty, value, &mut before);
                    before.push(initialization);
                }
            }
            Place::Variable(Variable::Local(_)) => {}
            Place::Element(array, index) => {
                value = self.hold(ty, value, &mut before);
                before.extend(self.check_element(array, index)?);
            }
        }
        let assignment = self.assign_place(place, ty, value);
        Ok((ty, sequence(before, assignment)))
    }

    /// Checks an assignment that computes the new value from the previous one with
    /// `compute`. It produces the new value, or the previous one if `is_exchange`.
    fn update(
        &mut self,
        target: &'a Expression,
        is_exchange: bool,
        compute: impl FnOnce(&mut Self, JavaType, hir::Expression) -> Result<hir::Expression>,
    ) -> Result<(JavaType, hir::Expression)> {
        let mut before = Vec::new();
        let (place, ty) = self.place(target, &mut before)?;
        let previous = match (&place, &target.kind) {
            (Place::Element(array, index), _) => {
                before.extend(self.check_element(array, index)?);
                let previous = array_get(array.clone(), index.clone(), ty);
                self.hold(ty, previous, &mut before)
            }
            (Place::Variable(variable), ExpressionKind::Name(path)) => {
                self.read(*variable, path, target.position)?.1
            }
            _ => return target.position.syntax("only variables can be assigned"),
        };
        match place {
            Place::Variable(variable) => {
                let value = compute(self, ty, previous)?;
                let stored = self.store(variable, ty, value, is_exchange);
                Ok((ty, self.initialized(variable, stored)))
            }
            Place::Element(..) => {
                let value = compute(self, ty, previous.clone())?;
                let mut result = self.assign_place(place, ty, value);
                if is_exchange {
                    before.push(hir::Statement::Expression(result));
                    result = previous;
                }
                Ok((ty, sequence(before, result)))
            }
        }
    }

    // Checks at run time

    /// Creates a statement that ends the program if a reference is null.
    pub(crate) fn check_null(&self, reference: &hir::Expression) -> Result<hir::Statement> {
        let null = match reference.ty {
            Some(Type::Ref(heap_type)) => constant(Constant::NullRef(heap_type)),
            _ => constant(Constant::NullPtr),
        };
        let is_null = compare(IntPredicate::Eq, reference.clone(), null);
        Ok(self.fail_if(is_null, "nullPointer", Vec::new()))
    }

    /// Creates statements that end the program unless an array has an element at an
    /// index.
    fn check_element(
        &self,
        array: &hir::Expression,
        index: &hir::Expression,
    ) -> Result<[hir::Statement; 2]> {
        let length = expression(
            Type::I64,
            hir::ExpressionKind::ArrayLength(Box::new(array.clone())),
        );
        // As unsigned numbers, negative indices are too large as well.
        let wide = convert(index.clone(), JavaType::Int, JavaType::Long);
        let is_outside = compare(IntPredicate::Uge, wide, length);
        let arguments = vec![index.clone(), array_length(array.clone())];
        Ok([
            self.check_null(array)?,
            self.fail_if(is_outside, "arrayIndex", arguments),
        ])
    }

    /// Ends the program through a method of the library if a condition is true.
    fn fail_if(
        &self,
        condition: hir::Expression,
        method: &str,
        arguments: Vec<hir::Expression>,
    ) -> hir::Statement {
        let types = vec![JavaType::Int; arguments.len()];
        let call = self.library_call("$Throw", method, &types, arguments);
        hir::Statement::If {
            condition,
            then_body: vec![
                hir::Statement::Expression(call),
                hir::Statement::Unreachable,
            ],
            else_body: Vec::new(),
        }
    }

    /// Calls a library method with exactly these parameter types.
    pub(crate) fn library_call(
        &self,
        class: &str,
        name: &str,
        types: &[JavaType],
        arguments: Vec<hir::Expression>,
    ) -> hir::Expression {
        let index = self
            .classes
            .in_library(class)
            .expect("the library has the classes that the compiler uses");
        let method = self.classes.list[index.0].methods[name]
            .iter()
            .find(|method| method.parameters == types)
            .expect("the library has the methods that the compiler uses");
        self.callee(index, method, arguments)
    }

    /// Creates a call with arguments that already have the right types.
    fn callee(
        &self,
        class: ClassIndex,
        method: &crate::classes::Method<'a>,
        mut arguments: Vec<hir::Expression>,
    ) -> hir::Expression {
        let ty = method.result.map(JavaType::nir);
        let kind = match self.classes.callee(class, method) {
            Callee::Function(function) => hir::ExpressionKind::Call(function, arguments),
            Callee::Runtime(function) => hir::ExpressionKind::RuntimeCall(function, arguments),
            Callee::Intrinsic(Intrinsic::Units) => return array_length(arguments.remove(0)),
            Callee::Intrinsic(Intrinsic::Unit) => {
                let string = arguments.remove(0);
                return array_get(string, arguments.remove(0), JavaType::Char);
            }
        };
        hir::Expression {
            ty,
            kind,
            location: None,
        }
    }

    /// Creates an expression that assigns a variable. It produces the new value,
    /// or the previous one if `is_exchange`.
    fn store(
        &mut self,
        variable: Variable,
        ty: JavaType,
        value: hir::Expression,
        is_exchange: bool,
    ) -> hir::Expression {
        let value = Box::new(value);
        let kind = match variable {
            Variable::Local(local) => {
                self.assign(local);
                if is_exchange {
                    hir::ExpressionKind::Exchange(local, value)
                } else {
                    hir::ExpressionKind::Assign(local, value)
                }
            }
            Variable::Field(class, index) => {
                match self.classes.list[class.0].fields[index].global {
                    Some(global) if is_exchange => {
                        hir::ExpressionKind::ExchangeGlobal(global, value)
                    }
                    Some(global) => hir::ExpressionKind::AssignGlobal(global, value),
                    // Only constants have no variable, and they are final.
                    None => return *value,
                }
            }
        };
        expression(ty.nir(), kind)
    }

    /// Returns a call that initializes a class, if using it from here might be
    /// what triggers that.
    fn initialization(&self, class: ClassIndex) -> Option<hir::Statement> {
        let initializer = self.classes.list[class.0].initializer?;
        (class != self.class).then(|| {
            hir::Statement::Expression(hir::Expression {
                ty: None,
                kind: hir::ExpressionKind::Call(initializer, Vec::new()),
                location: None,
            })
        })
    }

    /// Makes sure that the class of a variable is initialized before `value` is
    /// evaluated.
    fn initialized(&self, variable: Variable, value: hir::Expression) -> hir::Expression {
        let initialization = match variable {
            // Constants are used without their class.
            Variable::Field(class, index)
                if self.classes.list[class.0].fields[index].constant.is_none() =>
            {
                self.initialization(class)
            }
            _ => None,
        };
        sequence(initialization.into_iter().collect(), value)
    }

    /// Evaluates a value into a new variable, for use after other statements.
    pub(crate) fn hold(
        &mut self,
        ty: JavaType,
        value: hir::Expression,
        statements: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let local = self.new_local("held", ty, true);
        self.assign(local);
        statements.push(hir::Statement::Declare(local, Some(value)));
        expression(ty.nir(), hir::ExpressionKind::Local(local))
    }

    /// The state to use for code that cannot be reached but may be written.
    pub(crate) fn all_assigned(&self) -> State {
        Some(vec![true; self.locals.len()])
    }

    // Printing

    pub(crate) fn is_standard_output(&self, qualifier: &[String]) -> bool {
        qualifier == ["System", "out"] && !self.classes.is_redefined("System")
    }

    pub(crate) fn print(
        &mut self,
        position: Position,
        name: &str,
        arguments: &'a [Expression],
    ) -> Result<Vec<hir::Statement>> {
        let ends_line = match name {
            "println" => true,
            "print" => false,
            _ => return position.unsupported(format!("`System.out.{name}`")),
        };
        let pieces = match arguments {
            [] if ends_line => Vec::new(),
            [argument] => {
                let joined = if matches!(argument.kind, ExpressionKind::Switch(_)) {
                    let (ty, value) = self.argument(argument)?;
                    Joined::Value(ty, value)
                } else {
                    self.joined(argument)?
                };
                match joined {
                    Joined::Text(pieces) => pieces,
                    Joined::Value(ty, value) => vec![Piece::Value(ty, value)],
                }
            }
            _ => {
                return position.semantic(format!("`{name}` does not take these arguments"));
            }
        };

        // Printing the parts one by one saves creating a string.
        let mut statements = Vec::new();
        let mut calls = Vec::new();
        let is_joined = pieces.len() > 1;
        for piece in pieces {
            match piece {
                Piece::Text(units) if units.is_empty() => {}
                Piece::Text(units) => calls.push(print_text(&units)),
                Piece::Value(ty, mut value) => {
                    if ty == JavaType::Null {
                        return position.semantic(format!("`{name}(null)` is ambiguous"));
                    }
                    if ty.element() == Some(JavaType::Char) {
                        value = self.hold(ty, value, &mut statements);
                        statements.push(self.check_null(&value)?);
                        let arguments = vec![value];
                        let function = &runtime::JAVA_FROM_CHARS;
                        let kind = hir::ExpressionKind::RuntimeCall(function, arguments);
                        value = expression(JavaType::String.nir(), kind);
                        calls.push(print_value(JavaType::String, value));
                        continue;
                    }
                    if ty.element().is_some() {
                        return position.unsupported(format!("printing a value of type {ty}"));
                    }
                    // Joined text is complete before any of it is printed, so all
                    // values are computed first.
                    if is_joined {
                        value = self.hold(ty, value, &mut statements);
                    }
                    calls.push(print_value(ty, value));
                }
            }
        }
        statements.append(&mut calls);
        if ends_line {
            statements.push(runtime_statement(&runtime::PRINT_LINE, Vec::new()));
        }
        Ok(statements)
    }

    /// Checks an expression, keeping the parts of text that `+` joins separate.
    fn joined(&mut self, source: &'a Expression) -> Result<Joined> {
        let ExpressionKind::Binary(BinaryOp::Add, lhs, rhs) = &source.kind else {
            let (ty, value) = self.expression(source)?;
            return Ok(Joined::Value(ty, value));
        };
        let position = source.position;
        match (self.joined(lhs)?, self.joined(rhs)?) {
            (Joined::Value(left, lhs), Joined::Value(right, rhs))
                if left != JavaType::String && right != JavaType::String =>
            {
                let (ty, mut value) = binary(position, BinaryOp::Add, (left, lhs), (right, rhs))?;
                value.location = self.location(position);
                Ok(Joined::Value(ty, value))
            }
            (lhs, rhs) => {
                let mut pieces = Vec::new();
                for operand in [lhs, rhs] {
                    add_pieces(operand, position, &mut pieces)?;
                }
                Ok(Joined::Text(pieces))
            }
        }
    }

    /// Creates a string from its parts.
    fn text(&self, pieces: Vec<Piece>, position: Position) -> Result<hir::Expression> {
        if let [Piece::Text(units)] = &pieces[..] {
            return Ok(string(units));
        }
        if self.is_probing {
            return position.semantic("this text is not constant");
        }
        let is_single = pieces.len() == 1;
        let mut parts = pieces.into_iter().map(|piece| match piece {
            Piece::Text(units) => string(&units),
            Piece::Value(ty, value) => self.to_string(ty, value),
        });
        let first = parts.next().unwrap_or_else(|| string(&[]));
        // Joining always creates a new string, even with an empty one.
        let first = if is_single {
            join(first, string(&[]))
        } else {
            first
        };
        Ok(parts.fold(first, join))
    }

    /// Converts a value to a string as `+` does.
    fn to_string(&self, ty: JavaType, value: hir::Expression) -> hir::Expression {
        let (function, value) = match ty {
            JavaType::Float => (&runtime::JAVA_TEXT_F32, value),
            JavaType::Double => (&runtime::JAVA_TEXT_F64, value),
            JavaType::Boolean | JavaType::Char | JavaType::String => {
                return self.library_call("$String", "of", &[ty], vec![value]);
            }
            _ => (&runtime::JAVA_TEXT_I64, convert(value, ty, JavaType::Long)),
        };
        let kind = hir::ExpressionKind::RuntimeCall(function, vec![value]);
        expression(JavaType::String.nir(), kind)
    }

    // Arrays

    /// Checks an array creation with given lengths.
    fn new_array(
        &mut self,
        ty: JavaType,
        lengths: &'a [Expression],
    ) -> Result<(JavaType, hir::Expression)> {
        let mut statements = Vec::new();
        let mut held = Vec::new();
        for length in lengths {
            let length = self.int(length, "an array length")?;
            held.push(self.hold(JavaType::Int, length, &mut statements));
        }
        for length in &held {
            let zero = constant(Constant::I32(0));
            let is_negative = compare(IntPredicate::Slt, length.clone(), zero);
            statements.push(self.fail_if(is_negative, "negativeSize", vec![length.clone()]));
        }
        let array = self.allocate(ty, &held);
        Ok((ty, sequence(statements, array)))
    }

    /// Creates an array, and arrays for its elements if there are more lengths.
    fn allocate(&mut self, ty: JavaType, lengths: &[hir::Expression]) -> hir::Expression {
        let Some((length, inner)) = lengths.split_first() else {
            return constant(ty.zero());
        };
        let length = Box::new(convert(length.clone(), JavaType::Int, JavaType::Long));
        let kind = hir::ExpressionKind::NewArray(ty.heap_type(), length);
        let array = expression(ty.nir(), kind);
        let (Some(element), false) = (ty.element(), inner.is_empty()) else {
            return array;
        };
        let mut statements = Vec::new();
        let array = self.hold(ty, array, &mut statements);
        let id = self.new_target_id();
        let value = self.allocate(element, inner);
        let filling = self.for_each_index(id, &array, |index| {
            let kind = hir::ExpressionKind::ArraySet(
                Box::new(array.clone()),
                Box::new(index),
                Box::new(value),
            );
            vec![hir::Statement::Expression(expression(element.nir(), kind))]
        });
        statements.extend(filling);
        sequence(statements, array)
    }

    /// Creates a loop over the indices of an array, which must not be null. The
    /// index is an `i64`.
    pub(crate) fn for_each_index(
        &mut self,
        id: LoopId,
        array: &hir::Expression,
        body: impl FnOnce(hir::Expression) -> Vec<hir::Statement>,
    ) -> [hir::Statement; 2] {
        let local = self.new_local("index", JavaType::Long, false);
        let index = expression(Type::I64, hir::ExpressionKind::Local(local));
        let length = hir::ExpressionKind::ArrayLength(Box::new(array.clone()));
        let next = hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Add,
            Box::new(index.clone()),
            Box::new(constant(Constant::I64(1))),
        );
        let next = Box::new(expression(Type::I64, next));
        let step = expression(Type::I64, hir::ExpressionKind::Assign(local, next));
        let condition = compare(
            IntPredicate::Slt,
            index.clone(),
            expression(Type::I64, length),
        );
        [
            hir::Statement::Declare(local, Some(constant(Constant::I64(0)))),
            hir::Statement::Loop(hir::Loop {
                id,
                condition: Some(condition),
                is_condition_last: false,
                body: body(index),
                update: vec![hir::Statement::Expression(step)],
            }),
        ]
    }

    /// Checks an array given by its elements.
    fn elements(
        &mut self,
        ty: JavaType,
        elements: &'a [Expression],
        position: Position,
    ) -> Result<hir::Expression> {
        let Some(element) = ty.element() else {
            return position.semantic(format!("{ty} is not an array"));
        };
        let length = i64::try_from(elements.len()).unwrap_or(i64::MAX);
        let length = Box::new(constant(Constant::I64(length)));
        let kind = hir::ExpressionKind::NewArray(ty.heap_type(), length);
        let mut statements = Vec::new();
        let array = self.hold(ty, expression(ty.nir(), kind), &mut statements);
        for (index, value) in (0..).zip(elements) {
            let value = Box::new(self.assigned_expression(value, element)?);
            let index = Box::new(constant(Constant::I64(index)));
            let kind = hir::ExpressionKind::ArraySet(Box::new(array.clone()), index, value);
            statements.push(hir::Statement::Expression(expression(element.nir(), kind)));
        }
        Ok(sequence(statements, array))
    }

    // Expressions

    /// Checks an expression that must have a value.
    pub(crate) fn expression(
        &mut self,
        source: &'a Expression,
    ) -> Result<(JavaType, hir::Expression)> {
        let position = source.position;
        let (ty, mut checked) = match &source.kind {
            ExpressionKind::Literal(literal) => {
                let (ty, value) = match *literal {
                    Literal::Boolean(value) => (JavaType::Boolean, Constant::Bool(value)),
                    Literal::Char(value) => (JavaType::Char, Constant::I16(value.cast_signed())),
                    Literal::Int(value) => (JavaType::Int, Constant::I32(value)),
                    Literal::Long(value) => (JavaType::Long, Constant::I64(value)),
                    Literal::Float(value) => (JavaType::Float, Constant::F32(value)),
                    Literal::Double(value) => (JavaType::Double, Constant::F64(value)),
                    Literal::Null => (JavaType::Null, JavaType::Null.zero()),
                    Literal::Text(ref units) => return Ok((JavaType::String, string(units))),
                };
                (ty, constant(value))
            }
            ExpressionKind::Name(path) => self.named(path, position)?,
            ExpressionKind::Member(value, name) => {
                let (ty, value) = self.expression(value)?;
                self.member(position, ty, value, name)?
            }
            ExpressionKind::Index(array, index) => {
                let mut statements = Vec::new();
                let (array, index, ty) = self.element(array, index, &mut statements)?;
                statements.extend(self.check_element(&array, &index)?);
                (ty, sequence(statements, array_get(array, index, ty)))
            }
            ExpressionKind::NewArray(ty, lengths) => self.new_array(*ty, lengths)?,
            ExpressionKind::Elements(Some(ty), elements) => {
                (*ty, self.elements(*ty, elements, position)?)
            }
            ExpressionKind::Elements(None, _) => {
                return position.semantic("`{...}` needs a variable with an array type");
            }
            ExpressionKind::Switch(switch) => self.switch_expression(position, switch, None)?,
            ExpressionKind::Call { name, .. } | ExpressionKind::MethodCall { name, .. } => {
                match self.call(source)? {
                    (Some(ty), call) => (ty, call),
                    (None, _) => {
                        return position.semantic(format!("`{name}` does not return a value"));
                    }
                }
            }
            ExpressionKind::Unary(op, operand) => {
                let (ty, operand) = self.expression(operand)?;
                unary(position, *op, ty, operand)?
            }
            ExpressionKind::Binary(op @ (BinaryOp::And | BinaryOp::Or), lhs, rhs) => {
                let lhs = Box::new(self.condition(lhs)?);
                let after = self.state.clone();
                let rhs = Box::new(self.condition(rhs)?);
                self.state = after;
                let kind = match op {
                    BinaryOp::And => hir::ExpressionKind::And(lhs, rhs),
                    _ => hir::ExpressionKind::Or(lhs, rhs),
                };
                (JavaType::Boolean, fold(expression(Type::Bool, kind)))
            }
            ExpressionKind::Binary(BinaryOp::Add, ..) => match self.joined(source)? {
                Joined::Value(ty, value) => (ty, value),
                Joined::Text(pieces) => (JavaType::String, self.text(pieces, position)?),
            },
            ExpressionKind::Binary(op, lhs, rhs) => {
                let lhs = self.expression(lhs)?;
                let rhs = self.expression(rhs)?;
                binary(position, *op, lhs, rhs)?
            }
            ExpressionKind::Assign {
                target,
                op: None,
                value,
            } => self.assignment(target, value)?,
            ExpressionKind::Assign {
                target,
                op: Some(op),
                value,
            } => self.update(target, false, |checker, ty, previous| {
                if ty == JavaType::String && *op == BinaryOp::Add {
                    let mut pieces = vec![Piece::Value(ty, previous)];
                    add_pieces(checker.joined(value)?, position, &mut pieces)?;
                    return checker.text(pieces, position);
                }
                let value = checker.expression(value)?;
                let (result, mut value) = binary(position, *op, (ty, previous), value)?;
                value.location = checker.location(position);
                Ok(convert(value, result, ty))
            })?,
            ExpressionKind::Step {
                target,
                is_increment,
                is_prefix,
            } => self.update(target, !is_prefix, |_, ty, previous| {
                if !ty.is_numeric() {
                    return position.semantic("`++` and `--` need a numeric variable");
                }
                let op = if *is_increment {
                    BinaryOp::Add
                } else {
                    BinaryOp::Subtract
                };
                let one = (JavaType::Int, constant(Constant::I32(1)));
                let (result, next) = binary(position, op, (ty, previous), one)?;
                Ok(convert(next, result, ty))
            })?,
            ExpressionKind::Cast(ty, operand) => {
                if let ExpressionKind::Switch(switch) = &operand.kind {
                    // The cast applies to each result.
                    let expected = Some(Expected::Cast(*ty));
                    return self.switch_expression(operand.position, switch, expected);
                }
                let (from, operand) = self.expression(operand)?;
                (*ty, cast(operand, from, *ty, position)?)
            }
            ExpressionKind::Conditional(condition, then_value, else_value) => {
                let condition = self.condition(condition)?;
                let before = self.state.clone();
                let (then_type, then_value) = self.expression(then_value)?;
                let after_then = std::mem::replace(&mut self.state, before);
                let (else_type, else_value) = self.expression(else_value)?;
                self.state = merge(after_then, self.state.take());
                let Some(ty) = conditional_type(
                    (then_type, integer_value(&then_value)),
                    (else_type, integer_value(&else_value)),
                ) else {
                    return position
                        .unsupported(format!("`?:` between {then_type} and {else_type}"));
                };
                let kind = hir::ExpressionKind::Conditional(
                    Box::new(condition),
                    Box::new(convert(then_value, then_type, ty)),
                    Box::new(convert(else_value, else_type, ty)),
                );
                (ty, fold(expression(ty.nir(), kind)))
            }
        };
        checked.location = self.location(position);
        Ok((ty, checked))
    }

    fn local(&self, local: LocalId) -> (JavaType, hir::Expression) {
        let Local { ty, constant, .. } = &self.locals[local.0];
        let kind = constant
            .clone()
            .unwrap_or(hir::ExpressionKind::Local(local));
        (*ty, expression(ty.nir(), kind))
    }

    /// Checks a call. The type is `None` if the method returns nothing.
    pub(crate) fn call(
        &mut self,
        source: &'a Expression,
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let position = source.position;
        let (receiver, name, arguments) = match &source.kind {
            ExpressionKind::MethodCall {
                receiver,
                name,
                arguments,
            } => (self.expression(receiver)?, name, arguments),
            ExpressionKind::Call {
                qualifier,
                name,
                arguments,
            } => {
                if self.is_standard_output(qualifier) {
                    return position
                        .semantic(format!("`System.out.{name}` does not return a value"));
                }
                let is_variable = |name: &str| {
                    self.scope.iter().any(|(other, _)| *other == name)
                        || self.find_field(self.class, name).is_some()
                };
                let class = match &qualifier[..] {
                    [] => Some(self.class),
                    [class] if !is_variable(class) => self.classes.find(class, self.class),
                    _ => None,
                };
                if let Some(class) = class {
                    return self.invoke(position, class, None, name, arguments);
                }
                if !is_variable(&qualifier[0])
                    && self.classes.find(&qualifier[0], self.class).is_none()
                {
                    let name = format!("{}.{name}", qualifier.join("."));
                    return position.unsupported(format!("the method `{name}`"));
                }
                (self.named(qualifier, position)?, name, arguments)
            }
            _ => return position.syntax("expected a method call"),
        };
        match (receiver.0, self.classes.in_library("$String")) {
            (JavaType::String, Some(class)) => {
                self.invoke(position, class, Some(receiver.1), name, arguments)
            }
            (ty @ JavaType::Array(..), _) => {
                position.unsupported(format!("the method `{name}` of {ty}"))
            }
            (ty, _) => position.semantic(format!("{ty} has no method `{name}`")),
        }
    }

    /// Checks a call of a method of a class. The methods of `String` are declared in
    /// the library with the string as their first parameter.
    fn invoke(
        &mut self,
        position: Position,
        index: ClassIndex,
        receiver: Option<hir::Expression>,
        name: &str,
        arguments: &'a [Expression],
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let classes = self.classes;
        let class = &classes.list[index.0];
        let class_name = class.source.name.trim_start_matches('$');
        let Some(overloads) = class.methods.get(name) else {
            return if class.is_library {
                position.unsupported(format!("the method `{class_name}.{name}`"))
            } else {
                position.semantic(format!("class `{class_name}` has no method `{name}`"))
            };
        };

        let has_receiver = receiver.is_some();
        let mut before = Vec::new();
        let mut types = Vec::new();
        let mut values = Vec::new();
        if let Some(receiver) = receiver {
            types.push(JavaType::String);
            values.push(self.hold(JavaType::String, receiver, &mut before));
        }
        for argument in arguments {
            let (ty, value) = self.argument(argument)?;
            types.push(ty);
            values.push(value);
        }
        let widens = |from: &[JavaType], to: &[JavaType]| {
            from.len() == to.len() && from.iter().zip(to).all(|(from, to)| from.widens_to(*to))
        };
        let applicable: Vec<_> = overloads
            .iter()
            .filter(|method| !method.is_private || index == self.class)
            .filter(|method| widens(&types, &method.parameters))
            .collect();
        // The most specific method could pass its arguments on to all others.
        let method = applicable.iter().find(|method| {
            applicable
                .iter()
                .all(|other| widens(&method.parameters, &other.parameters))
        });
        let Some(method) = method else {
            let shown = types.iter().skip(usize::from(has_receiver));
            let shown: Vec<String> = shown.map(ToString::to_string).collect();
            let call = format!("{name}({})", shown.join(", "));
            if !applicable.is_empty() {
                return position.semantic(format!("the call `{call}` is ambiguous"));
            }
            if class.is_library {
                return position.unsupported(format!("the method `{class_name}.{call}`"));
            }
            if overloads.iter().any(|method| method.is_variable) {
                return position.unsupported("calls with a variable number of arguments");
            }
            return position.semantic(format!(
                "class `{class_name}` has no accessible method that matches `{call}`"
            ));
        };
        let mut arguments: Vec<hir::Expression> = values
            .into_iter()
            .zip(types.iter().zip(&method.parameters))
            .map(|(value, (&from, &to))| convert(value, from, to))
            .collect();
        // The class is initialized, and the receiver checked, after the arguments are
        // evaluated.
        let initialization = self.initialization(index);
        if initialization.is_some() || has_receiver {
            arguments = arguments
                .into_iter()
                .zip(&method.parameters)
                .map(|(value, &ty)| self.hold(ty, value, &mut before))
                .collect();
        }
        before.extend(initialization);
        if has_receiver {
            before.push(self.check_null(&arguments[0])?);
        }
        let mut call = self.callee(index, method, arguments);
        call.location = self.location(position);
        Ok((method.result, sequence(before, call)))
    }

    /// Checks a value that is assigned to a variable of type `ty`, or used in the
    /// same way.
    pub(crate) fn assigned_expression(
        &mut self,
        source: &'a Expression,
        ty: JavaType,
    ) -> Result<hir::Expression> {
        if let ExpressionKind::Elements(None, elements) = &source.kind {
            return self.elements(ty, elements, source.position);
        }
        if let ExpressionKind::Switch(switch) = &source.kind {
            let expected = Some(Expected::Assignment(ty));
            let (_, value) = self.switch_expression(source.position, switch, expected)?;
            return Ok(value);
        }
        let (from, value) = self.expression(source)?;
        assignable(value, from, ty, source.position)
    }

    /// Checks an argument of a call. Java would convert each result of a switch to
    /// the type of the parameter, which is only known once an overload is chosen.
    fn argument(&mut self, source: &'a Expression) -> Result<(JavaType, hir::Expression)> {
        if let ExpressionKind::Switch(switch) = &source.kind {
            return self.switch_argument(source.position, switch);
        }
        self.expression(source)
    }
}
