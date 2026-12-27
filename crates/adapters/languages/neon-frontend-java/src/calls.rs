//! Checks calls of methods and constructors, and creates the checks that programs
//! make at run time.

use neon_hir as hir;
use neon_nir::{Constant, FieldIndex, IntPredicate, Type};

use crate::ast::{self, Expression, ExpressionKind};
use crate::check::{MethodChecker, Receiver, Result};
use crate::classes::{Callee, ClassIndex, Code, Intrinsic, Method, OBJECT_CLASS};
use crate::error::Position;
use crate::fold::integer_value;
use crate::generics::{Context, Inferred, Side, infer, member_type};
use crate::types::{JavaType, OBJECT};
use crate::values::{
    array_get, array_length, array_set, as_type, assignable, binary, cast, compare, constant,
    convert, expression, join, narrows, sequence, string, type_index,
};
impl<'c, 'a> MethodChecker<'c, 'a> {
    /// Creates a statement that ends the program if a reference is null.
    pub(crate) fn check_null(&self, reference: &hir::Expression) -> Result<hir::Statement> {
        Ok(self.null_check(reference))
    }

    fn null_check(&self, reference: &hir::Expression) -> hir::Statement {
        let null = match reference.ty {
            Some(Type::Ref(heap_type)) => constant(Constant::NullRef(heap_type)),
            _ => constant(Constant::NullPtr),
        };
        let is_null = compare(IntPredicate::Eq, reference.clone(), null);
        self.fail_if(is_null, "nullPointer", Vec::new())
    }

