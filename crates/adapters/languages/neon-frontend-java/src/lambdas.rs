//! Checks lambda expressions, method references and classes within methods, and how they use the
//! variables around them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use neon_hir::{self as hir, LocalId};
use neon_nir::FieldIndex;

use crate::ast::{
    self, Expression, ExpressionKind, Lambda, LambdaBody, Literal, MethodReference, Qualifier,
    Statement, StatementKind,
};
use crate::calls::Given;
use crate::check::{MethodChecker, Name, Receiver, Result};
use crate::classes::{Class, ClassIndex, Classes, Code, LambdaClass, Method, OBJECT_CLASS};
use crate::error::Position;
use crate::generics::{Context, Side, member_type};
use crate::types::{ClassType, JavaType, OBJECT, intern_types};
use crate::values::{as_type, constant, convert, expression, sequence};

/// A variable of the code around a lambda expression or a class within a method.
#[derive(Clone)]
pub(crate) struct Outer {
    /// What it is there.
    source: Name,
    name: String,
    ty: JavaType,
    constant: Option<hir::ExpressionKind>,
    is_assigned: bool,
    /// Whether it was assigned more than once, so that it cannot be used.
    is_changed: bool,
    /// Whether it belongs to code of another class. Then members of this one hide it.
    pub(crate) crosses_class: bool,
}

/// The connection to the code around a lambda expression or a class within a method.
#[derive(Default)]
pub(crate) struct Surrounding {
    pub(crate) outers: Vec<Outer>,
    /// The position of `this` in `outers`, if it is that of the code around.
    this: Option<usize>,
    /// The variable that holds the object with the copies, for a lambda expression.
    closure: Option<LocalId>,
    /// For code of a class within a method, that class and the number of the type for the copies.
    environment: Option<(ClassIndex, usize)>,
    /// What the fields hold, as positions in `outers`. The methods of a class share this.
    captured: Rc<RefCell<Vec<usize>>>,
    /// The variables for the fields that this code uses, by their positions.
    loaded: Vec<(usize, LocalId)>,
    /// The variables by the positions in `outers`.
    locals: HashMap<usize, LocalId>,
}

/// What a functional interface asks for.
pub(crate) struct FunctionType {
    interface: ClassIndex,
    method: (ClassIndex, usize),
    pub(crate) parameters: Vec<JavaType>,
    pub(crate) result: Returned,
}

#[derive(Clone, Copy)]
pub(crate) enum Returned {
    Nothing,
    Type(JavaType),
    /// A type that has to be inferred from the function.
    Open(JavaType),
}

/// Whether a lambda expression or the like only gets its type from where it is used.
pub(crate) fn needs_target(source: &Expression) -> bool {
    match &source.kind {
        ExpressionKind::Lambda(_) | ExpressionKind::MethodReference(_) => true,
        ExpressionKind::Conditional(_, left, right) => needs_target(left) || needs_target(right),
        _ => false,
    }
}

/// Whether statements return a value, or `None` if they return nothing.
fn returns_value(statements: &[Statement]) -> Option<bool> {
    let first = |bodies: &[&Statement]| {
        bodies
            .iter()
            .find_map(|statement| returns_value(std::slice::from_ref(*statement)))
    };
    statements
        .iter()
        .find_map(|statement| match &statement.kind {
            StatementKind::Return(value) => Some(value.is_some()),
            StatementKind::Block(statements) => returns_value(statements),
            StatementKind::If {
                then_body,
                else_body,
                ..
            } => first(&[&**then_body]).or_else(|| first(&[&**else_body.as_ref()?])),
            StatementKind::Loop(statement) => first(&[&statement.body]),
            StatementKind::ForEach(statement) => first(&[&statement.body]),
            StatementKind::Switch(switch) => {
                let mut cases = switch.cases.iter();
                cases.find_map(|case| returns_value(&case.body))
            }
            StatementKind::Try(statement) => {
                let catches = statement.catches.iter().map(|catch| &catch.body);
                let mut bodies = [&statement.body]
                    .into_iter()
                    .chain(catches)
                    .chain(&statement.finally);
                bodies.find_map(|body| returns_value(body))
            }
            _ => None,
        })
}

/// Whether an anonymous class implements an interface rather than extending a class.
fn superclass_is_interface(class: &Class<'_>) -> bool {
    class.supertypes.len() > 1
}

/// Whether an expression can stand on its own, so that its value can be ignored.
/// Whether the body of a loop contains a `break`, except in other loops.
fn leaves_loop(body: &Statement) -> bool {
    match &body.kind {
        StatementKind::Break(_) => true,
        StatementKind::Block(statements) => statements.iter().any(leaves_loop),
        StatementKind::If {
            then_body,
            else_body,
            ..
        } => leaves_loop(then_body) || else_body.as_ref().is_some_and(|body| leaves_loop(body)),
        StatementKind::Try(statement) => {
            let catches = statement.catches.iter().map(|catch| &catch.body);
            let bodies = [&statement.body].into_iter().chain(catches);
            let mut statements = bodies.chain(&statement.finally).flatten();
            statements.any(leaves_loop)
        }
        _ => false,
    }
}

/// Whether the end of statements can be reached, judging by their form as Java does.
fn ends_normally(statements: &[Statement]) -> bool {
    let is_true = |condition: &Option<Expression>| {
        condition.as_ref().is_none_or(|condition| {
            matches!(
                condition.kind,
                ExpressionKind::Literal(Literal::Boolean(true))
            )
        })
    };
    let Some(last) = statements.last() else {
        return true;
    };
    match &last.kind {
        StatementKind::Throw(_) | StatementKind::Return(_) => false,
        StatementKind::Block(statements) => ends_normally(statements),
        StatementKind::If {
            then_body,
            else_body: Some(else_body),
            ..
        } => [then_body, else_body]
            .iter()
            .any(|body| ends_normally(std::slice::from_ref(&***body))),
        StatementKind::Loop(statement) => {
            !is_true(&statement.condition) || leaves_loop(&statement.body)
        }
        StatementKind::Try(statement) => {
            let finally = statement.finally.as_deref();
            let is_blocked = finally.is_some_and(|finally| !ends_normally(finally));
            let mut catches = statement.catches.iter();
            !is_blocked
                && (ends_normally(&statement.body)
                    || catches.any(|catch| ends_normally(&catch.body)))
        }
        _ => true,
    }
}

