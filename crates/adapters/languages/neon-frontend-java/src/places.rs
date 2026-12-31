//! Checks variables, fields and elements: finding, reading and assigning them.

use neon_hir as hir;
use neon_hir::LocalId;
use neon_nir::{FieldIndex, IntPredicate, Type};

use crate::ast::{Access, Expression, ExpressionKind};
use crate::check::{
    Blank, MethodChecker, Name, Place, Result, Variable, call_statement, without_number,
};
use crate::classes::ClassIndex;
use crate::error::Position;
use crate::generics::{Side, member_type};
use crate::types::{JavaType, OBJECT};
use crate::values::{
    array_get, array_length, array_set, as_type, compare, constant, convert, expression, sequence,
    type_index,
};
impl<'c, 'a> MethodChecker<'c, 'a> {
    /// Prepares the final fields that the constructor has to assign.
    pub(crate) fn declare_blank_fields(&mut self) {
        let classes = self.classes;
        for (index, field) in classes.list[self.class.0].fields.iter().enumerate() {
            if field.member.is_some() && field.source.is_final && field.source.value.is_none() {
                let assigned = self.new_local(&field.source.name, JavaType::Boolean, false);
                self.declare_blank(Variable::Member(self.class, index), assigned);
            }
        }
    }

    /// Follows a final variable that can be assigned once. Whether it certainly has a
    /// value, and whether it certainly has none, are treated like the states of two
    /// variables of their own.
    pub(crate) fn declare_blank(&mut self, variable: Variable, assigned: LocalId) {
        let unassigned = self.new_local("unassigned", JavaType::Boolean, false);
        self.assign(unassigned);
        let loop_count = self.loop_depth();
        self.blanks.push(Blank {
            variable,
            assigned,
            unassigned,
            loop_count,
        });
    }

    pub(crate) fn is_certain(&self, local: LocalId) -> bool {
        let certain = |state: &Vec<bool>| state.get(local.0).copied().unwrap_or(false);
        self.state.as_ref().is_none_or(certain)
    }

    /// Checks that the constructor, or the initialization of the class, has assigned all
    /// final fields.
    pub(crate) fn check_blank_fields(&self, position: Position) -> Result<()> {
        for blank in &self.blanks {
            let (class, index, is_static) = match blank.variable {
                Variable::Member(class, index) => (class, index, false),
                Variable::Static(class, index) => (class, index, true),
                Variable::Local(_) => continue,
            };
            if !self.is_certain(blank.assigned) {
                let field = self.classes.list[class.0].fields[index].source;
                let position = if is_static { field.position } else { position };
                return position.semantic(format!(
                    "final field `{}` might not have been assigned",
                    field.name
                ));
            }
        }
        Ok(())
    }

    /// Checks that a final variable can be assigned here, and records that it is.
    pub(crate) fn assign_blank(
        &mut self,
        variable: Variable,
        name: &str,
        position: Position,
    ) -> Result<()> {
        // Final static fields can only be assigned by their name alone.
        let is_qualified = matches!(variable, Variable::Static(..)) && name.contains('.');
        let mut blanks = self.blanks.iter().filter(|_| !is_qualified);
        let found = blanks.find(|blank| blank.variable == variable);
        let Some(blank) = found.filter(|blank| self.is_certain(blank.unassigned)) else {
            return position.semantic(format!("cannot assign the final variable `{name}`"));
        };
        if self.loop_depth() > blank.loop_count {
            return position.unsupported("assigning a final variable in a loop");
        }
        let (assigned, unassigned) = (blank.assigned, blank.unassigned);
        self.assign(assigned);
        self.assigned_blanks.push(unassigned);
        if let Some(state) = &mut self.state {
            state[unassigned.0] = false;
        }
        Ok(())
    }