    /// Creates statements that end the program unless an array has an element at an
    /// index.
    pub(crate) fn check_element(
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
    pub(crate) fn fail_if(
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
        let method = self.classes.list[index.0]
            .methods
            .iter()
            .find(|method| method.name == name && method.parameters == types)
            .expect("the library has the methods that the compiler uses");
        self.callee(index, method, arguments)
    }

    /// Converts a value that [adapts](JavaType::adapts_to) to a type.
    pub(crate) fn adapt(
        &mut self,
        value: hir::Expression,
        from: JavaType,
        to: JavaType,
    ) -> hir::Expression {
        if from == JavaType::Null || from.is_reference() == to.is_reference() {
            return convert(value, from, to);
        }
        let location = value.location;
        let mut converted = if let (Some(class), JavaType::Class(info)) =
            (from.boxed(), from.boxed().unwrap_or(from))
        {
            let index = ClassIndex(info.index as usize);
            let methods = &self.classes.list[index.0].methods;
            let mut methods = methods.iter();
            let method = methods
                .find(|method| method.name == "valueOf" && method.parameters == [from])
                .expect("the library has the methods that the compiler uses");
            let call = self.callee(index, method, vec![value]);
            let initialization = self.initialization(index).into_iter().collect();
            convert(sequence(initialization, call), class, to)
        } else if let Some(primitive) = from.unboxed() {
            let mut statements = Vec::new();
            let object = self.hold(from, value, &mut statements);
            statements.push(self.null_check(&object));
            let kind = hir::ExpressionKind::GetField(Box::new(object), FieldIndex::from_raw(0));
            let value = sequence(statements, expression(primitive.nir(), kind));
            convert(value, primitive, to)
        } else {
            value
        };
        converted.location = location;
        converted
    }

    /// Replaces an object that holds a primitive value by that value.
    pub(crate) fn unbox(
        &mut self,
        (ty, value): (JavaType, hir::Expression),
    ) -> (JavaType, hir::Expression) {
        match ty.unboxed() {
            Some(primitive) => (primitive, self.adapt(value, ty, primitive)),
            None => (ty, value),
        }
    }

    /// Converts a value as an assignment does.
    pub(crate) fn assignable(
        &mut self,
        value: hir::Expression,
        from: JavaType,
        to: JavaType,
        position: Position,
    ) -> Result<hir::Expression> {
        if from.adapts_to(to) {
            return Ok(self.adapt(value, from, to));
        }
        // As in `Character c = 65`.
        if let Some(primitive) = to.unboxed()
            && narrows((from, integer_value(&value)), primitive)
        {
            let value = convert(value, from, primitive);
            return Ok(self.adapt(value, primitive, to));
        }
        assignable(value, from, to, position)
    }

    /// Checks any binary operator except `&&` and `||`.
    pub(crate) fn binary(
        &mut self,
        position: Position,
        op: ast::BinaryOp,
        mut lhs: (JavaType, hir::Expression),
        mut rhs: (JavaType, hir::Expression),
    ) -> Result<(JavaType, hir::Expression)> {
        let is_equality = matches!(op, ast::BinaryOp::Equal | ast::BinaryOp::NotEqual);
        if !(is_equality && lhs.0.is_reference() && rhs.0.is_reference()) {
            if is_equality && (lhs.0 == OBJECT || rhs.0 == OBJECT) {
                return position.unsupported(format!("comparing {} to {}", lhs.0, rhs.0));
            }
            lhs = self.unbox(lhs);
            rhs = self.unbox(rhs);
        }
        let (ty, mut value) = binary(position, op, lhs, rhs)?;
        if let hir::ExpressionKind::CheckedDivide { rhs, on_zero, .. } = &mut value.kind
            && integer_value(rhs).is_none_or(|divisor| divisor == 0)
            && !self.is_probing
        {
            let call = self.library_call("$Throw", "divisionByZero", &[], Vec::new());
            on_zero.push(hir::Statement::Expression(call));
        }
        Ok((ty, value))
    }

    /// Creates a call with arguments that already have the right types.
    pub(crate) fn callee(
        &self,
        class: ClassIndex,
        method: &Method<'a>,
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

    /// Checks a call. The type is `None` if the method returns nothing.
    pub(crate) fn call(
        &mut self,
        source: &'a Expression,
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let position = source.position;
        let expected = std::mem::take(&mut self.expected);
        let (ty, value, name, type_arguments, arguments) = match &source.kind {
            ExpressionKind::MethodCall {
                receiver,
                type_arguments,
                name,
                arguments,
            } => {
                if matches!(receiver.kind, ExpressionKind::This) {
                    let this = Receiver::This(self.this(receiver.position)?);
                    let ty = self.classes.class_type(self.class);
                    let call = (&**name, &type_arguments[..], &arguments[..]);
                    return self.invoke(position, ty, this, call, expected);
                }
                let (ty, value) = self.expression(receiver)?;
                (ty, value, name, type_arguments, arguments)
            }
            ExpressionKind::Call {
                qualifier,
                type_arguments,
                name,
                arguments,
            } => {
                if self.is_standard_output(qualifier) {
                    return position
                        .semantic(format!("`System.out.{name}` does not return a value"));
                }
                let call = (&**name, &type_arguments[..], &arguments[..]);
                let Some(first) = qualifier.first() else {
                    let class = self.find_visible_method(name);
                    let (ty, receiver) = match self.this {
                        Some(this) if self.classes.is_subclass(self.class, class) => (
                            self.classes.class_type(class),
                            Receiver::This(self.local(this).1),
                        ),
                        _ => (self.classes.class_type(class), Receiver::None),
                    };
                    return self.invoke(position, ty, receiver, call, expected);
                };
                let is_variable =
                    self.visible(first).is_some() || self.find_visible_field(first).is_some();
                if !is_variable {
                    match self.classes.find_path(qualifier, self.class) {
                        Some((class, count)) if count == qualifier.len() => {
                            let ty = self.classes.class_type(class);
                            return self.invoke(position, ty, Receiver::None, call, expected);
                        }
                        Some(_) => {}
                        // By convention, this cannot be meant as a class.
                        None if qualifier.len() == 1 && first.starts_with(char::is_lowercase) => {
                            return position.semantic(format!("variable `{first}` is not defined"));
                        }
                        None => {
                            let name = format!("{}.{name}", qualifier.join("."));
                            return position.unsupported(format!("the method `{name}`"));
                        }
                    }
                }
                let (ty, value) = self.named(qualifier, position)?;
                (ty, value, name, type_arguments, arguments)
            }
            ExpressionKind::SuperCall { name, arguments } => {
                let this = Receiver::Super(self.this(position)?);
                let Some(&superclass) = self.classes.list[self.class.0].supertypes.first() else {
                    return position.semantic("`Object` has no superclass");
                };
                return self.invoke(position, superclass, this, (name, &[], arguments), expected);
            }
            _ => return position.syntax("expected a method call"),
        };
        let ty = self.with_method(ty, name);
        let receiver = match ty {
            JavaType::String => Receiver::Text(value),
            JavaType::Class(_) => Receiver::Object(value),
            JavaType::Array(..) => {
                return position.unsupported(format!("the method `{name}` of {ty}"));
            }
            _ => return position.semantic(format!("{ty} has no method `{name}`")),
        };
        self.invoke(
            position,
            ty,
            receiver,
            (name, type_arguments, arguments),
            expected,
        )
    }

    /// The type to look for a method in: the type itself or, for a type variable, the first
    /// bound that has the method.
    fn with_method(&self, ty: JavaType, name: &str) -> JavaType {
        if !matches!(ty, JavaType::Variable(_)) {
            return ty;
        }
        let bounds = ty.bounds();
        let has_method = |ty: &JavaType| match ty {
            JavaType::Class(class) => {
                let class = ClassIndex(class.index as usize);
                !self.classes.methods(class, name).is_empty()
            }
            _ => true,
        };
        let found = bounds.iter().copied().map(|ty| self.with_method(ty, name));
        found
            .clone()
            .find(has_method)
            .or(found.clone().next())
            .unwrap_or(OBJECT)
    }

    /// Finds the innermost class around this code that has a method of this name.
    /// Without any, returns the class itself.
    pub(crate) fn find_visible_method(&self, name: &str) -> ClassIndex {
        let mut surrounding = Some(self.class);
        while let Some(class) = surrounding {
            if !self.classes.methods(class, name).is_empty() {
                return class;
            }
            surrounding = self.classes.list[class.0].outer;
        }
        self.class
    }

    /// Checks arguments and returns them with their types.
    pub(crate) fn arguments(
        &mut self,
        arguments: &'a [Expression],
    ) -> Result<(Vec<JavaType>, Vec<hir::Expression>)> {
        let mut types = Vec::new();
        let mut values = Vec::new();
        for argument in arguments {
            let (ty, value) = self.argument(argument)?;
            types.push(ty);
            values.push(value);
        }
        Ok((types, values))
    }

    /// Chooses the method or constructor that takes arguments of the given types. The first
    /// `hidden` types are not shown in messages.
    pub(crate) fn select(
        &self,
        position: Position,
        class: ClassIndex,
        candidates: &[Candidate<'_, 'a>],
        (types, hidden): (&[JavaType], usize),
        explicit: &[JavaType],
        expected: Context,
    ) -> Result<Chosen> {
        let widens = |from: &[JavaType], to: &[JavaType]| {
            from.len() == to.len() && from.iter().zip(to).all(|(from, to)| from.widens_to(*to))
        };
        // Like `widens`, but also between primitive types and objects.
        let adapts = |from: &[JavaType], to: &[JavaType]| {
            from.len() == to.len() && from.iter().zip(to).all(|(from, to)| from.adapts_to(*to))
        };
        let accessible: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                !candidate.method.is_private || self.is_friend(candidate.declaring)
            })
            .collect();
        // Java prefers methods that take the arguments as they are, then those that take them
        // as objects or primitive values. Only without any does it collect the last ones in an
        // array.
        let mut applicable = Vec::new();
        for (boxes, collects) in [(false, false), (true, false), (true, true)] {
            for &(index, candidate) in &accessible {
                let parameters = if collects {
                    // One more than there are arguments, which breaks ties.
                    expanded(candidate, types.len() + 1)
                } else {
                    Some(candidate.parameters.clone())
                };
                let Some(parameters) = parameters else {
                    continue;
                };
                if parameters.len() != types.len() + usize::from(collects) {
                    continue;
                }
                let used = &parameters[..types.len()];
                let inferred = if candidate.variables.is_empty() {
                    None
                } else if explicit.is_empty() {
                    let result = candidate.result;
                    match infer(&candidate.variables, used, types, result, expected) {
                        Some(inferred) => Some(inferred),
                        None => continue,
                    }
                } else if explicit.len() == candidate.variables.len() {
                    match Inferred::explicit(&candidate.variables, explicit) {
                        Some(inferred) => Some(inferred),
                        None => continue,
                    }
                } else {
                    continue;
                };
                let view = |&ty: &JavaType| match &inferred {
                    Some(inferred) => ty.substitute(&inferred.types, Side::In),
                    None => ty,
                };
                let parameters: Vec<_> = parameters.iter().map(view).collect();
                let used = &parameters[..types.len()];
                if widens(types, used) || (boxes && adapts(types, used)) {
                    applicable.push((index, collects, parameters, inferred));
                }
            }
            if !applicable.is_empty() {
                break;
            }
        }
        // The most specific method could pass its arguments on to all others.
        let is_specific = |parameters: &[JavaType]| {
            let mut others = applicable.iter();
            others.all(|(_, _, other, _)| widens(parameters, other))
        };
        let mut specific = applicable
            .iter()
            .filter(|(_, _, parameters, _)| is_specific(parameters));
        if let (Some((index, collects, _, inferred)), None) = (specific.next(), specific.next()) {
            let candidate = &candidates[*index];
            let parameters = candidate.parameters.iter().map(|ty| match inferred {
                Some(inferred) => ty.substitute(&inferred.types, Side::In),
                None => *ty,
            });
            return Ok(Chosen {
                index: *index,
                collects: *collects,
                parameters: parameters.collect(),
                result: candidate.result.map(|ty| match inferred {
                    Some(inferred) => inferred.result(ty, expected),
                    None => ty,
                }),
            });
        }
        let info = &self.classes.list[class.0];
        let class_name = info.name.trim_start_matches('$');
        let name = candidates
            .first()
            .map_or(class_name, |candidate| candidate.method.name);
        let shown: Vec<String> = types[hidden..].iter().map(ToString::to_string).collect();
        let call = format!("{name}({})", shown.join(", "));
        if !applicable.is_empty() {
            return position.semantic(format!("the call `{call}` is ambiguous"));
        }
        if info.is_library {
            return position.unsupported(format!("the method `{class_name}.{call}`"));
        }
        position.semantic(format!(
            "class `{class_name}` has no accessible method that matches `{call}`"
        ))
    }