fn is_statement(expression: &Expression) -> bool {
    matches!(
        expression.kind,
        ExpressionKind::Assign { .. }
            | ExpressionKind::Step { .. }
            | ExpressionKind::Call { .. }
            | ExpressionKind::MethodCall { .. }
            | ExpressionKind::SuperCall { .. }
            | ExpressionKind::New(..)
            | ExpressionKind::NewAnonymous { .. }
            | ExpressionKind::QualifiedNew { .. }
    )
}

impl<'c, 'a> MethodChecker<'c, 'a> {
    // Variables of the code around

    /// Creates a checker for code within this one: a lambda expression, or a method of an
    /// anonymous class if `class` is a different one.
    fn inner(&self, class: ClassIndex) -> Self {
        let crosses_class = class != self.class;
        let mut surrounding = Surrounding::default();
        let mut inner = Self::new(self.classes, class);
        for &(name, entry) in &self.scope {
            let is_hidden = self.visible(name).is_none_or(|visible| visible != entry);
            if is_hidden {
                continue;
            }
            let entry = match entry {
                Name::Local(local) => {
                    let info = &self.locals[local.0];
                    surrounding.outers.push(Outer {
                        source: entry,
                        name: name.to_owned(),
                        ty: info.ty,
                        constant: info.constant.clone(),
                        is_assigned: self.is_certain(local),
                        is_changed: info.is_changed,
                        crosses_class,
                    });
                    Name::Outer(surrounding.outers.len() - 1)
                }
                Name::Outer(index) => {
                    let outer = self.surrounding.outers[index].clone();
                    surrounding.outers.push(Outer {
                        source: entry,
                        crosses_class: crosses_class || outer.crosses_class,
                        ..outer
                    });
                    Name::Outer(surrounding.outers.len() - 1)
                }
                Name::This | Name::BeingDeclared => entry,
            };
            inner.scope.push((name, entry));
        }
        if self.this.is_some() && !crosses_class {
            surrounding.outers.push(Outer {
                source: Name::This,
                name: "this".to_owned(),
                ty: self.classes.class_type(self.class),
                constant: None,
                is_assigned: true,
                is_changed: false,
                crosses_class,
            });
            surrounding.this = Some(surrounding.outers.len() - 1);
        }
        if !crosses_class {
            inner.pending = self.pending;
            inner.is_creating = self.is_creating;
            inner.variables.clone_from(&self.variables);
        }
        inner.method_name = self.method_name;
        inner.surrounding = surrounding;
        inner
    }

    /// Returns the variable that holds the copy of one from the code around.
    pub(crate) fn capture(&mut self, index: usize, position: Position) -> Result<LocalId> {
        if let Some(&local) = self.surrounding.locals.get(&index) {
            // It is loaded at the start, wherever it is used first.
            self.assign(local);
            return Ok(local);
        }
        let outer = self.surrounding.outers[index].clone();
        if !outer.is_assigned {
            return position.semantic(format!(
                "variable `{}` might not have been assigned",
                outer.name
            ));
        }
        if outer.is_changed {
            return position.semantic(format!(
                "variable `{}` changes, so it cannot be used in a lambda expression or a class within the method",
                outer.name
            ));
        }
        if self.surrounding.environment.is_some()
            && self.object.is_none()
            && outer.constant.is_none()
        {
            return position.semantic(format!(
                "static code cannot use the variable `{}`",
                outer.name
            ));
        }
        let local = self.new_local(&outer.name, outer.ty, true);
        self.assign(local);
        self.surrounding.locals.insert(index, local);
        if outer.constant.is_some() {
            self.locals[local.0].constant = outer.constant;
            return Ok(local);
        }
        let mut captured = self.surrounding.captured.borrow_mut();
        let field = captured.iter().position(|&other| other == index);
        let field = field.unwrap_or_else(|| {
            captured.push(index);
            captured.len() - 1
        });
        drop(captured);
        self.surrounding.loaded.push((field, local));
        Ok(local)
    }

    /// Creates the statements that load the copies which this code uses, for its start.
    pub(crate) fn load_captured(&mut self) -> Vec<hir::Statement> {
        let mut statements = Vec::new();
        let loaded = std::mem::take(&mut self.surrounding.loaded);
        if loaded.is_empty() {
            return statements;
        }
        let object = match (self.surrounding.closure, self.surrounding.environment) {
            (Some(closure), _) => Some(self.local(closure).1),
            (None, Some((class, number))) => {
                let ty = self.classes.lambda_type(number);
                let environment = self.own_environment(class);
                environment.map(|value| self.hold(ty, as_type(value, ty), &mut statements))
            }
            _ => None,
        };
        let Some(object) = object else {
            return statements;
        };
        for (field, local) in loaded {
            let ty = self.locals[local.0].ty;
            let field = FieldIndex::from_raw(u32::try_from(field).unwrap_or(u32::MAX));
            let kind = hir::ExpressionKind::GetField(Box::new(object.clone()), field);
            let value = expression(ty.nir(), kind);
            statements.push(hir::Statement::Declare(local, Some(value)));
        }
        statements
    }

    /// Returns the values to copy into a new object of an inner function or class.
    fn captured_values(
        &mut self,
        outers: &[Outer],
        captured: &[usize],
        position: Position,
    ) -> Result<Vec<(JavaType, hir::Expression)>> {
        let mut values = Vec::new();
        for &index in captured {
            let outer = &outers[index];
            let value = match outer.source {
                Name::Local(local) => {
                    self.locals[local.0].is_captured = true;
                    self.local(local).1
                }
                Name::Outer(index) => {
                    let local = self.capture(index, position)?;
                    self.local(local).1
                }
                Name::This | Name::BeingDeclared => self.this(position)?,
            };
            values.push((outer.ty, value));
        }
        Ok(values)
    }

    /// Creates an object of a class and fills the fields for copies.
    fn closure_object(
        &mut self,
        ty: JavaType,
        values: Vec<(JavaType, hir::Expression)>,
        statements: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let object = expression(ty.nir(), hir::ExpressionKind::NewObject(ty.heap_type()));
        let object = self.hold(ty, object, statements);
        for (index, (ty, value)) in (0..).zip(values) {
            let field = FieldIndex::from_raw(index);
            let kind =
                hir::ExpressionKind::SetField(Box::new(object.clone()), field, Box::new(value));
            statements.push(hir::Statement::Expression(expression(ty.nir(), kind)));
        }
        object
    }