    /// Finds the variable that names separated by dots begin with, and how many of
    /// the names belong to it. The others are members of its value.
    pub(crate) fn find(
        &mut self,
        path: &[String],
        position: Position,
    ) -> Result<(Variable, usize)> {
        let first = &path[0];
        match self.visible(first) {
            Some(Name::Local(local)) => return Ok((Variable::Local(local), 1)),
            Some(Name::Outer(outer)) => {
                return Ok((Variable::Local(self.capture(outer, position)?), 1));
            }
            Some(Name::This | Name::BeingDeclared) => {
                return position.unsupported("variables used in their own initial value");
            }
            None => {}
        }
        if let Some((class, field)) = self.find_visible_field(first) {
            if self.classes.list[class.0].fields[field].member.is_none() {
                return Ok((Variable::Static(class, field), 1));
            }
            if !self.classes.is_subclass(self.class, class) || self.this.is_none() {
                return position.semantic(format!(
                    "field `{first}` needs an object, but there is none here"
                ));
            }
            return Ok((Variable::Member(class, field), 1));
        }
        let has_field = |class| {
            let found = self.classes.find_field(class, first);
            found.is_some_and(|(class, field)| {
                self.classes.list[class.0].fields[field].member.is_none()
            })
        };
        let imported = self
            .classes
            .find_import(first, self.class, position, has_field)?;
        if let Some(class) = imported {
            let (class, field) = self.accessible_field(class, first, position, false)?;
            return Ok((Variable::Static(class, field), 1));
        }
        let Some((class, count)) = self.classes.find_path(path, self.class) else {
            self.classes.explain(position, path, self.class)?;
            return if path.len() == 1 {
                position.semantic(format!("variable `{first}` is not defined"))
            } else {
                position.unsupported(format!("the field `{}`", path.join(".")))
            };
        };
        let Some(name) = path.get(count) else {
            return position.semantic(format!("`{}` is a class", path.join(".")));
        };
        let (class, field) = self.accessible_field(class, name, position, false)?;
        if self.classes.list[class.0].fields[field].member.is_some() {
            return position.semantic(format!("field `{name}` needs an object, not a class"));
        }
        Ok((Variable::Static(class, field), count + 1))
    }

    /// Finds a field that can be used by its name alone, in this class or one around
    /// it.
    pub(crate) fn find_visible_field(&self, name: &str) -> Option<(ClassIndex, usize)> {
        let name = without_number(name);
        let mut surrounding = Some(self.class);
        while let Some(class) = surrounding {
            if let Some(found) = self.classes.find_field(class, name) {
                return Some(found);
            }
            surrounding = self.classes.list[class.0].outer;
        }
        None
    }

    /// Finds a field of a class that this code may use. `is_super` means that the object comes
    /// from `super`.
    pub(crate) fn accessible_field(
        &self,
        class: ClassIndex,
        name: &str,
        position: Position,
        is_super: bool,
    ) -> Result<(ClassIndex, usize)> {
        let info = &self.classes.list[class.0];
        let Some((declaring, field)) = self.classes.find_field(class, name) else {
            return if info.is_library {
                position.unsupported(format!("the field `{}.{name}`", info.name))
            } else {
                position.semantic(format!("class `{}` has no field `{name}`", info.name))
            };
        };
        let info = &self.classes.list[declaring.0];
        let source = info.fields[field].source;
        let (classes, from) = (self.classes, self.class);
        let is_accessible = if is_super || source.is_static {
            classes.can_access(source.access, declaring, from)
        } else {
            classes.can_access_through(source.access, declaring, class, from)
        };
        if is_accessible {
            return match &info.fields[field].problem {
                Some(problem) => Err(problem.clone()),
                None => Ok((declaring, field)),
            };
        }
        let access = match source.access {
            Access::Private => "is private",
            Access::Protected => "is protected",
            _ => "is only visible in its package",
        };
        position.semantic(format!("field `{}.{name}` {access}", info.name))
    }

    /// Checks a variable with members, given as names separated by dots.
    pub(crate) fn named(
        &mut self,
        path: &[String],
        position: Position,
    ) -> Result<(JavaType, hir::Expression)> {
        if let Some((mut ty, mut value)) = self.object_with_field(&path[0]) {
            for name in path {
                (ty, value) = self.member(position, ty, value, name)?;
            }
            return Ok((ty, value));
        }
        let (variable, count) = self.find(path, position)?;
        let (mut ty, value) = self.read(variable, &path[..count], position)?;
        let mut value = self.initialized(variable, value);
        for name in &path[count..] {
            (ty, value) = self.member(position, ty, value, name)?;
        }
        Ok((ty, value))
    }