    /// Checks a call of a method of a class. The methods of `String` are declared in
    /// the library with the string as their first parameter.
    pub(crate) fn invoke(
        &mut self,
        position: Position,
        receiver_type: JavaType,
        receiver: Receiver,
        (name, type_arguments, arguments): (&str, &[ast::TypeName], &'a [Expression]),
        expected: Context,
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let classes = self.classes;
        let index = match receiver_type {
            JavaType::Class(class) => ClassIndex(class.index as usize),
            _ => classes
                .in_library("$String")
                .expect("the library has the classes that the compiler uses"),
        };
        let class = &classes.list[index.0];
        let class_name = class.name.trim_start_matches('$');
        let found = classes.methods(index, name);
        let candidates: Vec<_> = found
            .iter()
            .map(|&method| Candidate::new(receiver_type, method, classes.method(method)))
            .collect();
        let explicit: Result<Vec<_>> = type_arguments.iter().map(|ty| self.resolve(ty)).collect();
        let explicit = explicit?;
        if candidates.is_empty() {
            let is_inherited = ["getClass", "clone", "notify", "notifyAll", "wait"].contains(&name);
            let is_inherited =
                is_inherited || (class.source.is_enum() && name == "getDeclaringClass");
            let is_incomplete = class.is_library && index != OBJECT_CLASS;
            return if is_incomplete || is_inherited {
                position.unsupported(format!("the method `{class_name}.{name}`"))
            } else {
                position.semantic(format!("class `{class_name}` has no method `{name}`"))
            };
        }

        let mut before = Vec::new();
        let mut types = Vec::new();
        let mut values = Vec::new();
        // An object to check for null after the arguments are evaluated.
        let mut checked = None;
        let mut object = None;
        let is_super = matches!(receiver, Receiver::Super(_));
        match receiver {
            Receiver::None => {}
            Receiver::This(this) | Receiver::Super(this) => object = Some(this),
            Receiver::Object(value) => {
                let value = self.hold(classes.raw_type(index), value, &mut before);
                checked = Some(value.clone());
                object = Some(value);
            }
            Receiver::Text(value) => {
                let value = self.hold(JavaType::String, value, &mut before);
                checked = Some(value.clone());
                types.push(JavaType::String);
                values.push(value);
            }
        }
        let hidden = types.len();
        let (argument_types, argument_values) = self.arguments(arguments)?;
        types.extend(argument_types);
        values.extend(argument_values);
        let shown = (&types[..], hidden);
        let chosen = self.select(position, index, &candidates, shown, &explicit, expected)?;
        let (declaring, method) = {
            let candidate = &candidates[chosen.index];
            (candidate.declaring, candidate.method)
        };
        self.throws(&method.throws, position);
        if is_super && method.is_abstract {
            return position.semantic(format!("method `{name}` of the superclass is abstract"));
        }
        if method.is_static && object.take().is_some() {
            // Java evaluates the object but does not use it.
            checked = None;
        }
        if !method.is_static && object.is_none() {
            return position.semantic(format!("method `{name}` needs an object"));
        }

        let mut arguments = self.pass(method, &chosen, &types, values);
        // The class is initialized, and the object checked, after the arguments are
        // evaluated.
        let initialization = method
            .is_static
            .then(|| self.initialization(declaring))
            .flatten();
        if initialization.is_some() || checked.is_some() {
            arguments = arguments
                .into_iter()
                .zip(&method.parameters)
                .map(|(value, &ty)| self.hold(ty, value, &mut before))
                .collect();
        }
        before.extend(initialization);
        if let Some(checked) = checked {
            before.push(self.check_null(&checked)?);
        }
        let mut call = match object {
            Some(object) if is_super || method.is_private => {
                self.direct_call(found[chosen.index], object, arguments, &method.parameters)
            }
            Some(object) => self.virtual_call(index, found[chosen.index], object, arguments),
            None => self.callee(declaring, method, arguments),
        };
        call.location = self.location(position);
        if let (Some(declared), Some(result)) = (method.result, chosen.result) {
            call = self.refine(call, declared, result);
        }
        Ok((chosen.result, sequence(before, call)))
    }

    /// Converts a value of the type that a declaration has in compiled code to the one that
    /// type arguments give it. This only fails for objects that got there through unchecked
    /// conversions.
    pub(crate) fn refine(
        &mut self,
        value: hir::Expression,
        declared: JavaType,
        ty: JavaType,
    ) -> hir::Expression {
        let (from, to) = (declared.erased(), ty.erased());
        if from == to || !to.is_reference() {
            value
        } else {
            self.checked_cast(value, from, to)
        }
    }

    /// Converts arguments to the types of a method's parameters, also collecting the last ones
    /// in an array if the chosen method needs that.
    fn pass(
        &mut self,
        method: &Method<'a>,
        chosen: &Chosen,
        types: &[JavaType],
        mut values: Vec<hir::Expression>,
    ) -> Vec<hir::Expression> {
        let mut collected = None;
        if chosen.collects
            && let Some((&array, first)) = chosen.parameters.split_last()
            && let Some(element) = array.element()
        {
            let rest = values.split_off(first.len());
            let length = Box::new(constant(Constant::I64(
                i64::try_from(rest.len()).unwrap_or(i64::MAX),
            )));
            let array = array.erased();
            self.classes.note_array(array);
            let kind = hir::ExpressionKind::NewArray(array.heap_type(), length);
            let mut statements = Vec::new();
            let array = self.hold(array, expression(array.nir(), kind), &mut statements);
            for (index, (value, &from)) in (0..).zip(rest.into_iter().zip(&types[first.len()..])) {
                let index = constant(Constant::I64(index));
                let value = self.adapt(value, from, element);
                statements.push(array_set(array.clone(), index, value, element));
            }
            collected = Some(sequence(statements, array));
        }
        let values = values.into_iter().zip(types.iter().zip(&chosen.parameters));
        values
            .map(|(value, (&from, &to))| self.adapt(value, from, to))
            .chain(collected)
            .zip(&method.parameters)
            .map(|(value, declared)| as_type(value, declared.erased()))
            .collect()
    }

    /// Calls exactly the given method on an object. The arguments have the types of the
    /// parameters `declared`, which may belong to a method that it overrides.
    fn direct_call(
        &mut self,
        method: (ClassIndex, usize),
        object: hir::Expression,
        arguments: Vec<hir::Expression>,
        declared: &[JavaType],
    ) -> hir::Expression {
        let parameters = &self.classes.method(method).parameters;
        let types = declared.iter().zip(parameters);
        let mut arguments: Vec<_> = arguments
            .into_iter()
            .zip(types)
            .map(|(value, (&from, &to))| self.refine(value, from, to))
            .collect();
        let object = as_type(object, self.classes.class_type(method.0));
        arguments.insert(0, object);
        self.callee(method.0, self.classes.method(method), arguments)
    }

    /// Calls the method that overrides the given one for the class of the object. The
    /// object is not null and belongs to `class`, which can be a subclass of the one
    /// that declares the method.
    pub(crate) fn virtual_call(
        &mut self,
        class: ClassIndex,
        method: (ClassIndex, usize),
        object: hir::Expression,
        mut arguments: Vec<hir::Expression>,
    ) -> hir::Expression {
        let info = self.classes.method(method);
        let mut choices = self.implementations(class, method);
        if self.string_method(class, info).is_none() && choices.len() == 1 {
            // All objects have the same method.
            let (implementation, _) = choices.remove(0);
            let mut call = self.direct_call(implementation, object, arguments, &info.parameters);
            if let (Some(result), Some(_)) = (info.result, call.ty) {
                call = as_type(call, result);
            }
            return call;
        }
        arguments.insert(0, as_type(object, self.classes.class_type(class)));
        hir::Expression {
            ty: info.result.map(JavaType::nir),
            kind: hir::ExpressionKind::Call(self.classes.dispatcher(class, method), arguments),
            location: None,
        }
    }

    /// Lists the methods that a call can lead to, each with the classes of the objects
    /// for which it does.
    fn implementations(
        &self,
        class: ClassIndex,
        method: (ClassIndex, usize),
    ) -> Vec<((ClassIndex, usize), Vec<ClassIndex>)> {
        let mut choices: Vec<((ClassIndex, usize), Vec<ClassIndex>)> = Vec::new();
        for instance in self.classes.instances(class) {
            let Some(found) = self.classes.implementation(instance, method) else {
                continue;
            };
            match choices.iter_mut().find(|(other, _)| *other == found) {
                Some((_, instances)) => instances.push(instance),
                None => choices.push((found, vec![instance])),
            }
        }
        choices
    }

    /// Creates the function that calls the right method for the class of an object. The
    /// whole program is known, so it can list all classes; LLVM turns that into a jump
    /// table where it helps.
    pub(crate) fn dispatcher(mut self, method: (ClassIndex, usize)) -> hir::Function {
        let info = self.classes.method(method);
        let ty = self.classes.class_type(self.class);
        let object = self.new_local("this", ty, true);
        let object = expression(ty.nir(), hir::ExpressionKind::Local(object));
        let mut arguments = Vec::new();
        for (index, &ty) in info.parameters.iter().enumerate() {
            let local = self.new_local(&format!("argument{index}"), ty, true);
            arguments.push(expression(ty.nir(), hir::ExpressionKind::Local(local)));
        }
        let parameter_count = self.hir_locals.len();

        let mut body = Vec::new();
        let kind = hir::ExpressionKind::TypeOf(Box::new(object.clone()));
        let index = self.hold(JavaType::Int, expression(Type::I32, kind), &mut body);
        let finish = |call: hir::Expression| match info.result {
            Some(result) => vec![hir::Statement::Return(Some(as_type(call, result)))],
            None => vec![
                hir::Statement::Expression(call),
                hir::Statement::Return(None),
            ],
        };
        let mut choices = self.implementations(self.class, method);
        if self.class == OBJECT_CLASS {
            // Arrays are objects, too. They use the methods of `Object`, which come first here
            // and last below.
            choices.reverse();
        }
        {
            if let Some(call) = self.string_call(self.class, info, &object, &arguments) {
                let condition = compare(
                    IntPredicate::Eq,
                    index.clone(),
                    type_index(JavaType::String),
                );
                body.push(hir::Statement::If {
                    condition,
                    then_body: finish(call),
                    else_body: Vec::new(),
                });
            }
        }
        let last = choices.pop();
        for (implementation, instances) in choices {
            let conditions = instances.into_iter().map(|class| {
                let ty = self.classes.class_type(class);
                compare(IntPredicate::Eq, index.clone(), type_index(ty))
            });
            let condition = conditions.reduce(|left, right| {
                let kind = hir::ExpressionKind::Or(Box::new(left), Box::new(right));
                expression(Type::Bool, kind)
            });
            if let Some(condition) = condition {
                let call = self.direct_call(
                    implementation,
                    object.clone(),
                    arguments.clone(),
                    &info.parameters,
                );
                body.push(hir::Statement::If {
                    condition,
                    then_body: finish(call),
                    else_body: Vec::new(),
                });
            }
        }
        match last {
            Some((implementation, _)) => {
                let call = self.direct_call(implementation, object, arguments, &info.parameters);
                body.extend(finish(call));
            }
            // No class implements the method, so there are no objects.
            None => body.push(hir::Statement::Unreachable),
        }
        hir::Function {
            name: format!(
                "{}.{}#{} virtual",
                self.classes.list[self.class.0].name, info.name, method.1
            ),
            parameter_count,
            locals: self.hir_locals,
            result: info.result.map(JavaType::nir),
            is_traced: false,
            body,
        }
    }

    /// Finds the method of `String` that overrides one of a class or interface that `String`
    /// extends.
    fn string_method(
        &self,
        class: ClassIndex,
        method: &Method<'a>,
    ) -> Option<(ClassIndex, &'c Method<'a>)> {
        let number = u32::try_from(class.0).ok()?;
        JavaType::String.as_super(number)?;
        let strings = self.classes.in_library("$String")?;
        let view = |&ty: &JavaType| member_type(JavaType::String, number, ty, Side::Out).erased();
        let parameters: Vec<_> = method.parameters.iter().map(view).collect();
        let classes = self.classes;
        let mut methods = classes.list[strings.0].methods.iter();
        let found = methods.find(|other| {
            other.name == method.name && other.parameters.get(1..) == Some(&parameters[..])
        })?;
        Some((strings, found))
    }

    fn string_call(
        &mut self,
        class: ClassIndex,
        method: &Method<'a>,
        object: &hir::Expression,
        arguments: &[hir::Expression],
    ) -> Option<hir::Expression> {
        let (strings, found) = self.string_method(class, method)?;
        let mut values = vec![as_type(object.clone(), JavaType::String)];
        let types = method.parameters.iter().zip(&found.parameters[1..]);
        for (value, (&from, &to)) in arguments.iter().zip(types) {
            values.push(self.refine(value.clone(), from, to));
        }
        Some(self.callee(strings, found, values))
    }

    /// Creates the function that returns the name of an object's class, given the types of all
    /// arrays that the program creates.
    pub(crate) fn type_name(mut self, arrays: &[JavaType]) -> hir::Function {
        let object = self.new_local("object", OBJECT, true);
        let object = expression(OBJECT.nir(), hir::ExpressionKind::Local(object));
        let mut body = Vec::new();
        let kind = hir::ExpressionKind::TypeOf(Box::new(object));
        let index = self.hold(JavaType::Int, expression(Type::I32, kind), &mut body);
        let text = |text: &str| Some(string(&text.encode_utf16().collect::<Vec<_>>()));
        let classes = self.classes.instances(OBJECT_CLASS).into_iter();
        let classes = classes.map(|class| self.classes.class_type(class));
        for ty in classes
            .chain([JavaType::String])
            .chain(arrays.iter().copied())
        {
            let name = self.classes.name_of(ty);
            body.push(hir::Statement::If {
                condition: compare(IntPredicate::Eq, index.clone(), type_index(ty)),
                then_body: vec![hir::Statement::Return(text(&name))],
                else_body: Vec::new(),
            });
        }
        body.push(hir::Statement::Return(text("array")));
        hir::Function {
            name: "<type name>".to_owned(),
            parameter_count: 1,
            locals: self.hir_locals,
            result: Some(JavaType::String.nir()),
            is_traced: false,
            body,
        }
    }

    /// Creates the function that checks whether an array can hold an object, given the types of
    /// all arrays that the program creates.
    pub(crate) fn store_check(mut self, arrays: &[JavaType]) -> hir::Function {
        let [array, value] = ["array", "value"].map(|name| {
            let local = self.new_local(name, OBJECT, true);
            expression(OBJECT.nir(), hir::ExpressionKind::Local(local))
        });
        let mut body = Vec::new();
        let kind = hir::ExpressionKind::TypeOf(Box::new(array));
        let index = self.hold(JavaType::Int, expression(Type::I32, kind), &mut body);
        for &array in arrays {
            let Some(element) = array
                .element()
                .filter(|&ty| ty.is_reference() && ty != OBJECT)
            else {
                continue;
            };
            let kind =
                hir::ExpressionKind::InstanceOf(element.heap_type(), Box::new(value.clone()));
            let is_same = compare(IntPredicate::Eq, index.clone(), type_index(array));
            let error = self.library_call("$Throw", "arrayStore", &[OBJECT], vec![value.clone()]);
            body.push(hir::Statement::If {
                condition: is_same,
                then_body: vec![hir::Statement::If {
                    condition: expression(Type::Bool, kind),
                    then_body: vec![hir::Statement::Return(None)],
                    else_body: vec![hir::Statement::Expression(error)],
                }],
                else_body: Vec::new(),
            });
        }
        hir::Function {
            name: "<check store>".to_owned(),
            parameter_count: 2,
            locals: self.hir_locals,
            result: None,
            is_traced: false,
            body,
        }
    }

    /// Creates the function that names functions in stack traces, given all functions of the
    /// program and the path of its source file.
    pub(crate) fn describe(
        mut self,
        functions: &[(ClassIndex, Code<'a>)],
        path: &str,
    ) -> hir::Function {
        let number = self.new_local("method", JavaType::Int, true);
        let number = expression(Type::I32, hir::ExpressionKind::Local(number));
        let case = |label: i32, is_default, name: &str| {
            let name = string(&name.encode_utf16().collect::<Vec<_>>());
            hir::Case {
                labels: vec![Constant::I32(label)],
                is_default,
                body: vec![hir::Statement::Return(Some(name))],
            }
        };
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let mut cases = vec![case(-1, true, file)];
        for (index, &(class, code)) in (0..).zip(functions) {
            let name = match code {
                _ if self.classes.list[class.0].is_library => continue,
                Code::Method(method) => &method.name,
                Code::Constructor(_) => "<init>",
                Code::Initializer => "<clinit>",
                Code::Dispatch(..) | Code::TypeName | Code::Describe | Code::CheckStore => continue,
            };
            let is_hidden = name == "<init>" && self.classes.is_exception(class);
            let mark = if is_hidden { "!" } else { "" };
            let class = self.classes.runtime_name(class);
            cases.push(case(index, false, &format!("{mark}{class}.{name}")));
        }
        let id = self.new_target_id();
        hir::Function {
            name: "<describe>".to_owned(),
            parameter_count: 1,
            locals: self.hir_locals,
            result: Some(JavaType::String.nir()),
            is_traced: false,
            body: vec![
                hir::Statement::Switch(hir::Switch {
                    id,
                    value: number,
                    cases,
                }),
                hir::Statement::Unreachable,
            ],
        }
    }

    /// Converts a value as a cast does, checking the class of objects at run time.
    pub(crate) fn cast(
        &mut self,
        value: hir::Expression,
        from: JavaType,
        to: JavaType,
        position: Position,
    ) -> Result<hir::Expression> {
        if from.adapts_to(to) {
            return Ok(self.adapt(value, from, to));
        }
        if let Some(class) = to.boxed().filter(|class| from.can_be(*class))
            && from.unboxed().is_none()
        {
            // The object has to be of the class for exactly this type.
            let object = self.cast(value, from, class, position)?;
            return Ok(self.adapt(object, class, to));
        }
        if !from.can_be(to) {
            return cast(value, from, to, position);
        }
        // Type arguments cannot be checked.
        let (from, to) = (from.erased(), to.erased());
        Ok(if from.widens_to(to) {
            convert(value, from, to)
        } else {
            self.checked_cast(value, from, to)
        })
    }

    /// Converts a reference to a subtype, throwing if the object does not have it.
    fn checked_cast(
        &mut self,
        value: hir::Expression,
        from: JavaType,
        to: JavaType,
    ) -> hir::Expression {
        let location = value.location;
        let mut statements = Vec::new();
        let value = self.hold(from, value, &mut statements);
        let is_null = compare(IntPredicate::Eq, value.clone(), constant(from.zero()));
        let kind = hir::ExpressionKind::InstanceOf(to.heap_type(), Box::new(value.clone()));
        let is_instance = expression(Type::Bool, kind);
        let kind = hir::ExpressionKind::Or(Box::new(is_null), Box::new(is_instance));
        let name = self.classes.name_of(to);
        let name = string(&name.encode_utf16().collect::<Vec<_>>());
        let types = [OBJECT, JavaType::String];
        let arguments = vec![convert(value.clone(), from, OBJECT), name];
        let call = self.library_call("$Throw", "classCast", &types, arguments);
        statements.push(hir::Statement::If {
            condition: expression(Type::Bool, kind),
            then_body: Vec::new(),
            else_body: vec![
                hir::Statement::Expression(call),
                hir::Statement::Unreachable,
            ],
        });
        let mut value = sequence(statements, convert(value, from, to));
        value.location = location;
        value
    }

    /// Checks a constructor call for an object that already exists. The type has arguments, if
    /// its class is generic, unless they have to be inferred. Returns the type with
    /// them, and no call if there is no code to run.
    pub(crate) fn construct(
        &mut self,
        position: Position,
        ty: JavaType,
        object: hir::Expression,
        arguments: &'a [Expression],
        inferred_for: Option<Context>,
    ) -> Result<(JavaType, Option<hir::Expression>)> {
        let classes = self.classes;
        let JavaType::Class(class_type) = ty else {
            return position.semantic(format!("{ty} has no constructor"));
        };
        let class = ClassIndex(class_type.index as usize);
        let own_type = classes.class_type(class);
        let constructors = classes.list[class.0].constructors.iter();
        let candidates: Vec<_> = constructors
            .enumerate()
            .map(|(index, method)| {
                if inferred_for.is_none() {
                    return Candidate::new(ty, (class, index), method);
                }
                // The variables of the class are those of the constructor.
                Candidate {
                    variables: classes.list[class.0].parameters.clone(),
                    result: Some(own_type),
                    ..Candidate::new(own_type, (class, index), method)
                }
            })
            .collect();
        let (types, values) = self.arguments(arguments)?;
        let expected = inferred_for.unwrap_or_default();
        let chosen = self.select(position, class, &candidates, (&types, 0), &[], expected)?;
        let constructor = candidates[chosen.index].method;
        let ty = chosen.result.unwrap_or(ty);
        self.throws(&constructor.throws, position);
        if !classes.needs_constructor(class) {
            return Ok((ty, None));
        }
        let values = self.pass(constructor, &chosen, &types, values);
        let arguments = [object].into_iter().chain(values).collect();
        let mut call = self.callee(class, constructor, arguments);
        call.location = self.location(position);
        Ok((ty, Some(call)))
    }

    /// Checks the creation of an object.
    pub(crate) fn new_object(
        &mut self,
        position: Position,
        name: &ast::TypeName,
        arguments: &'a [Expression],
    ) -> Result<(JavaType, hir::Expression)> {
        let expected = std::mem::take(&mut self.expected);
        let is_diamond = name.arguments.as_ref().is_some_and(Vec::is_empty);
        let ty = if is_diamond {
            let name = ast::TypeName {
                arguments: None,
                ..name.clone()
            };
            self.resolve(&name)?
        } else {
            self.resolve(name)?
        };
        let JavaType::Class(class) = ty else {
            if matches!(ty, JavaType::Variable(_)) {
                return position.semantic(format!("cannot create objects of the variable `{ty}`"));
            }
            return self.new_string(position, ty, arguments);
        };
        if class
            .arguments
            .iter()
            .any(|ty| matches!(ty, JavaType::Wildcard(..)))
        {
            return position.semantic(format!(
                "cannot create objects of {ty}, which has a wildcard"
            ));
        }
        let class = ClassIndex(class.index as usize);
        let info = &self.classes.list[class.0];
        if info.source.is_enum() {
            return position.semantic(format!("cannot create objects of {ty}, which is an enum"));
        }
        if info.source.is_abstract {
            return position.semantic(format!("cannot create objects of {ty}, which is abstract"));
        }
        if is_diamond && info.parameters.is_empty() {
            return position.semantic(format!("`{ty}` does not take type arguments"));
        }
        let mut statements: Vec<_> = self.initialization(class).into_iter().collect();
        let object = expression(ty.nir(), hir::ExpressionKind::NewObject(ty.heap_type()));
        let object = self.hold(ty, object, &mut statements);
        let inferred_for = is_diamond.then_some(expected);
        let (ty, call) = self.construct(position, ty, object.clone(), arguments, inferred_for)?;
        statements.extend(call.map(hir::Statement::Expression));
        Ok((ty, sequence(statements, object)))
    }

    /// Checks the creation of an enum constant, given its name and number, the arguments of
    /// the constructor and the class for its body.
    pub(crate) fn enum_constant(
        &mut self,
        position: Position,
        (name, ordinal): (&str, i32),
        arguments: &'a [Expression],
        body: Option<&str>,
    ) -> Result<(JavaType, hir::Expression)> {
        let classes = self.classes;
        let own_type = classes.class_type(self.class);
        let class = body
            .and_then(|body| classes.find_nested(self.class, body))
            .unwrap_or(self.class);
        let ty = classes.class_type(class);
        let mut statements: Vec<_> = self.initialization(class).into_iter().collect();
        let object = expression(ty.nir(), hir::ExpressionKind::NewObject(ty.heap_type()));
        let object = self.hold(ty, object, &mut statements);
        let name = string(&name.encode_utf16().collect::<Vec<_>>());
        for (field, value) in [
            ("name", name),
            ("ordinal", constant(Constant::I32(ordinal))),
        ] {
            let (field, ty) = self.enum_field(field);
            let kind =
                hir::ExpressionKind::SetField(Box::new(object.clone()), field, Box::new(value));
            statements.push(hir::Statement::Expression(expression(ty.nir(), kind)));
        }
        let own = as_type(object.clone(), own_type);
        let (_, call) = self.construct(position, own_type, own.clone(), arguments, None)?;
        statements.extend(call.map(hir::Statement::Expression));
        if class != self.class && classes.initializes_fields(class) {
            let constructor = &classes.list[class.0].constructors[0];
            let call = self.callee(class, constructor, vec![object]);
            statements.push(hir::Statement::Expression(call));
        }
        Ok((own_type, sequence(statements, own)))
    }

    /// Finds a field of the library's class `Enum`.
    fn enum_field(&self, name: &str) -> (FieldIndex, JavaType) {
        let class = self.classes.in_library("Enum");
        class
            .and_then(|class| self.classes.find_field(class, name))
            .and_then(|(class, field)| {
                let field = &self.classes.list[class.0].fields[field];
                Some((field.member?, field.ty))
            })
            .expect("the library has the fields that the compiler uses")
    }

    /// Creates an expression for the number of an enum constant, which is checked for null.
    pub(crate) fn ordinal(
        &mut self,
        ty: JavaType,
        value: hir::Expression,
    ) -> Result<hir::Expression> {
        let mut statements = Vec::new();
        let value = self.hold(ty, value, &mut statements);
        statements.push(self.check_null(&value)?);
        let (field, ty) = self.enum_field("ordinal");
        let kind = hir::ExpressionKind::GetField(Box::new(value), field);
        Ok(sequence(statements, expression(ty.nir(), kind)))
    }

    /// Checks `new String(...)`, which always creates another string.
    pub(crate) fn new_string(
        &mut self,
        position: Position,
        ty: JavaType,
        arguments: &'a [Expression],
    ) -> Result<(JavaType, hir::Expression)> {
        let (types, mut values) = self.arguments(arguments)?;
        let value = match (ty, &types[..]) {
            (JavaType::String, []) => join(string(&[]), string(&[])),
            (JavaType::String, [JavaType::String]) => {
                let mut statements = Vec::new();
                let value = self.hold(JavaType::String, values.remove(0), &mut statements);
                statements.push(self.check_null(&value)?);
                sequence(statements, join(value, string(&[])))
            }
            (JavaType::String, [array]) if array.element() == Some(JavaType::Char) => {
                self.library_call("String", "valueOf", &types, values)
            }
            _ => {
                let types: Vec<String> = types.iter().map(ToString::to_string).collect();
                return position.unsupported(format!("`new {ty}({})`", types.join(", ")));
            }
        };
        Ok((JavaType::String, value))
    }

    /// Checks an argument of a call. Java would convert each result of a switch to
    /// the type of the parameter, which is only known once an overload is chosen.
    pub(crate) fn argument(
        &mut self,
        source: &'a Expression,
    ) -> Result<(JavaType, hir::Expression)> {
        if let ExpressionKind::Switch(switch) = &source.kind {
            return self.switch_argument(source.position, switch);
        }
        if matches!(
            source.kind,
            ExpressionKind::Call { .. }
                | ExpressionKind::MethodCall { .. }
                | ExpressionKind::New(..)
        ) {
            self.expected = Context::Argument;
        }
        self.expression(source)
    }
}

/// A method that a call could mean, with the types that the receiver's type arguments give
/// it.
pub(crate) struct Candidate<'m, 'a> {
    declaring: ClassIndex,
    method: &'m Method<'a>,
    variables: Vec<JavaType>,
    parameters: Vec<JavaType>,
    result: Option<JavaType>,
}

impl<'m, 'a> Candidate<'m, 'a> {
    fn new(receiver: JavaType, (class, _): (ClassIndex, usize), method: &'m Method<'a>) -> Self {
        let number = u32::try_from(class.0).unwrap_or(u32::MAX);
        let view = |ty: JavaType, side| {
            if method.is_static {
                ty
            } else {
                member_type(receiver, number, ty, side)
            }
        };
        let parameters = method.parameters.iter();
        Self {
            declaring: class,
            method,
            variables: method.variables.clone(),
            parameters: parameters.map(|&ty| view(ty, Side::In)).collect(),
            result: method.result.map(|ty| view(ty, Side::Out)),
        }
    }
}

/// The method that a call means.
pub(crate) struct Chosen {
    /// The position among the candidates.
    index: usize,
    /// Whether the last arguments have to be collected in an array.
    collects: bool,
    /// The types of the parameters and the result for this call.
    parameters: Vec<JavaType>,
    result: Option<JavaType>,
}

/// The types of a method's parameters if the last one is replaced by its elements, as
/// often as it takes to have `count` in total. `None` unless it was declared with `...`
/// and at most the last of the `count` belongs to an argument that is missing.
fn expanded(candidate: &Candidate<'_, '_>, count: usize) -> Option<Vec<JavaType>> {
    let (last, first) = candidate.parameters.split_last()?;
    if !candidate.method.is_variable || first.len() >= count {
        return None;
    }
    let element = last.element()?;
    let rest = std::iter::repeat_n(element, count - first.len());
    Some(first.iter().copied().chain(rest).collect())
}