    /// Goes from an object of a class to the one of the class around it, if it has one.
    fn step_out(
        &self,
        class: ClassIndex,
        object: hir::Expression,
    ) -> Option<(ClassIndex, hir::Expression)> {
        let info = &self.classes.list[class.0];
        let (field, outer) = (info.outer_field?, info.outer?);
        let object = as_type(object, self.classes.raw_type(class));
        let kind = hir::ExpressionKind::GetField(Box::new(object), field);
        Some((outer, expression(self.classes.raw_type(outer).nir(), kind)))
    }

    /// Goes outwards from an object until there is one of a class or its subclasses.
    fn find_outwards(
        &self,
        mut class: ClassIndex,
        mut object: hir::Expression,
        wanted: ClassIndex,
    ) -> Option<(ClassIndex, hir::Expression)> {
        while !self.classes.is_subclass(class, wanted) {
            (class, object) = self.step_out(class, object)?;
        }
        Some((class, object))
    }

    /// Returns the object of a class around this one, if there is one and it is not `this`.
    pub(crate) fn outer_object(&self, class: ClassIndex) -> Option<(JavaType, hir::Expression)> {
        let object = self.local(self.object?).1;
        let (outer, object) = self.step_out(self.class, object)?;
        let (found, object) = self.find_outwards(outer, object, class)?;
        Some((self.classes.class_type(found), object))
    }

    /// Returns the copies of variables that an object around this code has, for a class within a
    /// method.
    fn own_environment(&self, class: ClassIndex) -> Option<hir::Expression> {
        let object = self.local(self.object?).1;
        let (_, object) = self.find_outwards(self.class, object, class)?;
        let field = self.classes.list[class.0].environment_field?;
        let object = as_type(object, self.classes.raw_type(class));
        let kind = hir::ExpressionKind::GetField(Box::new(object), field);
        Some(expression(OBJECT.nir(), kind))
    }

    /// Whether a class between this code and the method around it has a field of a name, which
    /// hides the variables there.
    pub(crate) fn has_own_field(&self, name: &str) -> bool {
        let last = self.surrounding.environment.map(|(class, _)| class);
        let mut current = Some(self.class);
        while let Some(class) = current {
            if self.classes.find_field(class, name).is_some() {
                return true;
            }
            if last.is_none_or(|last| last == class) {
                return false;
            }
            current = self.classes.list[class.0].outer;
        }
        false
    }

    /// Fills the hidden fields of a new object: the one around it for inner classes, and the
    /// variables that classes within methods use. Both can be given.
    pub(crate) fn link(
        &mut self,
        position: Position,
        class: ClassIndex,
        object: &hir::Expression,
        (mut given_outer, mut given_environment): (
            Option<hir::Expression>,
            Option<hir::Expression>,
        ),
        statements: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let classes = self.classes;
        let created = class;
        let mut current = Some(class);
        // Superclasses can be inner classes as well, perhaps of other classes.
        let mut last: Option<(ClassIndex, hir::Expression)> = None;
        while let Some(class) = current {
            let info = &classes.list[class.0];
            let mut set = |field, ty: JavaType, value| {
                let object = as_type(object.clone(), classes.raw_type(class));
                let value = Box::new(as_type(value, ty));
                let kind = hir::ExpressionKind::SetField(Box::new(object), field, value);
                statements.push(hir::Statement::Expression(expression(ty.nir(), kind)));
            };
            if let (Some(field), Some(outer)) = (info.outer_field, info.outer) {
                let given = given_outer.take();
                let found = if class != created {
                    // The class around a superclass is found from the subclass, not from here.
                    let last = last.take();
                    last.and_then(|(class, object)| self.find_outwards(class, object, outer))
                        .map(|(_, value)| value)
                } else if let Some(this) =
                    self.this.filter(|_| classes.is_subclass(self.class, outer))
                {
                    Some(self.local(this).1)
                } else if info.source.is_in_method() && outer == self.class {
                    // Before the superclass is initialized, the class cannot use this object
                    // itself, but those around it.
                    self.object.map(|object| self.local(object).1)
                } else {
                    self.outer_object(outer).map(|(_, value)| value)
                };
                let Some(value) = given.or(found) else {
                    return position.semantic(format!(
                        "`{}` needs an object of `{}`, but there is none here",
                        info.name, classes.list[outer.0].name
                    ));
                };
                set(field, classes.raw_type(outer), value.clone());
                last = Some((outer, value));
            }
            if let Some(field) = info.environment_field {
                let value = match given_environment.take() {
                    Some(value) => value,
                    None => self.environment_of(class, position)?,
                };
                set(field, OBJECT, value);
            }
            current = info.superclass;
        }
        Ok(())
    }

    /// Returns the variables that a class within a method uses, for creating another object of it.
    fn environment_of(&mut self, class: ClassIndex, position: Position) -> Result<hir::Expression> {
        if let Some(environment) = self.own_environment(class) {
            return Ok(environment);
        }
        match self.visible(&self.classes.list[class.0].source.environment) {
            Some(Name::Local(local)) => Ok(self.local(local).1),
            Some(Name::Outer(outer)) => {
                let local = self.capture(outer, position)?;
                Ok(self.local(local).1)
            }
            _ => position.unsupported("using a class within a method here"),
        }
    }

    /// Checks `outer.new Inner(...)`.
    pub(crate) fn qualified_new(
        &mut self,
        position: Position,
        outer: &'a Expression,
        name: &ast::TypeName,
        arguments: &'a [Expression],
    ) -> Result<(JavaType, hir::Expression)> {
        let (ty, value) = self.expression(outer)?;
        let classes = self.classes;
        let mut statements = Vec::new();
        let (JavaType::Class(outer_type), ast::BaseType::Class(path)) = (ty, &name.base) else {
            return position.semantic(format!("{ty} has no inner classes"));
        };
        let found = classes.find_member(ClassIndex(outer_type.index as usize), &path[0]);
        let Some(class) = found.filter(|class| classes.list[class.0].outer_field.is_some()) else {
            return position.semantic(format!("{ty} has no inner class `{}`", path.join(".")));
        };
        let info = &classes.list[class.0];
        let own_count = info.source.type_parameters.len();
        let mut type_arguments = Vec::new();
        for argument in name.arguments.iter().flatten() {
            let ast::TypeArgument::Type(name) = argument else {
                return position.semantic("a wildcard cannot be used here");
            };
            type_arguments.push(self.resolve(name)?);
        }
        let number = info.outer.and_then(|outer| u32::try_from(outer.0).ok());
        if let Some(found) = number.and_then(|number| ty.as_super(number)) {
            type_arguments.extend(found.arguments);
        }
        let is_diamond = name.arguments.as_ref().is_some_and(Vec::is_empty) && own_count > 0;
        let mut inner_type = classes.raw_type(class);
        if let JavaType::Class(inner) = &mut inner_type
            && type_arguments.len() == info.parameters.len()
        {
            inner.arguments = intern_types(&type_arguments);
        }
        let value = self.hold(ty, value, &mut statements);
        statements.push(self.check_null(&value)?);
        let given = Given::Sources(arguments);
        let inferred_for = is_diamond.then_some(Context::Unknown);
        let (ty, value) = self.create(position, inner_type, given, inferred_for, Some(value))?;
        Ok((ty, sequence(statements, value)))
    }