    /// Checks access to a member of a value.
    pub(crate) fn member(
        &mut self,
        position: Position,
        ty: JavaType,
        value: hir::Expression,
        name: &str,
    ) -> Result<(JavaType, hir::Expression)> {
        self.member_of(position, (ty, value), name, false)
    }

    /// Like [`member`](Self::member). `is_super` means that the value comes from `super`.
    pub(crate) fn member_of(
        &mut self,
        position: Position,
        (ty, value): (JavaType, hir::Expression),
        name: &str,
        is_super: bool,
    ) -> Result<(JavaType, hir::Expression)> {
        let mut statements = Vec::new();
        let ty = self.with_field(ty, name);
        if let JavaType::Class(class) = ty {
            let class = ClassIndex(class.index as usize);
            let (declaring, index) = self.accessible_field(class, name, position, is_super)?;
            let field = &self.classes.list[declaring.0].fields[index];
            let Some(member) = field.member else {
                // Java evaluates the object but does not use it.
                let variable = Variable::Static(declaring, index);
                let path = [String::new(), name.to_owned()];
                let (ty, field) = self.read(variable, &path, position)?;
                statements.push(hir::Statement::Expression(value));
                return Ok((ty, sequence(statements, self.initialized(variable, field))));
            };
            let declared = field.ty;
            let field = self.field_type(ty, declaring, declared, Side::Out);
            let object = self.hold(ty, value, &mut statements);
            statements.push(self.check_null(&object)?);
            let kind = hir::ExpressionKind::GetField(Box::new(object), member);
            let value = self.refine(expression(declared.nir(), kind), declared, field);
            return Ok((field, sequence(statements, value)));
        }
        if ty.element().is_none() || name != "length" {
            return position.semantic(format!("{ty} has no field `{name}`"));
        }
        let array = self.hold(ty, value, &mut statements);
        statements.push(self.check_null(&array)?);
        let length = array_length(array);
        Ok((JavaType::Int, sequence(statements, length)))
    }

    /// The type to look for a field in: the type itself or, for a type variable, the first bound
    /// that has the field.
    fn with_field(&self, ty: JavaType, name: &str) -> JavaType {
        let bounds = ty.bounds();
        let has_field = |ty: &JavaType| match ty {
            JavaType::Class(class) => {
                let class = ClassIndex(class.index as usize);
                self.classes.find_field(class, name).is_some()
            }
            _ => false,
        };
        let mut found = bounds.iter().map(|&bound| self.with_field(bound, name));
        found.find(has_field).unwrap_or(ty)
    }

    /// The type of a field for an object of a type, given the one that its class declares.
    fn field_type(
        &self,
        object: JavaType,
        declaring: ClassIndex,
        declared: JavaType,
        side: Side,
    ) -> JavaType {
        let number = u32::try_from(declaring.0).unwrap_or(u32::MAX);
        member_type(object, number, declared, side)
    }

    /// Creates the assignment of an object's field, whose class declares it as `declared`. It
    /// produces the new value.
    fn set_field(
        &mut self,
        object: hir::Expression,
        member: FieldIndex,
        declared: JavaType,
        ty: JavaType,
        value: hir::Expression,
    ) -> hir::Expression {
        let kind = |value| hir::ExpressionKind::SetField(Box::new(object), member, Box::new(value));
        if declared.nir() == ty.nir() {
            return expression(ty.nir(), kind(value));
        }
        let mut statements = Vec::new();
        let value = self.hold(ty, value, &mut statements);
        let stored = as_type(value.clone(), declared);
        let assignment = expression(declared.nir(), kind(stored));
        statements.push(hir::Statement::Expression(assignment));
        sequence(statements, value)
    }

