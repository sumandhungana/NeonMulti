//! Checks calls of methods and constructors, and creates the checks that programs
//! make at run time.

use neon_hir as hir;
use neon_nir::{Constant, IntPredicate, Type};

use crate::ast::{self, Expression, ExpressionKind};
use crate::check::{MethodChecker, Receiver, Result};
use crate::classes::{Callee, ClassIndex, Intrinsic};
use crate::error::Position;
use crate::types::JavaType;
use crate::values::{
    array_get, array_length, compare, constant, convert, expression, join, sequence, string,
};
impl<'c, 'a> MethodChecker<'c, 'a> {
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

    /// Creates a call with arguments that already have the right types.
    pub(crate) fn callee(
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

    /// Checks a call. The type is `None` if the method returns nothing.
    pub(crate) fn call(
        &mut self,
        source: &'a Expression,
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let position = source.position;
        let (ty, value, name, arguments) = match &source.kind {
            ExpressionKind::MethodCall {
                receiver,
                name,
                arguments,
            } => {
                if matches!(receiver.kind, ExpressionKind::This) {
                    let this = Receiver::This(self.this(receiver.position)?);
                    return self.invoke(position, self.class, this, name, arguments);
                }
                let (ty, value) = self.expression(receiver)?;
                (ty, value, name, arguments)
            }
            ExpressionKind::Call {
                qualifier,
                name,
                arguments,
            } => {
                if self.is_standard_output(qualifier) {
                    return position
                        .semantic(format!("`System.out.{name}` does not return a value"));
                }
                let Some(first) = qualifier.first() else {
                    let class = self.find_visible_method(name);
                    let receiver = match self.this {
                        Some(this) if class == self.class => Receiver::This(self.local(this).1),
                        _ => Receiver::None,
                    };
                    return self.invoke(position, class, receiver, name, arguments);
                };
                let is_variable = self.scope.iter().any(|(other, _)| other == first)
                    || self.find_visible_field(first).is_some();
                if !is_variable {
                    match self.classes.find_path(qualifier, self.class) {
                        Some((class, count)) if count == qualifier.len() => {
                            return self.invoke(position, class, Receiver::None, name, arguments);
                        }
                        Some(_) => {}
                        None => {
                            let name = format!("{}.{name}", qualifier.join("."));
                            return position.unsupported(format!("the method `{name}`"));
                        }
                    }
                }
                let (ty, value) = self.named(qualifier, position)?;
                (ty, value, name, arguments)
            }
            _ => return position.syntax("expected a method call"),
        };
        match (ty, self.classes.in_library("$String")) {
            (JavaType::String, Some(class)) => {
                self.invoke(position, class, Receiver::Text(value), name, arguments)
            }
            (JavaType::Class(class), _) => {
                let class = ClassIndex(class.index as usize);
                self.invoke(position, class, Receiver::Object(value), name, arguments)
            }
            (JavaType::Array(..), _) => {
                position.unsupported(format!("the method `{name}` of {ty}"))
            }
            _ => position.semantic(format!("{ty} has no method `{name}`")),
        }
    }

    /// Finds the innermost class around this code that has a method of this name.
    /// Without any, returns the class itself.
    pub(crate) fn find_visible_method(&self, name: &str) -> ClassIndex {
        let mut surrounding = Some(self.class);
        while let Some(class) = surrounding {
            let info = &self.classes.list[class.0];
            if info.methods.iter().any(|method| method.name == name) {
                return class;
            }
            surrounding = info.outer;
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

    /// Chooses the method or constructor that takes arguments of the given types.
    /// The first `hidden` types are not shown in messages.
    pub(crate) fn select<'m>(
        &self,
        position: Position,
        class: ClassIndex,
        candidates: &[&'m crate::classes::Method<'a>],
        types: &[JavaType],
        hidden: usize,
    ) -> Result<&'m crate::classes::Method<'a>> {
        let widens = |from: &[JavaType], to: &[JavaType]| {
            from.len() == to.len() && from.iter().zip(to).all(|(from, to)| from.widens_to(*to))
        };
        let applicable: Vec<_> = candidates
            .iter()
            .filter(|method| !method.is_private || self.is_friend(class))
            .filter(|method| widens(types, &method.parameters))
            .collect();
        // The most specific method could pass its arguments on to all others.
        let method = applicable.iter().find(|method| {
            applicable
                .iter()
                .all(|other| widens(&method.parameters, &other.parameters))
        });
        if let Some(method) = method {
            return Ok(method);
        }
        let info = &self.classes.list[class.0];
        let class_name = info.name.trim_start_matches('$');
        let name = candidates.first().map_or(class_name, |method| method.name);
        let shown: Vec<String> = types[hidden..].iter().map(ToString::to_string).collect();
        let call = format!("{name}({})", shown.join(", "));
        if !applicable.is_empty() {
            return position.semantic(format!("the call `{call}` is ambiguous"));
        }
        if info.is_library {
            return position.unsupported(format!("the method `{class_name}.{call}`"));
        }
        if candidates.iter().any(|method| method.is_variable) {
            return position.unsupported("calls with a variable number of arguments");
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
        index: ClassIndex,
        receiver: Receiver,
        name: &str,
        arguments: &'a [Expression],
    ) -> Result<(Option<JavaType>, hir::Expression)> {
        let classes = self.classes;
        let class = &classes.list[index.0];
        let class_name = class.name.trim_start_matches('$');
        let candidates: Vec<_> = class.methods.iter().filter(|m| m.name == name).collect();
        if candidates.is_empty() {
            let is_inherited = [
                "equals",
                "hashCode",
                "toString",
                "getClass",
                "clone",
                "notify",
                "notifyAll",
                "wait",
            ]
            .contains(&name);
            return if class.is_library || is_inherited {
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
        match receiver {
            Receiver::None => {}
            Receiver::This(this) => object = Some(this),
            Receiver::Object(value) => {
                let value = self.hold(classes.class_type(index), value, &mut before);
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
        let method = self.select(position, index, &candidates, &types, hidden)?;
        if method.is_static && object.take().is_some() {
            // Java evaluates the object but does not use it.
            checked = None;
        }
        if !method.is_static && object.is_none() {
            return position.semantic(format!("method `{name}` needs an object"));
        }

        let mut arguments: Vec<hir::Expression> = values
            .into_iter()
            .zip(types.iter().zip(&method.parameters))
            .map(|(value, (&from, &to))| convert(value, from, to))
            .collect();
        // The class is initialized, and the object checked, after the arguments are
        // evaluated.
        let initialization = method
            .is_static
            .then(|| self.initialization(index))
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
        if let Some(object) = object {
            arguments.insert(0, object);
        }
        let mut call = self.callee(index, method, arguments);
        call.location = self.location(position);
        Ok((method.result, sequence(before, call)))
    }

    /// Checks a constructor call for an object that already exists. Returns nothing if
    /// there is no code to run.
    pub(crate) fn construct(
        &mut self,
        position: Position,
        class: ClassIndex,
        object: hir::Expression,
        arguments: &'a [Expression],
    ) -> Result<Option<hir::Expression>> {
        let classes = self.classes;
        let info = &classes.list[class.0];
        let candidates: Vec<_> = info.constructors.iter().collect();
        let (types, values) = self.arguments(arguments)?;
        let constructor = self.select(position, class, &candidates, &types, 0)?;
        let has_values = info
            .fields
            .iter()
            .any(|field| field.member.is_some() && field.source.value.is_some());
        if info.source.constructors.is_empty() && !has_values {
            return Ok(None);
        }
        let values = values
            .into_iter()
            .zip(types.iter().zip(&constructor.parameters))
            .map(|(value, (&from, &to))| convert(value, from, to));
        let arguments = [object].into_iter().chain(values).collect();
        let mut call = self.callee(class, constructor, arguments);
        call.location = self.location(position);
        Ok(Some(call))
    }

    /// Checks the creation of an object.
    pub(crate) fn new_object(
        &mut self,
        position: Position,
        name: &ast::TypeName,
        arguments: &'a [Expression],
    ) -> Result<(JavaType, hir::Expression)> {
        let ty = self.resolve(name)?;
        let JavaType::Class(class) = ty else {
            return self.new_string(position, ty, arguments);
        };
        let class = ClassIndex(class.index as usize);
        let mut statements: Vec<_> = self.initialization(class).into_iter().collect();
        let object = expression(ty.nir(), hir::ExpressionKind::NewObject(ty.heap_type()));
        let object = self.hold(ty, object, &mut statements);
        let call = self.construct(position, class, object.clone(), arguments)?;
        statements.extend(call.map(hir::Statement::Expression));
        Ok((ty, sequence(statements, object)))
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
        self.expression(source)
    }
}