    /// Returns the object that has a field which is used by its name alone, if that is not the
    /// one of this code.
    pub(crate) fn object_with_field(&self, name: &str) -> Option<(JavaType, hir::Expression)> {
        if self.visible(name).is_some() {
            return None;
        }
        let (class, field) = self.find_visible_field(name)?;
        let is_own = self.this.is_some() && self.classes.is_subclass(self.class, class);
        if is_own || self.classes.list[class.0].fields[field].member.is_none() {
            return None;
        }
        self.outer_object(class)
    }

    /// Checks `Outer.this`.
    pub(crate) fn outer_this(
        &mut self,
        path: &[String],
        position: Position,
    ) -> Result<(JavaType, hir::Expression)> {
        let class = match self.classes.find_path(path, self.class) {
            Some((class, count)) if count == path.len() => class,
            _ => return position.semantic(format!("`{}` is not a class", path.join("."))),
        };
        if class == self.class {
            return Ok((self.classes.class_type(class), self.this(position)?));
        }
        let mut current = self.class;
        let mut object = self.object.map(|object| self.local(object).1);
        while let Some(value) = object.take() {
            if current == class {
                return Ok((self.classes.class_type(class), value));
            }
            if let Some((outer, value)) = self.step_out(current, value) {
                current = outer;
                object = Some(value);
            }
        }
        position.semantic(format!("there is no object of `{}` here", path.join(".")))
    }

    // Functional interfaces

    /// Finds out what a type asks of a function, or `None` if it is not a functional interface.
    pub(crate) fn function_type(&self, target: JavaType) -> Option<FunctionType> {
        let JavaType::Class(class) = target else {
            return None;
        };
        let interface = ClassIndex(class.index as usize);
        let method = self.classes.functional_method(interface)?;
        // Functions take and return the types that wildcards are bounded by.
        let without_wildcard = |ty: &JavaType| match ty {
            JavaType::Wildcard(bound, _) => **bound,
            _ => *ty,
        };
        let arguments: Vec<_> = class.arguments.iter().map(without_wildcard).collect();
        let target = JavaType::Class(ClassType {
            arguments: intern_types(&arguments),
            ..class
        });
        let number = u32::try_from(method.0.0).ok()?;
        let info = self.classes.method(method);
        let view = |ty: JavaType| member_type(target, number, ty, Side::Out);
        Some(FunctionType {
            interface,
            method,
            parameters: info.parameters.iter().map(|&ty| view(ty)).collect(),
            result: info
                .result
                .map_or(Returned::Nothing, |ty| Returned::Type(view(ty))),
        })
    }

    /// The type of simple expressions, without checking them. Returns `None` if it is not clear.
    fn type_of(&self, source: &Expression) -> Option<JavaType> {
        match &source.kind {
            ExpressionKind::This => Some(self.classes.class_type(self.class)),
            ExpressionKind::New(name, _) => self.resolve(name).ok(),
            ExpressionKind::Literal(Literal::Text(_)) => Some(JavaType::String),
            ExpressionKind::Name(path) => self.type_of_name(path),
            ExpressionKind::Call { .. } | ExpressionKind::MethodCall { .. } => {
                self.result_of(source)?
            }
            _ => None,
        }
    }

    fn type_of_name(&self, path: &[String]) -> Option<JavaType> {
        let (first, rest) = path.split_first()?;
        let field =
            |(class, field): (ClassIndex, usize)| self.classes.list[class.0].fields[field].ty;
        let mut ty = match self.visible(first) {
            Some(Name::Local(local)) => self.locals[local.0].ty,
            Some(Name::Outer(outer)) => self.surrounding.outers[outer].ty,
            Some(_) => return None,
            None => field(self.find_visible_field(first)?),
        };
        for name in rest {
            let JavaType::Class(class) = ty else {
                return None;
            };
            let found = self
                .classes
                .find_field(ClassIndex(class.index as usize), name)?;
            ty = member_type(ty, u32::try_from(found.0.0).ok()?, field(found), Side::Out);
        }
        Some(ty)
    }

    /// What methods of a name return, if all that take this many arguments return the same.
    fn result_of_methods(
        &self,
        receiver: JavaType,
        name: &str,
        count: usize,
    ) -> Option<Option<JavaType>> {
        let JavaType::Class(class) = self.with_method(receiver, name) else {
            return None;
        };
        let class = ClassIndex(class.index as usize);
        let methods = self.classes.methods(class, name).into_iter();
        let mut results = methods.filter_map(|(class, index)| {
            let method = self.classes.method((class, index));
            let number = u32::try_from(class.0).ok()?;
            let is_suitable = method.parameters.len() == count || method.is_variable;
            is_suitable.then(|| {
                let view = |ty| member_type(receiver, number, ty, Side::Out);
                method.result.map(view)
            })
        });
        let first = results.next()?;
        results.all(|other| other == first).then_some(first)
    }

    /// What a call returns, if that is clear without checking it.
    fn result_of(&self, source: &Expression) -> Option<Option<JavaType>> {
        match &source.kind {
            ExpressionKind::Call {
                qualifier,
                name,
                arguments,
                ..
            } => {
                if self.is_standard_output(qualifier, name) {
                    return Some(None);
                }
                let receiver = if qualifier.is_empty() {
                    self.classes.class_type(self.find_visible_method(name))
                } else if let Some(ty) = self.type_of_name(qualifier) {
                    ty
                } else {
                    let (class, count) = self.classes.find_path(qualifier, self.class)?;
                    (count == qualifier.len()).then(|| self.classes.class_type(class))?
                };
                self.result_of_methods(receiver, name, arguments.len())
            }
            ExpressionKind::MethodCall {
                receiver,
                name,
                arguments,
                ..
            } => self.result_of_methods(self.type_of(receiver)?, name, arguments.len()),
            _ => None,
        }
    }

    /// Whether an expression certainly has no value.
    fn is_void(&self, source: &Expression) -> bool {
        matches!(self.result_of(source), Some(None))
    }