    /// The position of a field if an expression is `this.name`. Such fields follow
    /// the same rules as those used by their name alone.
    pub(crate) fn own_field(&self, object: &Expression, name: &str) -> Option<Variable> {
        let is_this = matches!(object.kind, ExpressionKind::This) && self.this.is_some();
        let (class, field) = self
            .classes
            .find_field(self.class, name)
            .filter(|_| is_this)?;
        let info = &self.classes.list[class.0].fields[field];
        info.member
            .is_some()
            .then_some(Variable::Member(class, field))
    }

    /// Checks that a variable has a value and returns an expression for it, which
    /// expects its class to be initialized.
    pub(crate) fn read(
        &mut self,
        variable: Variable,
        path: &[String],
        position: Position,
    ) -> Result<(JavaType, hir::Expression)> {
        let unassigned = |kind: &str| {
            let name = path.join(".");
            position.semantic(format!("{kind} `{name}` might not have been assigned"))
        };
        let (class, index) = match variable {
            Variable::Local(local) => {
                if !self.is_certain(local) {
                    return unassigned("variable");
                }
                return Ok(self.local(local));
            }
            Variable::Static(class, index) | Variable::Member(class, index) => (class, index),
        };
        let field = &self.classes.list[class.0].fields[index];
        // The initial values of static fields and of an object's fields are computed
        // at different times, so only fields of the same kind matter.
        let is_early = class == self.class
            && path.len() == 1
            && self.pending.is_some_and(|pending| {
                index >= pending.first && pending.is_static == field.member.is_none()
            });
        if is_early {
            let name = path.join(".");
            return position.semantic(format!("field `{name}` is used before it is initialized"));
        }
        let declared = field.ty;
        let ty = match variable {
            Variable::Member(..) => {
                let own = self.classes.class_type(self.class);
                self.field_type(own, class, declared, Side::Out)
            }
            _ => declared,
        };
        if let Some(value) = &field.constant {
            return Ok((ty, expression(ty.nir(), value.clone())));
        }
        self.check_enum_field(variable, position)?;
        let mut blanks = self.blanks.iter();
        let is_unassigned = blanks
            .find(|blank| blank.variable == variable)
            .is_some_and(|blank| !self.is_certain(blank.assigned));
        if is_unassigned && (field.member.is_some() || path.len() == 1) {
            return unassigned("final field");
        }
        let kind = match (field.member, field.global) {
            (Some(member), _) => {
                hir::ExpressionKind::GetField(Box::new(self.this(position)?), member)
            }
            (None, Some(global)) => hir::ExpressionKind::Global(global),
            // Only seen while looking for constants, which ignores errors.
            (None, None) => return position.semantic("this field is not constant"),
        };
        let value = self.refine(expression(declared.nir(), kind), declared, ty);
        Ok((ty, value))
    }

    /// Checks that code which creates the constants of an enum does not use its static
    /// fields, since those are initialized later.
    fn check_enum_field(&self, variable: Variable, position: Position) -> Result<()> {
        let Variable::Static(class, index) = variable else {
            return Ok(());
        };
        let info = &self.classes.list[class.0];
        let field = &info.fields[index];
        if self.is_creating
            && class == self.class
            && info.source.is_enum()
            && field.constant.is_none()
        {
            return position.semantic(format!(
                "the static field `{}` cannot be used while the constants of the enum are created",
                field.source.name
            ));
        }
        Ok(())
    }

    /// The object that this code belongs to.
    pub(crate) fn this(&self, position: Position) -> Result<hir::Expression> {
        match self.this {
            Some(this) => Ok(self.local(this).1),
            None => position.semantic("there is no object here, so `this` cannot be used"),
        }
    }

