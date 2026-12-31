//! Checks calls of methods and constructors, and creates the checks that programs
//! make at run time.

use neon_hir as hir;
use neon_nir::{Constant, FieldIndex, IntPredicate, Type};

use crate::ast::{self, Access, Expression, ExpressionKind};
use crate::check::{MethodChecker, Receiver, Result};
use crate::classes::{Callee, ClassIndex, Code, Intrinsic, Method, OBJECT_CLASS};
use crate::error::Position;
use crate::fold::integer_value;
use crate::generics::{Context, Inference, Inferred, Relation, Side, member_type};
use crate::lambdas::{Returned, needs_target};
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

    /// Whether the library has a method with exactly these parameter types.
    fn has_library_method(&self, class: &str, name: &str, types: &[JavaType]) -> bool {
        self.classes.in_library(class).is_some_and(|class| {
            let mut methods = self.classes.list[class.0].methods.iter();
            methods.any(|method| method.name == name && method.parameters == types)
        })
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
                    let call = (&**name, &type_arguments[..], Given::Sources(arguments));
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
                if self.is_standard_output(qualifier, name) {
                    return position
                        .semantic(format!("`System.out.{name}` does not return a value"));
                }
                let call = (&**name, &type_arguments[..], Given::Sources(arguments));
                let Some(first) = qualifier.first() else {
                    let mut class = self.find_visible_method(name);
                    if !self.classes.has_method(class, name)
                        && let Some(imported) = self.imported_method(name, position)?
                    {
                        class = imported;
                    }
                    let ty = self.classes.class_type(class);
                    let is_own = self.classes.is_subclass(self.class, class);
                    let (ty, receiver) = match self.this {
                        Some(this) if is_own => (ty, Receiver::This(self.local(this).1)),
                        _ => match self.outer_object(class) {
                            Some((ty, object)) if !is_own => (ty, Receiver::Object(object)),
                            _ => (ty, Receiver::None),
                        },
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
                            self.classes.explain(position, qualifier, self.class)?;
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
                let call = (&**name, &[][..], Given::Sources(arguments));
                return self.invoke(position, superclass, this, call, expected);
            }
            _ => return position.syntax("expected a method call"),
        };
        let ty = self.with_method(ty, name);
        let receiver = match ty {
            JavaType::String => Receiver::Text(value),
            JavaType::Class(_) => Receiver::Object(value),
            JavaType::Array(..) if name == "clone" => {
                let class = self
                    .classes
                    .in_library("Arrays")
                    .expect("the library has the classes that the compiler uses");
                let class = self.classes.raw_type(class);
                let call = ("$clone", &[][..], Given::Values(vec![ty], vec![value]));
                return self.invoke(position, class, Receiver::None, call, expected);
            }
            JavaType::Array(..) => {
                return position.unsupported(format!("the method `{name}` of {ty}"));
            }
            _ => return position.semantic(format!("{ty} has no method `{name}`")),
        };
        self.invoke(
            position,
            ty,
            receiver,
            (name, type_arguments, Given::Sources(arguments)),
            expected,
        )
    }

    /// The type to look for a method in: the type itself or, for a type variable, the first
    /// bound that has the method.
    pub(crate) fn with_method(&self, ty: JavaType, name: &str) -> JavaType {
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

    fn imported_method(&self, name: &str, position: Position) -> Result<Option<ClassIndex>> {
        let classes = self.classes;
        classes.find_import(name, self.class, position, |class| {
            let mut methods = classes.methods(class, name).into_iter();
            methods.any(|method| classes.method(method).is_static)
        })
    }

    /// Finds the innermost class around this code that has a method of this name.
    /// Without any, returns the class itself.
    pub(crate) fn find_visible_method(&self, name: &str) -> ClassIndex {
        let mut surrounding = Some(self.class);
        while let Some(class) = surrounding {
            if self.classes.has_method(class, name) {
                return class;
            }
            surrounding = self.classes.list[class.0].outer;
        }
        self.class
    }

    /// Checks arguments, except those that need to know the parameter they are passed to. If
    /// only one method comes into question, that includes calls.
    fn arguments(
        &mut self,
        given: Given<'a>,
        single: Option<Vec<JavaType>>,
    ) -> Result<Arguments<'a>> {
        let mut arguments = Arguments::default();
        match given {
            Given::Sources(sources) => {
                for (index, source) in sources.iter().enumerate() {
                    // What a call returns can depend on the type arguments that are expected.
                    let parameter = single.as_ref().and_then(|types| types.get(index));
                    let has_arguments = matches!(parameter,
                        Some(JavaType::Class(class)) if !class.arguments.is_empty());
                    let is_call = matches!(
                        source.kind,
                        ExpressionKind::Call { .. } | ExpressionKind::MethodCall { .. }
                    );
                    if needs_target(source)
                        || (is_call && has_arguments)
                        || (single.is_some() && has_functions(source))
                    {
                        arguments.push(
                            JavaType::Null,
                            constant(JavaType::Null.zero()),
                            Some(source),
                        );
                    } else {
                        let (ty, value) = self.argument(source)?;
                        arguments.push(ty, value, None);
                    }
                }
            }
            Given::Values(types, values) => {
                for (ty, value) in types.into_iter().zip(values) {
                    arguments.push(ty, value, None);
                }
            }
        }
        Ok(arguments)
    }

    /// Checks the arguments that were left open, now that the method is known, and learns about
    /// its type variables from them.
    fn complete(
        &mut self,
        position: Position,
        chosen: &mut Chosen,
        arguments: &mut Arguments<'a>,
    ) -> Result<()> {
        let mut pending: Vec<_> = (0..arguments.sources.len())
            .filter(|&index| arguments.sources[index].is_some())
            .collect();
        while !pending.is_empty() {
            // First those whose own arguments are known.
            let is_ready = |&index: &usize| {
                let Some(function) = self.function_type(chosen.formal(index)) else {
                    return true;
                };
                let is_open = |&ty: &JavaType| {
                    let inferred = chosen.inferred.as_ref();
                    inferred.is_some_and(|inferred| inferred.is_open(ty))
                };
                !function.parameters.iter().any(is_open)
            };
            let next = pending.iter().position(is_ready).unwrap_or(0);
            let index = pending.remove(next);
            let Some(source) = arguments.sources[index] else {
                continue;
            };
            let formal = chosen.formal(index);
            let (ty, value) = match &source.kind {
                ExpressionKind::Lambda(_) | ExpressionKind::MethodReference(_) => {
                    // For a type variable, the type that is expected of the call decides.
                    let target = match (&formal, &chosen.inferred) {
                        (JavaType::Variable(_), Some(inferred)) => inferred.known(formal),
                        _ => formal,
                    };
                    let Some(mut function) = self.function_type(target) else {
                        return source.position.semantic("a function cannot be passed here");
                    };
                    let formals = function.parameters.clone();
                    if let ExpressionKind::Lambda(lambda) = &source.kind {
                        for (parameter, &formal) in lambda.parameters.iter().zip(&formals) {
                            if let Some(ty) = &parameter.ty {
                                let ty = self.resolve(ty)?;
                                chosen.learn(formal, ty, Relation::Equal);
                            }
                        }
                    }
                    if let ExpressionKind::MethodReference(reference) = &source.kind
                        && let Some(&first) = formals.first()
                        && chosen
                            .inferred
                            .as_ref()
                            .is_some_and(|inferred| inferred.is_open(first))
                        && let Some(ty) = self.unbound_receiver(reference)
                    {
                        chosen.learn(first, ty, Relation::Equal);
                    }
                    let mut open_result = None;
                    if let Some(inferred) = &chosen.inferred {
                        let view = |ty: JavaType| ty.substitute(&inferred.types, Side::Out);
                        function.parameters = formals.iter().map(|&ty| view(ty)).collect();
                        if let Returned::Type(ty) = function.result {
                            function.result = if inferred.is_open(ty) {
                                open_result = Some(ty);
                                Returned::Open(inferred.known(ty))
                            } else {
                                Returned::Type(view(ty))
                            };
                        }
                    }
                    let (result, value) = self.function_object(source, &function)?;
                    if let (Some(formal), Some(result)) = (open_result, result) {
                        chosen.learn(formal, result.settled(), Relation::Above);
                    }
                    (None, value)
                }
                _ => {
                    let known = match &chosen.inferred {
                        Some(inferred) => inferred.known(formal),
                        None => formal,
                    };
                    if needs_target(source) {
                        (None, self.assigned_expression(source, known)?)
                    } else {
                        let is_open = |inferred: &Inferred| {
                            matches!(formal, JavaType::Variable(_)) && inferred.is_open(formal)
                        };
                        self.expected = if chosen.inferred.as_ref().is_some_and(is_open) {
                            Context::Argument
                        } else {
                            Context::Type(known)
                        };
                        let (ty, value) = self.expression(source)?;
                        chosen.learn(formal, ty, Relation::Above);
                        (Some(ty), value)
                    }
                }
            };
            arguments.values[index] = value;
            arguments.types[index] = ty.unwrap_or(JavaType::Null);
            arguments.is_function[index] = ty.is_none();
        }
        if chosen.inferred.is_none() && chosen.inference.is_some() {
            return position.semantic("no types suit the type variables of this call");
        }
        let formals: Vec<_> = (0..arguments.types.len())
            .map(|index| chosen.parameter(index))
            .collect();
        for (index, formal) in formals.into_iter().enumerate() {
            if arguments.is_function[index] {
                // It has been checked against exactly this type.
                arguments.types[index] = formal;
            } else if arguments.sources[index].is_some() {
                let from = arguments.types[index];
                if !from.adapts_to(formal) {
                    return position.semantic(format!("cannot convert {from} to {formal}"));
                }
            }
        }
        Ok(())
    }

    /// Chooses the method or constructor that takes arguments of the given types. The first
    /// `hidden` types are not shown in messages.
    pub(crate) fn select(
        &self,
        position: Position,
        class: ClassIndex,
        candidates: &[Candidate<'_, 'a>],
        (arguments, hidden): (&Arguments<'a>, usize),
        explicit: &[JavaType],
        expected: Context,
    ) -> Result<Chosen> {
        let types = &arguments.types[..];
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
                let (access, declaring) = (candidate.method.access, candidate.declaring);
                if candidate.is_super && access == Access::Protected {
                    // This includes constructors for anonymous classes, which are not known here.
                    true
                } else if candidate.is_super || candidate.method.is_static {
                    self.classes.can_access(access, declaring, self.class)
                } else {
                    self.classes
                        .can_access_through(access, declaring, class, self.class)
                }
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
                let mut sources = arguments.sources.iter().zip(used);
                if !sources.all(|(source, &ty)| source.is_none_or(|source| self.fits(source, ty))) {
                    continue;
                }
                let mut inference = None;
                let inferred = if candidate.variables.is_empty() {
                    None
                } else if explicit.is_empty() {
                    let result = candidate.result;
                    let variables = &candidate.variables;
                    let known = Inference::new(variables, used, types, result, expected);
                    let Some(inferred) = known.solve() else {
                        continue;
                    };
                    inference = Some(known);
                    Some(inferred)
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
                    applicable.push((index, collects, parameters, inferred, inference));
                }
            }
            if !applicable.is_empty() {
                break;
            }
        }
        // A function that returns something is more specific than one that does not.
        let returns_more = |from: JavaType, to: JavaType| {
            let returns = |ty| {
                let function = self.function_type(ty);
                function.map(|function| !matches!(function.result, Returned::Nothing))
            };
            (returns(from), returns(to)) == (Some(true), Some(false))
        };
        // The most specific method could pass its arguments on to all others.
        let is_specific = |parameters: &[JavaType]| {
            let mut others = applicable.iter();
            others.all(|(_, _, other, ..)| {
                let mut pairs = parameters.iter().zip(other).enumerate();
                // There can be one more parameter than arguments.
                let is_function = |index| matches!(arguments.sources.get(index), Some(Some(_)));
                widens(parameters, other)
                    || parameters.len() == other.len()
                        && pairs.all(|(index, (&from, &to))| {
                            from.widens_to(to) || is_function(index) && returns_more(from, to)
                        })
            })
        };
        // Where types are inferred, methods can come out the same. Then a type variable alone
        // is less specific than any other declared type, such as `T...`.
        let is_variable = |index: usize, position: usize| {
            let candidate = &candidates[index];
            let formal = candidate.parameters.get(position);
            formal.is_some_and(|formal| candidate.variables.contains(formal))
        };
        let is_general = |index: usize| {
            let mut others = applicable.iter().map(|&(other, ..)| other);
            others.any(|other| {
                let mut positions = 0..types.len();
                positions
                    .any(|position| is_variable(index, position) && !is_variable(other, position))
            })
        };
        let mut specific: Vec<_> = applicable
            .iter()
            .filter(|(_, _, parameters, ..)| is_specific(parameters))
            .collect();
        if specific.len() > 1 {
            specific.retain(|(index, ..)| !is_general(*index));
        }
        let mut specific = specific.into_iter();
        if let (Some((index, collects, _, inferred, inference)), None) =
            (specific.next(), specific.next())
        {
            let candidate = &candidates[*index];
            if let Some(problem) = &candidate.method.problem {
                return Err(problem.clone());
            }
            return Ok(Chosen {
                index: *index,
                collects: *collects,
                formals: candidate.parameters.clone(),
                formal_result: candidate.result,
                expected,
                inferred: inferred.clone(),
                inference: inference.clone(),
            });
        }
        // The types of a method that is not known completely suit no arguments.
        if applicable.is_empty()
            && let Some(problem) = accessible
                .iter()
                .find_map(|(_, candidate)| candidate.method.problem.clone())
        {
            return Err(problem);
        }
        let info = &self.classes.list[class.0];
        let class_name = info.name.trim_start_matches('$');
        let name = candidates
            .first()
            .map_or(class_name, |candidate| candidate.method.name);
        let shown = types.iter().zip(&arguments.sources).skip(hidden);
        let shown: Vec<String> = shown
            .map(|(ty, source)| match source {
                Some(_) => "function".to_owned(),
                None => ty.to_string(),
            })
            .collect();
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
        (name, type_arguments, given): (&str, &[ast::TypeName], Given<'a>),
        expected: Context,
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let classes = self.classes;
        classes.note_call(position);
        let index = match receiver_type {
            JavaType::Class(class) => ClassIndex(class.index as usize),
            _ => classes
                .in_library("$String")
                .expect("the library has the classes that the compiler uses"),
        };
        let class = &classes.list[index.0];
        let class_name = class.name.trim_start_matches('$');
        let found = classes.methods(index, name);
        let is_super = matches!(receiver, Receiver::Super(_));
        let candidates: Vec<_> = found
            .iter()
            .map(|&method| Candidate {
                is_super,
                ..Candidate::new(receiver_type, method, classes.method(method))
            })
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
        let hidden = usize::from(receiver.is_text());
        let single = single_parameters(&candidates, given.len(), hidden);
        let mut hidden = None;
        // An object to check for null after the arguments are evaluated.
        let mut checked = None;
        let mut object = None;
        match receiver {
            Receiver::None => {}
            Receiver::This(this) | Receiver::Super(this) => object = Some(this),
            Receiver::Object(value) => {
                let ty = classes.raw_type(index);
                let value = self.hold(ty, as_type(value, ty), &mut before);
                checked = Some(value.clone());
                object = Some(value);
            }
            Receiver::Text(value) => {
                let value = self.hold(JavaType::String, value, &mut before);
                checked = Some(value.clone());
                hidden = Some(value);
            }
        }
        let mut arguments = self.arguments(given, single)?;
        let hidden_count = usize::from(hidden.is_some());
        if let Some(value) = hidden {
            arguments.insert(JavaType::String, value);
        }
        let shown = (&arguments, hidden_count);
        let mut chosen = self.select(position, index, &candidates, shown, &explicit, expected)?;
        self.complete(position, &mut chosen, &mut arguments)?;
        // The arguments can contain other calls.
        classes.note_call(position);
        let (declaring, method) = {
            let candidate = &candidates[chosen.index];
            (candidate.declaring, candidate.method)
        };
        if declaring == OBJECT_CLASS && method.name == "clone" {
            return position.unsupported("the method `Object.clone`");
        }
        self.throws(&chosen.throws(&method.throws), position);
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

        let mut arguments = self.pass(method, &chosen, &arguments.types, arguments.values);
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
            Some(object) if is_super || method.is_private() => {
                self.direct_call(found[chosen.index], object, arguments, &method.parameters)
            }
            Some(object) => self.virtual_call(index, found[chosen.index], object, arguments),
            None => self.callee(declaring, method, arguments),
        };
        call.location = self.location(position);
        let mut result = chosen.result();
        if declaring == OBJECT_CLASS && name == "getClass" {
            // The class of the object is not known, but what it extends.
            let bound = JavaType::wildcard(receiver_type.erased(), false);
            result = Some(self.class_of(bound));
        }
        if let (Some(declared), Some(result)) = (method.result, result) {
            call = self.refine(call, declared, result);
        }
        Ok((result, sequence(before, call)))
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
            && let Some((&array, first)) = chosen.parameters().split_last()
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
        let parameters = chosen.parameters();
        let values = values.into_iter().zip(types.iter().zip(&parameters));
        values
            .map(|(value, (&from, &to))| self.adapt(value, from, to))
            .chain(collected)
            .zip(&method.parameters)
            .map(|(value, declared)| as_type(value, declared.erased()))
            .collect()
    }

    /// Calls exactly the given method on an object. The arguments have the types of the
    /// parameters `declared`, which may belong to a method that it overrides.
    pub(crate) fn direct_call(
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
        let mut choices = self.implementations(self.classes.instances(class), method);
        if self.string_method(class, info).is_none()
            // Lambda expressions can implement interfaces, and not all are known yet.
            && !self.classes.list[class.0].source.is_interface
            && choices.len() == 1
        {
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

    /// Lists the methods that a call on objects of several classes can lead to, each with the
    /// classes for which it does.
    fn implementations(
        &self,
        instances: Vec<ClassIndex>,
        method: (ClassIndex, usize),
    ) -> Vec<((ClassIndex, usize), Vec<ClassIndex>)> {
        let mut choices: Vec<((ClassIndex, usize), Vec<ClassIndex>)> = Vec::new();
        for instance in instances {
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
        let instances = self.classes.created_instances(self.class);
        let mut choices = self.implementations(instances, method);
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
        self.lambda_calls(method, (&object, &index), &arguments, |condition, call| {
            body.push(hir::Statement::If {
                condition,
                then_body: finish(call),
                else_body: Vec::new(),
            });
        });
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
                "{}.{}#{}.{} virtual",
                self.classes.list[self.class.0].name, info.name, method.0.0, method.1
            ),
            parameter_count,
            locals: self.hir_locals,
            result: info.result.map(JavaType::nir),
            is_traced: false,
            is_uninterrupted: false,
            body,
        }
    }

    /// Creates the calls of a method for the objects of lambda expressions, each with the
    /// condition for it.
    fn lambda_calls(
        &mut self,
        method: (ClassIndex, usize),
        (object, index): (&hir::Expression, &hir::Expression),
        arguments: &[hir::Expression],
        mut add: impl FnMut(hir::Expression, hir::Expression),
    ) {
        let classes = self.classes;
        let info = classes.method(method);
        let lambdas = classes.lambdas.borrow().clone();
        for (number, lambda) in lambdas.into_iter().enumerate() {
            if lambda.function.is_none() || !classes.is_subclass(lambda.interface, self.class) {
                continue;
            }
            let Some(found) = classes.overriding(lambda.interface, method) else {
                continue;
            };
            let ty = classes.lambda_type(number);
            let call = match lambda.function {
                Some(function) if found == lambda.method => {
                    let target = classes.method(lambda.method);
                    let mut values = vec![as_type(object.clone(), ty)];
                    let types = info.parameters.iter().zip(&target.parameters);
                    for (value, (&from, &to)) in arguments.iter().zip(types) {
                        values.push(self.refine(value.clone(), from, to));
                    }
                    hir::Expression {
                        ty: target.result.map(JavaType::nir),
                        kind: hir::ExpressionKind::Call(function, values),
                        location: None,
                    }
                }
                _ => {
                    let found = classes.object_method(found).unwrap_or(found);
                    let object = object.clone();
                    self.direct_call(found, object, arguments.to_vec(), &info.parameters)
                }
            };
            add(
                compare(IntPredicate::Eq, index.clone(), type_index(ty)),
                call,
            );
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
        let classes = self.classes.created_instances(OBJECT_CLASS).into_iter();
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
        for (number, lambda) in self.classes.lambdas.borrow().iter().enumerate() {
            let ty = self.classes.lambda_type(number);
            let name = format!("{}$$Lambda", self.classes.runtime_name(lambda.class));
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
            is_uninterrupted: false,
            body,
        }
    }

    /// Creates the function that returns the constants of the enum with a name, or null.
    pub(crate) fn enum_constants(mut self) -> hir::Function {
        let name = self.new_local("name", JavaType::String, true);
        let name = expression(JavaType::String.nir(), hir::ExpressionKind::Local(name));
        let mut body = Vec::new();
        let array = OBJECT.array().unwrap_or(OBJECT);
        let classes = self.classes;
        for class in classes.known_enums() {
            let mut methods = classes.list[class.0].methods.iter();
            let Some(values) = methods.find(|method| method.name == "values") else {
                continue;
            };
            let text = classes.runtime_name(class);
            let text = string(&text.encode_utf16().collect::<Vec<_>>());
            let types = [JavaType::String; 2];
            let mut then_body: Vec<_> = self.initialization(class).into_iter().collect();
            let constants = as_type(self.callee(class, values, Vec::new()), array);
            then_body.push(hir::Statement::Return(Some(constants)));
            body.push(hir::Statement::If {
                condition: self.library_call("$String", "same", &types, vec![name.clone(), text]),
                then_body,
                else_body: Vec::new(),
            });
        }
        body.push(hir::Statement::Return(Some(constant(array.zero()))));
        hir::Function {
            name: "<enum constants>".to_owned(),
            parameter_count: 1,
            locals: self.hir_locals,
            result: Some(array.nir()),
            is_traced: false,
            is_uninterrupted: false,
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
            is_uninterrupted: false,
            body,
        }
    }

    /// Creates the function that names functions in stack traces and their files, given all
    /// functions of the program and the paths of its source files.
    pub(crate) fn describe(
        mut self,
        functions: &[(ClassIndex, Code<'a>)],
        paths: &[String],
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
        let mut cases = vec![case(-1, true, "")];
        for (index, &(class, code)) in (0..).zip(functions) {
            let lambda_name;
            let name = match code {
                _ if self.classes.list[class.0].is_library => continue,
                Code::Method(method) => &method.name,
                Code::Constructor(_) => "<init>",
                Code::Initializer => "<clinit>",
                Code::Lambda(number) => {
                    lambda_name = self.classes.lambdas.borrow()[number].trace_name.clone();
                    &lambda_name
                }
                Code::Dispatch(..)
                | Code::TypeName
                | Code::Describe
                | Code::CheckStore
                | Code::EnumConstants => continue,
            };
            let is_hidden = name == "<init>" && self.classes.is_exception(class);
            let mark = if is_hidden { "!" } else { "" };
            let file = self.classes.list[class.0].source.position.file;
            let path = paths.get(file as usize).map_or("", |path| path);
            let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
            let class = self.classes.runtime_name(class);
            let text = format!("{mark}{class}.{name}({file}");
            cases.push(case(index, false, &text));
        }
        let id = self.new_target_id();
        hir::Function {
            name: "<describe>".to_owned(),
            parameter_count: 1,
            locals: self.hir_locals,
            result: Some(JavaType::String.nir()),
            is_traced: false,
            is_uninterrupted: false,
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
    pub(crate) fn checked_cast(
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
    /// its class is generic, unless they have to be inferred. `is_super` means that the object
    /// is of a subclass. Returns the type with them, and no call if there is no code to run.
    pub(crate) fn construct(
        &mut self,
        position: Position,
        ty: JavaType,
        object: hir::Expression,
        (given, is_super): (Given<'a>, bool),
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
                    return Candidate {
                        is_super,
                        ..Candidate::new(ty, (class, index), method)
                    };
                }
                // The variables of the class are those of the constructor.
                Candidate {
                    variables: classes.list[class.0].parameters.clone(),
                    result: Some(own_type),
                    ..Candidate::new(own_type, (class, index), method)
                }
            })
            .collect();
        let single = single_parameters(&candidates, given.len(), 0);
        let mut arguments = self.arguments(given, single)?;
        let expected = inferred_for.unwrap_or_default();
        let shown = (&arguments, 0);
        let mut chosen = self.select(position, class, &candidates, shown, &[], expected)?;
        self.complete(position, &mut chosen, &mut arguments)?;
        classes.note_call(position);
        let constructor = candidates[chosen.index].method;
        let ty = if inferred_for.is_some() {
            chosen.result().unwrap_or(ty)
        } else {
            ty
        };
        self.throws(&chosen.throws(&constructor.throws), position);
        if !classes.needs_constructor(class) {
            return Ok((ty, None));
        }
        let values = self.pass(constructor, &chosen, &arguments.types, arguments.values);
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
        if is_diamond
            && let JavaType::Class(class) = ty
            && self.classes.list[class.index as usize]
                .parameters
                .is_empty()
        {
            return position.semantic(format!("`{ty}` does not take type arguments"));
        }
        let given = Given::Sources(arguments);
        self.create(position, ty, given, is_diamond.then_some(expected), None)
    }

    /// Creates an object with checked or unchecked arguments. The type arguments are inferred
    /// if `inferred_for` is given. An inner class belongs to `outer`, or an object around this
    /// code.
    pub(crate) fn create(
        &mut self,
        position: Position,
        ty: JavaType,
        given: Given<'a>,
        inferred_for: Option<Context>,
        outer: Option<hir::Expression>,
    ) -> Result<(JavaType, hir::Expression)> {
        let JavaType::Class(class) = ty else {
            if matches!(ty, JavaType::Variable(_)) {
                return position.semantic(format!("cannot create objects of the variable `{ty}`"));
            }
            return self.new_string(position, ty, given);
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
        self.classes.note_created(class);
        let mut statements: Vec<_> = self.initialization(class).into_iter().collect();
        let object = expression(ty.nir(), hir::ExpressionKind::NewObject(ty.heap_type()));
        let object = self.hold(ty, object, &mut statements);
        self.link(position, class, &object, (outer, None), &mut statements)?;
        let given = (given, false);
        let (ty, call) = self.construct(position, ty, object.clone(), given, inferred_for)?;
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
        self.classes.note_created(class);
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
        let given = (Given::Sources(arguments), false);
        let (_, call) = self.construct(position, own_type, own.clone(), given, None)?;
        statements.extend(call.map(hir::Statement::Expression));
        if class != self.class && classes.initializes_fields(class) {
            let constructor = &classes.list[class.0].constructors[0];
            let call = self.callee(class, constructor, vec![object]);
            statements.push(hir::Statement::Expression(call));
        }
        Ok((own_type, sequence(statements, own)))
    }

    /// Finds a field of the library's class `Enum`.
    pub(crate) fn enum_field(&self, name: &str) -> (FieldIndex, JavaType) {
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
        given: Given<'a>,
    ) -> Result<(JavaType, hir::Expression)> {
        let Arguments {
            types, mut values, ..
        } = self.arguments(given, None)?;
        let value = match (ty, &types[..]) {
            (JavaType::String, []) => join(string(&[]), string(&[])),
            (JavaType::String, [JavaType::String]) => {
                let mut statements = Vec::new();
                let value = self.hold(JavaType::String, values.remove(0), &mut statements);
                statements.push(self.check_null(&value)?);
                sequence(statements, join(value, string(&[])))
            }
            (JavaType::String, [array, rest @ ..])
                if array.element() == Some(JavaType::Char)
                    && (rest.is_empty() || rest == [JavaType::Int, JavaType::Int]) =>
            {
                self.library_call("String", "valueOf", &types, values)
            }
            (JavaType::String, [array, JavaType::Int, JavaType::Int])
                if array.element() == Some(JavaType::Int) =>
            {
                self.library_call("$String", "$characters", &types, values)
            }
            (JavaType::String, [array, rest @ ..])
                if array.element() == Some(JavaType::Byte)
                    && self.has_library_method("$Bytes", "decode", &types) =>
            {
                if rest.contains(&JavaType::String) {
                    let problem = self.classes.in_library("UnsupportedEncodingException");
                    let problem = problem.map(|class| self.classes.raw_type(class));
                    self.throws(problem.as_slice(), position);
                }
                self.library_call("$Bytes", "decode", &types, values)
            }
            (JavaType::String, [JavaType::Class(class)])
                if ["StringBuilder", "StringBuffer"].contains(&class.name) =>
            {
                self.library_call("$String", "$text", &types, values)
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
    /// Whether the call begins with `super`.
    is_super: bool,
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
            is_super: false,
            variables: method.variables.clone(),
            parameters: parameters.map(|&ty| view(ty, Side::In)).collect(),
            result: method.result.map(|ty| view(ty, Side::Out)),
        }
    }
}

/// The method that a call means, with what is known about its type variables.
pub(crate) struct Chosen {
    /// The position among the candidates.
    index: usize,
    /// Whether the last arguments have to be collected in an array.
    collects: bool,
    /// The types of the parameters and the result in terms of the variables.
    formals: Vec<JavaType>,
    formal_result: Option<JavaType>,
    expected: Context,
    /// `None` if there are no variables, or no types suit them.
    inferred: Option<Inferred>,
    inference: Option<Inference>,
}

impl Chosen {
    /// The type of the parameter for an argument, in terms of the variables.
    fn formal(&self, argument: usize) -> JavaType {
        let last = self.formals.len() - 1;
        let ty = self.formals[argument.min(last)];
        if self.collects && argument >= last {
            ty.element().unwrap_or(ty)
        } else {
            ty
        }
    }

    fn view(&self, ty: JavaType) -> JavaType {
        match &self.inferred {
            Some(inferred) => ty.substitute(&inferred.types, Side::In),
            None => ty,
        }
    }

    fn parameter(&self, argument: usize) -> JavaType {
        self.view(self.formal(argument))
    }

    fn parameters(&self) -> Vec<JavaType> {
        self.formals.iter().map(|&ty| self.view(ty)).collect()
    }

    /// The exceptions that a method can throw. As in Java, a type variable that nothing is known
    /// about stands for exceptions that need not be declared.
    fn throws(&self, declared: &[JavaType]) -> Vec<JavaType> {
        let Some(inferred) = &self.inferred else {
            return declared.to_vec();
        };
        let mut types = declared.to_vec();
        types.retain(|&ty| !inferred.is_open(ty));
        for ty in &mut types {
            *ty = ty.substitute(&inferred.types, Side::Out);
        }
        types
    }

    fn result(&self) -> Option<JavaType> {
        self.formal_result.map(|ty| match &self.inferred {
            Some(inferred) => inferred.result(ty, self.expected),
            None => ty,
        })
    }

    fn learn(&mut self, formal: JavaType, actual: JavaType, relation: Relation) {
        if let Some(inference) = &mut self.inference {
            inference.relate(formal, actual, relation);
            self.inferred = inference.solve();
        }
    }
}

/// The arguments of a call before they are assigned to parameters.
pub(crate) enum Given<'a> {
    Sources(&'a [Expression]),
    /// Values with their types, for calls that the program does not write as such.
    Values(Vec<JavaType>, Vec<hir::Expression>),
}

impl Given<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Sources(sources) => sources.len(),
            Self::Values(types, _) => types.len(),
        }
    }
}

/// Checked arguments. Those with a source still have to be checked, once the parameter is
/// known.
#[derive(Default)]
pub(crate) struct Arguments<'a> {
    types: Vec<JavaType>,
    values: Vec<hir::Expression>,
    sources: Vec<Option<&'a Expression>>,
    is_function: Vec<bool>,
}

impl<'a> Arguments<'a> {
    fn push(&mut self, ty: JavaType, value: hir::Expression, source: Option<&'a Expression>) {
        self.types.push(ty);
        self.values.push(value);
        self.sources.push(source);
        self.is_function.push(false);
    }

    /// Adds an argument in front.
    fn insert(&mut self, ty: JavaType, value: hir::Expression) {
        self.types.insert(0, ty);
        self.values.insert(0, value);
        self.sources.insert(0, None);
        self.is_function.insert(0, false);
    }
}

/// The parameters of the only method that takes this many arguments, without the first
/// `hidden` ones. They are empty if there is no such method, and absent if there are several.
fn single_parameters(
    candidates: &[Candidate<'_, '_>],
    count: usize,
    hidden: usize,
) -> Option<Vec<JavaType>> {
    let mut possible = candidates.iter().filter(|candidate| {
        let parameters = candidate.parameters.len();
        parameters == hidden + count
            || (candidate.method.is_variable && parameters <= hidden + count + 1)
    });
    let first = possible.next();
    if possible.next().is_some() {
        return None;
    }
    let parameters = first.map(|candidate| candidate.parameters.iter().skip(hidden).copied());
    Some(parameters.into_iter().flatten().collect())
}

/// Whether an expression is a call with functions among its arguments, whose types can depend
/// on what is expected of the call.
fn has_functions(source: &Expression) -> bool {
    let (ExpressionKind::Call { arguments, .. }
    | ExpressionKind::MethodCall { arguments, .. }
    | ExpressionKind::New(_, arguments)) = &source.kind
    else {
        return false;
    };
    let mut arguments = arguments.iter();
    arguments.any(|argument| needs_target(argument) || has_functions(argument))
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