    /// Whether a method reference that takes this many arguments certainly returns nothing.
    fn is_void_reference(&self, reference: &MethodReference, count: usize) -> bool {
        let Some(name) = &reference.name else {
            return false;
        };
        let result = match &reference.qualifier {
            Qualifier::Expression(source) => match (&source.kind, self.type_of(source)) {
                (ExpressionKind::Name(path), _) if self.is_standard_output(path, name) => {
                    return true;
                }
                (_, Some(ty)) => self.result_of_methods(ty, name, count),
                (ExpressionKind::Name(path), None) => {
                    let class = self.classes.find_path(path, self.class);
                    class
                        .filter(|(_, count)| *count == path.len())
                        .and_then(|(class, _)| {
                            let ty = self.classes.class_type(class);
                            let of = |count| self.result_of_methods(ty, name, count);
                            // Either the class has a static method, or the first argument is
                            // the object.
                            of(count).or_else(|| of(count.checked_sub(1)?))
                        })
                }
                _ => None,
            },
            _ => None,
        };
        matches!(result, Some(None))
    }

    /// Whether a function could be passed to a parameter, judging by its form alone.
    pub(crate) fn fits(&self, source: &Expression, parameter: JavaType) -> bool {
        // It is not known yet what the type variable stands for.
        if let JavaType::Variable(_) = parameter {
            return true;
        }
        match &source.kind {
            ExpressionKind::Lambda(lambda) => {
                let Some(function) = self.function_type(parameter) else {
                    return false;
                };
                let returns = !matches!(function.result, Returned::Nothing);
                function.parameters.len() == lambda.parameters.len()
                    && match &lambda.body {
                        LambdaBody::Expression(body) if returns => !self.is_void(body),
                        LambdaBody::Expression(body) => is_statement(body),
                        LambdaBody::Block(body) => match returns_value(body) {
                            Some(returns_value) => returns_value == returns,
                            // It cannot end normally if it has to return something.
                            None => !returns || !ends_normally(body),
                        },
                    }
            }
            ExpressionKind::MethodReference(reference) => {
                let function = self.function_type(parameter);
                function.is_some_and(|function| {
                    let count = function.parameters.len();
                    let returns = !matches!(function.result, Returned::Nothing);
                    self.reference_takes(reference, count)
                        && !(returns && self.is_void_reference(reference, count))
                })
            }
            ExpressionKind::Conditional(_, left, right) => {
                self.fits(left, parameter) && self.fits(right, parameter)
            }
            _ => true,
        }
    }