    /// Checks the target of an assignment and returns it with its type. Statements
    /// that have to run before the new value is computed are added to `before`.
    pub(crate) fn place(
        &mut self,
        target: &'a Expression,
        before: &mut Vec<hir::Statement>,
    ) -> Result<(Place, JavaType)> {
        let position = target.position;
        let (variable, name) = match &target.kind {
            ExpressionKind::Index(array, index) => {
                let (array, index, ty) = self.element(array, index, before)?;
                return Ok((Place::Element(array, index), ty));
            }
            ExpressionKind::Member(object, name) => match self.own_field(object, name) {
                Some(variable) => (variable, format!("this.{name}")),
                None => {
                    let is_super = matches!(object.kind, ExpressionKind::Super);
                    let (ty, object) = self.expression(object)?;
                    return self.object_place(position, (ty, object), name, is_super, before);
                }
            },
            ExpressionKind::Name(path) => {
                if let Some((ty, object)) = self.object_with_field(&path[0]) {
                    let (ty, object, name) = match path.split_last() {
                        Some((name, first)) if !first.is_empty() => {
                            let (ty, object) = self.named(first, position)?;
                            (ty, object, name)
                        }
                        _ => (ty, object, &path[0]),
                    };
                    return self.object_place(position, (ty, object), name, false, before);
                }
                let (variable, count) = self.find(path, position)?;
                if let Some((name, object)) = path.split_last().filter(|_| count < path.len()) {
                    let (ty, object) = self.named(object, position)?;
                    return self.object_place(position, (ty, object), name, false, before);
                }
                (variable, path.join("."))
            }
            _ => return position.syntax("only variables can be assigned"),
        };
        self.check_enum_field(variable, position)?;
        let (is_final, ty) = match variable {
            Variable::Local(local) => {
                let local = &self.locals[local.0];
                (local.is_final, local.ty)
            }
            Variable::Static(class, index) | Variable::Member(class, index) => {
                let field = &self.classes.list[class.0].fields[index];
                let own = self.classes.class_type(self.class);
                let ty = if field.member.is_some() {
                    self.field_type(own, class, field.ty, Side::In)
                } else {
                    field.ty
                };
                (field.source.is_final, ty)
            }
        };
        Ok((
            Place::Variable {
                variable,
                final_name: is_final.then_some(name),
            },
            ty,
        ))
    }

    /// Checks a field of an object as the target of an assignment.
    pub(crate) fn object_place(
        &mut self,
        position: Position,
        (ty, object): (JavaType, hir::Expression),
        name: &str,
        is_super: bool,
        before: &mut Vec<hir::Statement>,
    ) -> Result<(Place, JavaType)> {
        let ty = self.with_field(ty, name);
        let JavaType::Class(class) = ty else {
            return position.semantic(if ty.element().is_some() && name == "length" {
                "the length of an array cannot be assigned".to_owned()
            } else {
                format!("{ty} has no field `{name}`")
            });
        };
        let class = ClassIndex(class.index as usize);
        let (declaring, index) = self.accessible_field(class, name, position, is_super)?;
        if self.classes.list[declaring.0].fields[index].source.is_final {
            return position.semantic(format!("cannot assign the final variable `{name}`"));
        }
        let field = &self.classes.list[declaring.0].fields[index];
        let declared = field.ty;
        let Some(member) = field.member else {
            before.push(hir::Statement::Expression(object));
            let variable = Variable::Static(declaring, index);
            let place = Place::Variable {
                variable,
                final_name: None,
            };
            return Ok((place, declared));
        };
        let object = self.hold(ty, object, before);
        let field_type = self.field_type(ty, declaring, declared, Side::In);
        Ok((Place::Member(object, member, declared), field_type))
    }