    /// Whether a method reference could take this many arguments, as far as that is known without
    /// evaluating the object in front of it.
    fn reference_takes(&self, reference: &MethodReference, count: usize) -> bool {
        let takes = |method: &Method<'_>, count: usize| {
            let parameters = method.parameters.len();
            parameters == count || (method.is_variable && parameters <= count + 1)
        };
        let (ty, is_object) = match &reference.qualifier {
            Qualifier::Expression(source) => match (&source.kind, self.named_type(source)) {
                (_, Some(ty)) => (ty, false),
                (ExpressionKind::This, None) => (self.classes.raw_type(self.class), true),
                _ => return true,
            },
            Qualifier::Type(name) => match self.resolve(name) {
                Ok(ty) => (ty, false),
                Err(_) => return true,
            },
            Qualifier::Super => return true,
        };
        let class = match (ty, &reference.name) {
            (JavaType::Class(class), _) => ClassIndex(class.index as usize),
            (JavaType::String, Some(name)) => {
                // These are declared with the string as their first parameter.
                let has = |class| {
                    let class = self.classes.in_library(class);
                    class.is_some_and(|class| {
                        let methods = self.classes.methods(class, name);
                        methods
                            .into_iter()
                            .any(|method| takes(self.classes.method(method), count))
                    })
                };
                return has("$String") || has("String");
            }
            (JavaType::Array(..), None) => return count == 1,
            _ => return true,
        };
        let Some(name) = &reference.name else {
            let mut constructors = self.classes.list[class.0].constructors.iter();
            return constructors.any(|constructor| takes(constructor, count));
        };
        let mut methods = self.classes.methods(class, name).into_iter();
        methods.any(|method| {
            let method = self.classes.method(method);
            if is_object || method.is_static {
                takes(method, count)
            } else {
                // The first argument is the object.
                count
                    .checked_sub(1)
                    .is_some_and(|count| takes(method, count))
            }
        })
    }

    /// Checks a function that is assigned to a variable of type `ty`, or used like that.
    pub(crate) fn function(
        &mut self,
        source: &'a Expression,
        ty: JavaType,
    ) -> Result<hir::Expression> {
        let Some(function) = self.function_type(ty) else {
            return source.position.semantic(format!(
                "{ty} is not an interface with a single abstract method, which a function needs"
            ));
        };
        Ok(self.function_object(source, &function)?.1)
    }

    /// Checks a lambda expression or method reference. Returns the type of its result, if that
    /// was open, and an object that implements the interface.
    pub(crate) fn function_object(
        &mut self,
        source: &'a Expression,
        function: &FunctionType,
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let position = source.position;
        let mut statements = Vec::new();
        let mut inner = self.inner(self.class);
        let number = self.classes.new_lambda(self.class, function.interface);
        let ty = self.classes.lambda_type(number);
        inner.surrounding.closure = Some(inner.new_local("lambda", ty, true));

        let method = self.classes.method(function.method);
        let mut arguments = Vec::new();
        for &ty in &method.parameters {
            let local = inner.new_local("argument", ty, true);
            arguments.push(expression(ty.nir(), hir::ExpressionKind::Local(local)));
        }
        let parameter_count = inner.hir_locals.len();
        if let Some(this) = inner.surrounding.this {
            inner.this = Some(inner.capture(this, position)?);
            inner.object = inner.this;
        }
        inner.returned = method.result.map(JavaType::erased);
        let arguments = arguments.into_iter().zip(&method.parameters);
        let arguments: Vec<_> = arguments
            .zip(&function.parameters)
            .map(|((value, &declared), &ty)| inner.refine(value, declared, ty))
            .collect();

        let mut body = match &source.kind {
            ExpressionKind::Lambda(lambda) => {
                inner.lambda_body(position, lambda, function, arguments)?
            }
            ExpressionKind::MethodReference(reference) => {
                let bound = self.bound_receiver(reference, &mut statements)?;
                if let Some((ty, local)) = bound {
                    inner.surrounding.outers.push(Outer {
                        source: Name::Local(local),
                        name: "receiver".to_owned(),
                        ty,
                        constant: None,
                        is_assigned: true,
                        is_changed: false,
                        crosses_class: false,
                    });
                }
                inner.reference_body(position, reference, function, bound.is_some(), arguments)?
            }
            _ => return position.syntax("expected a function"),
        };
        inner.check_thrown(&method.throws)?;
        inner.declare_pattern_variables(&mut body);
        for (index, statement) in inner.load_captured().into_iter().enumerate() {
            body.insert(index, statement);
        }

        let result = match (function.result, inner.open_results.take()) {
            (Returned::Open(_), Some(types)) => {
                let mut types = types.into_iter();
                types.try_fold(JavaType::Null, JavaType::common)
            }
            _ => None,
        };
        let captured = inner.surrounding.captured.take();
        let values = self.captured_values(&inner.surrounding.outers, &captured, position)?;
        let is_traced = matches!(source.kind, ExpressionKind::Lambda(_));
        let class = &self.classes.list[self.class.0];
        let compiled = hir::Function {
            name: format!("{}.<lambda {number}>", class.name),
            parameter_count,
            locals: inner.hir_locals,
            result: method.result.map(JavaType::nir),
            is_traced: is_traced && !class.is_library,
            is_uninterrupted: false,
            body,
        };
        let index = self.classes.request(self.class, Code::Lambda(number));
        self.classes.keep(index, compiled);
        self.classes.finish_lambda(
            number,
            LambdaClass {
                class: self.class,
                interface: function.interface,
                method: function.method,
                fields: values.iter().map(|&(ty, _)| ty).collect(),
                function: Some(index),
                trace_name: match &source.kind {
                    ExpressionKind::Lambda(lambda) => {
                        format!("lambda${}${}", self.method_name, lambda.number)
                    }
                    _ => String::new(),
                },
            },
        );
        let object = self.closure_object(ty, values, &mut statements);
        let object = as_type(object, self.classes.raw_type(function.interface));
        let mut object = sequence(statements, object);
        object.location = self.location(position);
        Ok((result, object))
    }

    fn lambda_body(
        &mut self,
        position: Position,
        lambda: &'a Lambda,
        function: &FunctionType,
        arguments: Vec<hir::Expression>,
    ) -> Result<Vec<hir::Statement>> {
        let interface = &self.classes.list[function.interface.0].name;
        if lambda.parameters.len() != arguments.len() {
            return position.semantic(format!(
                "a function for `{interface}` takes {} arguments",
                arguments.len()
            ));
        }
        let mut body = Vec::new();
        let types = function.parameters.iter();
        for (parameter, (value, &ty)) in lambda
            .parameters
            .iter()
            .zip(arguments.into_iter().zip(types))
        {
            if let Some(name) = &parameter.ty {
                let own = self.resolve(name)?;
                if own != ty {
                    return name.position.semantic(format!(
                        "this parameter of a function for `{interface}` has the type {ty}, not {own}"
                    ));
                }
            }
            let local =
                self.declare(&parameter.name, parameter.position, ty, parameter.is_final)?;
            self.assign(local);
            body.push(hir::Statement::Declare(local, Some(value)));
        }
        match function.result {
            Returned::Nothing => {}
            Returned::Type(ty) => self.result = Some(ty),
            Returned::Open(ty) => {
                self.result = Some(ty);
                self.open_results = Some(Vec::new());
            }
        }
        match (&lambda.body, function.result) {
            (LambdaBody::Expression(value), Returned::Nothing) => {
                if !is_statement(value) {
                    return value.position.semantic(format!(
                        "a function for `{interface}` returns nothing, so this must be a statement"
                    ));
                }
                body.extend(self.expression_statement(value)?);
            }
            (LambdaBody::Expression(value), _) => {
                let value = self.returned_value(value)?;
                body.push(hir::Statement::Return(Some(value)));
            }
            (LambdaBody::Block(statements), result) => {
                body.extend(self.block(statements)?);
                if self.state.is_some() && !matches!(result, Returned::Nothing) {
                    return position
                        .semantic("this function does not return a value on every path");
                }
            }
        }
        Ok(body)
    }

    /// Checks a value that the code returns, and converts it to the type that callers get.
    pub(crate) fn returned_value(&mut self, source: &'a Expression) -> Result<hir::Expression> {
        let value = if self.open_results.is_some() {
            if needs_target(source) {
                return source
                    .position
                    .unsupported("functions whose type has to be inferred");
            }
            let (ty, value) = self.argument(source)?;
            self.open_result(ty, value)
        } else {
            let ty = self.result.unwrap_or(OBJECT);
            self.assigned_expression(source, ty)?
        };
        Ok(match self.returned {
            Some(ty) => as_type(value, ty),
            None => value,
        })
    }

    /// Remembers the type of a result that has to be inferred. The value becomes an object.
    fn open_result(&mut self, ty: JavaType, value: hir::Expression) -> hir::Expression {
        let boxed = ty.boxed().unwrap_or(ty);
        if let Some(results) = &mut self.open_results {
            results.push(boxed);
        }
        if ty == JavaType::Null {
            return convert(value, ty, self.returned.unwrap_or(OBJECT));
        }
        self.adapt(value, ty, boxed)
    }

    // Method references

    /// Evaluates the object of a reference such as `object::method`, which happens only once.
    /// Returns nothing if a class is named instead.
    fn bound_receiver(
        &mut self,
        reference: &'a MethodReference,
        statements: &mut Vec<hir::Statement>,
    ) -> Result<Option<(JavaType, LocalId)>> {
        let Qualifier::Expression(source) = &reference.qualifier else {
            return Ok(None);
        };
        if self.named_type(source).is_some() {
            return Ok(None);
        }
        if let ExpressionKind::Name(path) = &source.kind
            && self.is_standard_output(path, reference.name.as_deref().unwrap_or_default())
        {
            return Ok(None);
        }
        let (ty, value) = self.expression(source)?;
        if !ty.is_reference() {
            return source.position.semantic(format!("{ty} has no methods"));
        }
        let value = self.hold(ty, value, statements);
        statements.push(self.check_null(&value)?);
        match value.kind {
            hir::ExpressionKind::Local(local) => Ok(Some((ty, local))),
            _ => Ok(None),
        }
    }

    /// The type that an expression names, if it is not a value.
    pub(crate) fn named_type(&self, source: &Expression) -> Option<JavaType> {
        let ExpressionKind::Name(path) = &source.kind else {
            return None;
        };
        if self.visible(&path[0]).is_some() || self.find_visible_field(&path[0]).is_some() {
            return None;
        }
        if *path == ["String"] {
            return Some(JavaType::String);
        }
        let (class, count) = self.classes.find_path(path, self.class)?;
        (count == path.len()).then(|| self.classes.raw_type(class))
    }

    /// The class that a reference names, for one of its methods that takes the object as the
    /// first argument. `None` if the method is static or not known.
    pub(crate) fn unbound_receiver(&self, reference: &MethodReference) -> Option<JavaType> {
        let ty = match &reference.qualifier {
            Qualifier::Expression(source) => self.named_type(source)?,
            Qualifier::Type(name) => self.resolve(name).ok()?,
            Qualifier::Super => return None,
        };
        let name = reference.name.as_ref()?;
        if ty == JavaType::String {
            let class = self.classes.in_library("$String")?;
            return (!self.classes.methods(class, name).is_empty()).then_some(ty);
        }
        let JavaType::Class(class) = ty else {
            return None;
        };
        let methods = self.classes.methods(ClassIndex(class.index as usize), name);
        let mut methods = methods.into_iter();
        methods
            .any(|method| !self.classes.method(method).is_static)
            .then_some(ty)
    }

    fn reference_body(
        &mut self,
        position: Position,
        reference: &'a MethodReference,
        function: &FunctionType,
        is_bound: bool,
        arguments: Vec<hir::Expression>,
    ) -> Result<Vec<hir::Statement>> {
        // As if the parameters were variables, so that arguments are evaluated only once.
        let mut body = Vec::new();
        let types = function.parameters.clone();
        let mut values = Vec::new();
        for (value, &ty) in arguments.into_iter().zip(&types) {
            values.push(self.hold(ty, value, &mut body));
        }
        if matches!(function.result, Returned::Open(_)) {
            self.open_results = Some(Vec::new());
        }
        if let Qualifier::Expression(source) = &reference.qualifier
            && let ExpressionKind::Name(path) = &source.kind
            && self.is_standard_output(path, reference.name.as_deref().unwrap_or_default())
        {
            let name = reference.name.as_deref().unwrap_or_default();
            let pieces = types.into_iter().zip(values).collect();
            body.extend(self.print_values(position, name, pieces)?);
            return Ok(body);
        }
        let (ty, value) = self.reference_call(
            position,
            reference,
            is_bound,
            types,
            values,
            function.result,
        )?;
        match (function.result, ty) {
            (Returned::Nothing, _) => body.push(hir::Statement::Expression(value)),
            (_, None) => {
                return position.semantic("this method does not return a value, but it has to");
            }
            (Returned::Type(result), Some(ty)) => {
                let value = self.assignable(value, ty, result, position)?;
                let value = as_type(value, self.returned.unwrap_or(result));
                body.push(hir::Statement::Return(Some(value)));
            }
            (Returned::Open(_), Some(ty)) => {
                let value = self.open_result(ty, value);
                let value = as_type(value, self.returned.unwrap_or(OBJECT));
                body.push(hir::Statement::Return(Some(value)));
            }
        }
        Ok(body)
    }

    /// Checks the call that a method reference stands for.
    fn reference_call(
        &mut self,
        position: Position,
        reference: &'a MethodReference,
        is_bound: bool,
        mut types: Vec<JavaType>,
        mut values: Vec<hir::Expression>,
        result: Returned,
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let expected = match result {
            Returned::Type(ty) => Context::Type(ty),
            Returned::Open(_) => Context::Argument,
            Returned::Nothing => Context::Unknown,
        };
        let explicit = &reference.type_arguments[..];
        let name = reference.name.as_deref();
        if is_bound {
            let index = self.surrounding.outers.len() - 1;
            let local = self.capture(index, position)?;
            let (ty, value) = self.local(local);
            let name = name.unwrap_or("new");
            let ty = self.with_method(ty, name);
            let receiver = match ty {
                JavaType::String => Receiver::Text(value),
                JavaType::Class(_) => Receiver::Object(value),
                _ => return position.unsupported(format!("the method `{name}` of {ty}")),
            };
            let call = (name, explicit, Given::Values(types, values));
            return self.invoke(position, ty, receiver, call, expected);
        }
        let ty = match &reference.qualifier {
            Qualifier::Super => {
                let this = Receiver::Super(self.this(position)?);
                let supertypes = &self.classes.list[self.class.0].supertypes;
                let Some(&superclass) = supertypes.first() else {
                    return position.semantic("`Object` has no superclass");
                };
                let call = (
                    name.unwrap_or("new"),
                    explicit,
                    Given::Values(types, values),
                );
                return self.invoke(position, superclass, this, call, expected);
            }
            Qualifier::Type(name) => self.resolve(name)?,
            Qualifier::Expression(source) => match self.named_type(source) {
                Some(ty) => ty,
                None => return position.semantic("this is neither a value nor a class"),
            },
        };
        let Some(name) = name else {
            if ty.element().is_some() {
                let ([from], Some(value)) = (&types[..], values.pop()) else {
                    return position.semantic("the constructor of an array takes its length");
                };
                let value = self.assignable(value, *from, JavaType::Int, position)?;
                let array = self.array_of_length(ty, value, position)?;
                return Ok((Some(ty), array));
            }
            let is_raw = matches!(ty, JavaType::Class(class) if class.arguments.is_empty()
                && !self.classes.list[class.index as usize].parameters.is_empty());
            let given = Given::Values(types, values);
            let (ty, value) = self.create(position, ty, given, is_raw.then_some(expected), None)?;
            return Ok((Some(ty), value));
        };

        let class = match ty {
            JavaType::Class(class) => ClassIndex(class.index as usize),
            JavaType::String => self
                .classes
                .in_library("String")
                .expect("the library has the classes that the compiler uses"),
            _ => return position.unsupported(format!("the method `{name}` of {ty}")),
        };
        let takes = |is_static: bool, count: Option<usize>| {
            let mut methods = self.classes.methods(class, name).into_iter();
            methods.any(|method| {
                let method = self.classes.method(method);
                let required = method.parameters.len() - usize::from(method.is_variable);
                count.is_some_and(|count| {
                    method.is_static == is_static
                        && (method.parameters.len() == count
                            || (method.is_variable && count >= required))
                })
            })
        };
        let is_static = takes(true, Some(types.len()));
        let is_method = match ty {
            JavaType::String => self
                .classes
                .in_library("$String")
                .is_some_and(|strings| !self.classes.methods(strings, name).is_empty()),
            _ => takes(false, types.len().checked_sub(1)),
        };
        // A primitive value has no methods, even if it could become an object.
        let first = types.first();
        let takes_object = first.is_some_and(|first| first.is_reference() && first.adapts_to(ty));
        if is_static && is_method && takes_object {
            return position.semantic(format!("the method reference to `{name}` is ambiguous"));
        }
        if is_method && takes_object {
            let first = types.remove(0);
            let value = values.remove(0);
            // The type of the argument knows its type arguments, unlike the name.
            let (receiver_type, value) = match first {
                JavaType::Class(_) | JavaType::String => (first, value),
                _ => (ty, self.adapt(value, first, ty)),
            };
            let receiver = match receiver_type {
                JavaType::String => Receiver::Text(value),
                _ => Receiver::Object(value),
            };
            let call = (name, explicit, Given::Values(types, values));
            return self.invoke(position, receiver_type, receiver, call, expected);
        }
        let call = (name, explicit, Given::Values(types, values));
        let ty = self.classes.raw_type(class);
        self.invoke(position, ty, Receiver::None, call, expected)
    }

    // Anonymous classes

    /// Checks the methods of a class within a method, which can use the variables around it.
    /// Returns an object with copies of those that it uses, or null.
    fn declare_class(&mut self, position: Position, class: ClassIndex) -> Result<hir::Expression> {
        let classes = self.classes;
        let info = &classes.list[class.0];
        let outers = self.inner(class).surrounding.outers;
        // The initial values of fields are checked for each constructor.
        let known = info.captured.borrow().clone();
        let (captured, number) = if let Some(known) = known {
            known
        } else {
            let number = classes.new_lambda(self.class, OBJECT_CLASS);
            let captured = Rc::new(RefCell::new(Vec::new()));
            for class in classes.with_inner_classes(class) {
                let info = &classes.list[class.0];
                let prepare = |checker: &Self| {
                    let mut inner = checker.inner(class);
                    inner.surrounding.environment = Some((class_in_method(classes, class), number));
                    inner.surrounding.captured = Rc::clone(&captured);
                    inner
                };
                let methods = info.source.methods.iter();
                for method in methods.filter(|method| method.body.is_some()) {
                    if let Some(index) = classes.method_function(class, method) {
                        let mut inner = prepare(self);
                        inner.method_name = &method.name;
                        classes.keep(index, inner.method(method)?);
                    }
                }
                let has_constructors = if info.source.is_anonymous() {
                    classes.initializes_fields(class)
                } else {
                    classes.needs_constructor(class)
                };
                let count = info.constructors.len();
                for position in (0..count).filter(|_| has_constructors) {
                    let index = classes.constructor_function(class, position);
                    let source = info.source.constructors.get(position);
                    let mut inner = prepare(self);
                    inner.method_name = "new";
                    classes.keep(index, inner.constructor(source)?);
                }
            }
            let captured = captured.borrow().clone();
            let types = captured.iter().map(|&index: &usize| outers[index].ty);
            classes.finish_lambda(
                number,
                LambdaClass {
                    class: self.class,
                    interface: OBJECT_CLASS,
                    method: (OBJECT_CLASS, 0),
                    fields: types.collect(),
                    function: None,
                    trace_name: String::new(),
                },
            );
            *info.captured.borrow_mut() = Some((captured.clone(), number));
            (captured, number)
        };
        if captured.is_empty() {
            return Ok(constant(OBJECT.zero()));
        }
        let values = self.captured_values(&outers, &captured, position)?;
        let mut statements = Vec::new();
        let object = self.closure_object(classes.lambda_type(number), values, &mut statements);
        Ok(sequence(statements, as_type(object, OBJECT)))
    }

    /// Checks the declaration of a class within a method.
    pub(crate) fn local_class(
        &mut self,
        position: Position,
        name: &str,
    ) -> Result<Vec<hir::Statement>> {
        let classes = self.classes;
        let Some(class) = classes.find_nested(self.class, name) else {
            return position.unsupported("classes here");
        };
        let source = classes.list[class.0].source;
        // Others cannot use variables, so they are like classes outside of the method.
        if !source.is_in_method() {
            return Ok(Vec::new());
        }
        let environment = self.declare_class(position, class)?;
        let local = self.new_local("environment", OBJECT, true);
        self.assign(local);
        self.scope.push((&source.environment, Name::Local(local)));
        Ok(vec![hir::Statement::Declare(local, Some(environment))])
    }

    /// Checks the creation of an object with a class body.
    pub(crate) fn anonymous(
        &mut self,
        position: Position,
        name: &ast::TypeName,
        arguments: &'a [Expression],
        class: &str,
    ) -> Result<(JavaType, hir::Expression)> {
        self.expected = Context::Unknown;
        if name.arguments.as_ref().is_some_and(Vec::is_empty) {
            return position.unsupported("anonymous classes with `<>`");
        }
        let classes = self.classes;
        let Some(class) = classes.find_nested(self.class, class) else {
            return position.unsupported("anonymous classes here");
        };
        let info = &classes.list[class.0];
        if superclass_is_interface(info) && !arguments.is_empty() {
            return position.semantic("the constructor of an interface takes no arguments");
        }
        let mut statements = Vec::new();
        let environment = self.declare_class(position, class)?;
        let environment = self.hold(OBJECT, environment, &mut statements);

        let superclass = info.supertypes[0];
        if let Some(superclass) = info.superclass {
            statements.extend(self.initialization(superclass));
        }
        classes.note_created(class);
        let ty = classes.raw_type(class);
        let object = expression(ty.nir(), hir::ExpressionKind::NewObject(ty.heap_type()));
        let object = self.hold(ty, object, &mut statements);
        let given = (None, Some(environment));
        self.link(position, class, &object, given, &mut statements)?;
        let base = as_type(object.clone(), superclass);
        let given = (Given::Sources(arguments), true);
        let (_, call) = self.construct(position, superclass, base, given, None)?;
        statements.extend(call.map(hir::Statement::Expression));
        if classes.initializes_fields(class) {
            let constructor = &info.constructors[0];
            let call = self.callee(class, constructor, vec![object.clone()]);
            statements.push(hir::Statement::Expression(call));
        }
        Ok((ty, sequence(statements, object)))
    }
}

/// The class within a method that a class is, or is an inner class of.
fn class_in_method(classes: &Classes<'_>, mut class: ClassIndex) -> ClassIndex {
    while !classes.list[class.0].source.is_in_method() {
        match classes.list[class.0].outer {
            Some(outer) => class = outer,
            None => break,
        }
    }
    class
}