    /// Checks an array and an index and holds both in variables. Returns the type of
    /// the elements as well.
    pub(crate) fn element(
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
    pub(crate) fn int(&mut self, source: &'a Expression, usage: &str) -> Result<hir::Expression> {
        let value = self.expression(source)?;
        let (ty, value) = self.unbox(value);
        if ty.promoted() != JavaType::Int {
            return source
                .position
                .semantic(format!("{usage} must be an int, not {ty}"));
        }
        Ok(convert(value, ty, JavaType::Int))
    }

    /// Creates the assignment of a place. It produces the new value.
    pub(crate) fn assign_place(
        &mut self,
        place: Place,
        ty: JavaType,
        value: hir::Expression,
        position: Position,
    ) -> Result<hir::Expression> {
        match place {
            Place::Variable {
                variable,
                final_name,
            } => {
                if let Some(name) = final_name {
                    self.assign_blank(variable, &name, position)?;
                }
                self.store(variable, ty, value, false, position)
            }
            Place::Member(object, member, declared) => {
                Ok(self.set_field(object, member, declared, ty, value))
            }
            Place::Element(array, index) => {
                let mut statements = Vec::new();
                let value = self.hold(ty, value, &mut statements);
                statements.extend(self.check_store(&array, &value, ty));
                let index = convert(index, JavaType::Int, JavaType::Long);
                statements.push(array_set(array, index, value.clone(), ty));
                Ok(sequence(statements, value))
            }
        }
    }

    /// Creates a statement that throws if an array cannot hold a value, because it was created
    /// for a subclass of its static element type `ty`.
    pub(crate) fn check_store(
        &self,
        array: &hir::Expression,
        value: &hir::Expression,
        ty: JavaType,
    ) -> Option<hir::Statement> {
        if !ty.has_subtypes() {
            return None;
        }
        let kind = hir::ExpressionKind::TypeOf(Box::new(array.clone()));
        let index = expression(Type::I32, kind);
        let is_other = compare(IntPredicate::Ne, index, type_index(ty.array()?));
        let null = constant(ty.zero());
        let is_object = compare(IntPredicate::Ne, value.clone(), null);
        let condition = hir::ExpressionKind::And(Box::new(is_other), Box::new(is_object));
        let arguments = [array, value].map(|value| as_type(value.clone(), OBJECT));
        let types = [OBJECT; 2];
        let check = self.library_call("$Type", "check_store", &types, arguments.into());
        Some(hir::Statement::If {
            condition: expression(Type::Bool, condition),
            then_body: vec![hir::Statement::Expression(check)],
            else_body: Vec::new(),
        })
    }

    /// Checks an assignment without an operator.
    pub(crate) fn assignment(
        &mut self,
        target: &'a Expression,
        value: &'a Expression,
    ) -> Result<(JavaType, hir::Expression)> {
        let mut before = Vec::new();
        let (place, ty) = self.place(target, &mut before)?;
        let mut value = self.assigned_expression(value, ty)?;
        // The class is initialized, and the object or element looked up, after the
        // value is evaluated.
        match &place {
            Place::Variable {
                variable: Variable::Static(class, _),
                ..
            } => {
                if let Some(initialization) = self.initialization(*class) {
                    value = self.hold(ty, value, &mut before);
                    before.push(initialization);
                }
            }
            Place::Variable { .. } => {}
            Place::Member(object, ..) => {
                value = self.hold(ty, value, &mut before);
                before.push(self.check_null(object)?);
            }
            Place::Element(array, index) => {
                value = self.hold(ty, value, &mut before);
                before.extend(self.check_element(array, index)?);
            }
        }
        let assignment = self.assign_place(place, ty, value, target.position)?;
        Ok((ty, sequence(before, assignment)))
    }

    /// Checks an assignment that computes the new value from the previous one with
    /// `compute`. It produces the new value, or the previous one if `is_exchange`.
    pub(crate) fn update(
        &mut self,
        target: &'a Expression,
        is_exchange: bool,
        compute: impl FnOnce(&mut Self, JavaType, hir::Expression) -> Result<hir::Expression>,
    ) -> Result<(JavaType, hir::Expression)> {
        let position = target.position;
        let mut before = Vec::new();
        let (place, ty) = self.place(target, &mut before)?;
        let previous = match &place {
            Place::Variable {
                final_name: Some(name),
                ..
            } => {
                return position.semantic(format!("cannot assign the final variable `{name}`"));
            }
            Place::Variable { variable, .. } => {
                let variable = *variable;
                let previous = match &target.kind {
                    ExpressionKind::Name(path) => self.read(variable, path, position)?.1,
                    ExpressionKind::Member(_, name) => {
                        let path = ["this".to_owned(), name.clone()];
                        self.read(variable, &path, position)?.1
                    }
                    _ => return position.syntax("only variables can be assigned"),
                };
                let value = compute(self, ty, previous)?;
                let stored = self.store(variable, ty, value, is_exchange, position)?;
                return Ok((ty, sequence(before, self.initialized(variable, stored))));
            }
            Place::Member(object, member, declared) => {
                before.push(self.check_null(object)?);
                let kind = hir::ExpressionKind::GetField(Box::new(object.clone()), *member);
                let declared = *declared;
                self.refine(expression(declared.nir(), kind), declared, ty)
            }
            Place::Element(array, index) => {
                before.extend(self.check_element(array, index)?);
                array_get(array.clone(), index.clone(), ty)
            }
        };
        let previous = self.hold(ty, previous, &mut before);
        let value = compute(self, ty, previous.clone())?;
        let mut result = self.assign_place(place, ty, value, position)?;
        if is_exchange {
            before.push(hir::Statement::Expression(result));
            result = previous;
        }
        Ok((ty, sequence(before, result)))
    }

    /// Creates an expression that assigns a variable. It produces the new value,
    /// or the previous one if `is_exchange`.
    pub(crate) fn store(
        &mut self,
        variable: Variable,
        ty: JavaType,
        value: hir::Expression,
        is_exchange: bool,
        position: Position,
    ) -> Result<hir::Expression> {
        let value = Box::new(value);
        let kind = match variable {
            Variable::Local(local) => {
                if self.locals[local.0].is_captured {
                    return position.semantic(format!(
                        "variable `{}` cannot change, since a lambda expression or a class within the method uses it",
                        self.hir_locals[local.0].name
                    ));
                }
                self.locals[local.0].is_changed |= self.is_certain(local);
                self.assign(local);
                self.caught.remove(&local);
                if is_exchange {
                    hir::ExpressionKind::Exchange(local, value)
                } else {
                    hir::ExpressionKind::Assign(local, value)
                }
            }
            Variable::Static(class, index) => {
                match self.classes.list[class.0].fields[index].global {
                    Some(global) if is_exchange => {
                        hir::ExpressionKind::ExchangeGlobal(global, value)
                    }
                    Some(global) => hir::ExpressionKind::AssignGlobal(global, value),
                    // Only constants have no variable, and they are final.
                    None => return Ok(*value),
                }
            }
            Variable::Member(class, index) => {
                let this = Box::new(self.this(position)?);
                let declared = self.classes.list[class.0].fields[index].ty;
                let Some(member) = self.classes.list[class.0].fields[index].member else {
                    return Ok(*value);
                };
                if is_exchange {
                    let mut statements = Vec::new();
                    let previous = hir::ExpressionKind::GetField(this.clone(), member);
                    let previous = expression(declared.nir(), previous);
                    let previous = self.refine(previous, declared, ty);
                    let previous = self.hold(ty, previous, &mut statements);
                    let assignment = self.set_field(*this, member, declared, ty, *value);
                    statements.push(hir::Statement::Expression(assignment));
                    return Ok(sequence(statements, previous));
                }
                return Ok(self.set_field(*this, member, declared, ty, *value));
            }
        };
        Ok(expression(ty.nir(), kind))
    }

    /// Returns a call that initializes a class, if using it from here might be
    /// what triggers that.
    pub(crate) fn initialization(&self, class: ClassIndex) -> Option<hir::Statement> {
        // Code of a class runs after it and its superclasses have been initialized.
        if self.classes.is_subclass(self.class, class) {
            return None;
        }
        self.classes.initializer(class).map(call_statement)
    }

    /// Makes sure that the class of a variable is initialized before `value` is
    /// evaluated.
    pub(crate) fn initialized(
        &self,
        variable: Variable,
        value: hir::Expression,
    ) -> hir::Expression {
        let initialization = match variable {
            // Constants are used without their class.
            Variable::Static(class, index)
                if self.classes.list[class.0].fields[index].constant.is_none() =>
            {
                self.initialization(class)
            }
            _ => None,
        };
        sequence(initialization.into_iter().collect(), value)
    }
}
