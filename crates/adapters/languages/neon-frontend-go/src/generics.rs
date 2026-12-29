//! Generic types and functions.
//!
//! They are compiled once for each list of types that they are used with. What is wrong with them
//! has to be found even if nothing uses them, or only with types that happen to work. So before a
//! program is compiled, its generic code is checked with types of its own that stand for all that
//! the constraints permit. Nothing of that becomes part of the program.

use std::collections::HashMap;

use neon_hir as hir;

use crate::ast::{self, BinaryOp, TypeKind};
use crate::check::{Checker, Entity, Frame, Pending, Result};
use crate::error::Position;
use crate::helpers::{Helper, Intrinsic};
use crate::types::{GoType, Interface, Signature, Value};
use crate::values::{Operand, OperandKind};

/// How often generic code may lead to more of it with other types.
const MAXIMUM_DEPTH: usize = 40;

/// The names of type parameters in some code, and what they mean there.
pub(crate) type Types = Vec<(String, GoType)>;

/// Something generic.
pub(crate) struct Generic<'a> {
    pub(crate) name: &'a str,
    pub(crate) parameters: &'a [ast::TypeParameter],
    pub(crate) kind: GenericKind<'a>,
    pub(crate) is_library: bool,
    /// Types that stand for the parameters, and the signature of a function with them.
    open: Option<(Types, Signature)>,
}

pub(crate) enum GenericKind<'a> {
    Function(&'a ast::Function),
    Type(&'a ast::TypeSpec, Vec<&'a ast::Function>),
}

/// The code of a function for some types, which is checked later.
#[derive(Clone)]
pub(crate) struct Instance<'a> {
    pub(crate) function: &'a ast::Function,
    pub(crate) types: Types,
    pub(crate) is_library: bool,
    /// How many others led to it.
    pub(crate) depth: usize,
}

impl<'a> Generic<'a> {
    pub(crate) fn new(
        name: &'a str,
        parameters: &'a [ast::TypeParameter],
        kind: GenericKind<'a>,
        is_library: bool,
    ) -> Self {
        Self {
            name,
            parameters,
            kind,
            is_library,
            open: None,
        }
    }
}

/// The names that the receiver of a method gives to the types of its generic type, and the name of
/// that.
pub(crate) fn receiver_names(receiver: &ast::Parameter) -> Option<(&str, Vec<&ast::Type>)> {
    let ty = match &receiver.ty.kind {
        TypeKind::Pointer(target) => target,
        _ => &receiver.ty,
    };
    match &ty.kind {
        TypeKind::Generic(name, types) => Some((name, types.iter().collect())),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// Runs code that sees some types under other names, but no variables.
    fn with_types<T>(
        &mut self,
        types: &Types,
        is_library: bool,
        run: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let frame = Frame {
            types: types.iter().cloned().collect(),
            is_library,
            ..Frame::default()
        };
        let frame = std::mem::replace(&mut self.frame, frame);
        let result = run(self)?;
        self.frame = frame;
        Ok(result)
    }

    // Constraints

    /// Returns the interface that a constraint is.
    pub(crate) fn constraint_type(&mut self, source: &ast::Type) -> Result<GoType> {
        self.allows_constraints = true;
        let ty = self.ty(source)?;
        self.allows_constraints = false;
        if self.types.interface_of(ty).is_some() {
            return Ok(ty);
        }
        Ok(self.types.constraint_interface(Interface {
            set: Some(vec![(false, ty)]),
            ..Interface::default()
        }))
    }

    /// Creates types that stand for the parameters of generic code.
    pub(crate) fn open_types(
        &mut self,
        parameters: &[ast::TypeParameter],
        is_library: bool,
    ) -> Result<Types> {
        let mut types = Types::new();
        for parameter in parameters {
            let name = &parameter.name.text;
            if name != "_" && types.iter().any(|(known, _)| known == name) {
                let message = format!("{name} redeclared in this block");
                return parameter.name.position.semantic(message);
            }
            types.push((name.clone(), self.types.parameter(name)));
        }
        // Constraints can refer to parameters whose own constraint is not known yet.
        self.unknown_types += 1;
        for (parameter, (_, ty)) in parameters.iter().zip(&types.clone()) {
            let constraint = self.with_types(&types, is_library, |checker| {
                checker.constraint_type(&parameter.constraint)
            })?;
            self.types.constrain(*ty, constraint);
        }
        self.unknown_types -= 1;
        if self.is_declared {
            while let Some((position, key)) = self.unchecked_keys.pop() {
                self.check_key(position, key)?;
            }
        }
        Ok(types)
    }

    /// Explains why a type cannot take the place of a parameter, if it cannot.
    fn violation(&mut self, ty: GoType, constraint: GoType) -> Option<String> {
        let interface = self.types.interface_of(constraint)?.clone();
        if let Some(set) = &interface.set {
            let is_member = |checker: &Self, ty: GoType, is_wide: bool| {
                set.iter().any(|&(accepts_wide, member)| {
                    if accepts_wide {
                        checker.types.underlying(member) == checker.types.underlying(ty)
                    } else {
                        member == ty && !is_wide
                    }
                })
            };
            let own = self.types.constraint(ty).cloned();
            let is_within = match own {
                Some(Interface { set: Some(own), .. }) => own
                    .iter()
                    .all(|&(is_wide, ty)| is_member(self, ty, is_wide)),
                Some(_) => false,
                None => is_member(self, ty, false),
            };
            if !is_within {
                return Some("it is not one of its types".to_owned());
            }
        }
        if let Some(missing) = self.missing_method(ty, constraint) {
            return Some(format!("missing method {missing}"));
        }
        if interface.is_comparable && !self.types.is_comparable(ty) {
            return Some("== is not defined".to_owned());
        }
        None
    }

    /// Checks that types suit the constraints of something generic. This has to wait until all
    /// methods are known.
    fn check_arguments(
        &mut self,
        position: Position,
        generic: usize,
        arguments: &[GoType],
    ) -> Result<()> {
        if !self.is_declared {
            self.unchecked.push((position, generic, arguments.to_vec()));
            return Ok(());
        }
        let (parameters, is_library) = {
            let generic = &self.generics[generic];
            (generic.parameters, generic.is_library)
        };
        if is_library {
            return Ok(());
        }
        let names = parameters
            .iter()
            .map(|parameter| parameter.name.text.clone());
        let types: Types = names.zip(arguments.iter().copied()).collect();
        for (parameter, &argument) in parameters.iter().zip(arguments) {
            let constraint = self.with_types(&types, is_library, |checker| {
                checker.constraint_type(&parameter.constraint)
            })?;
            if let Some(problem) = self.violation(argument, constraint) {
                let (ty, constraint) = (self.types.name(argument), self.types.name(constraint));
                let message = format!("{ty} does not satisfy {constraint}: {problem}");
                return position.semantic(message);
            }
        }
        Ok(())
    }

    /// Checks what had to wait until all types and methods of the package were known.
    pub(crate) fn finish_declarations(&mut self) -> Result<()> {
        self.is_declared = true;
        self.declare_instances()?;
        while let Some((position, generic, arguments)) = self.unchecked.pop() {
            self.check_arguments(position, generic, &arguments)?;
        }
        while let Some((position, key)) = self.unchecked_keys.pop() {
            self.check_key(position, key)?;
        }
        Ok(())
    }

    fn check_count(&self, position: Position, generic: usize, count: usize) -> Result<()> {
        let generic = &self.generics[generic];
        let expected = generic.parameters.len();
        if count == expected {
            return Ok(());
        }
        let what = if count < expected {
            "not enough"
        } else {
            "too many"
        };
        let name = generic.name;
        let message =
            format!("{what} type arguments for type {name}: have {count}, want {expected}");
        position.semantic(message)
    }

    fn check_depth(&self, position: Position) -> Result<()> {
        if self.instance_depth > MAXIMUM_DEPTH {
            return position.semantic("instantiation cycle");
        }
        Ok(())
    }

    // Types

    /// Returns a generic type for some types.
    pub(crate) fn generic_type(
        &mut self,
        position: Position,
        generic: usize,
        arguments: Vec<GoType>,
    ) -> Result<GoType> {
        self.check_count(position, generic, arguments.len())?;
        let origin = (generic, arguments);
        if let Some(&known) = self.type_instances.get(&origin) {
            return Ok(known);
        }
        self.check_depth(position)?;
        let (_, arguments) = &origin;
        self.check_arguments(position, generic, arguments)?;
        let source = &self.generics[generic];
        let (parameters, is_library) = (source.parameters, source.is_library);
        let GenericKind::Type(spec, _) = source.kind else {
            return position.semantic(format!("{} is not a type", source.name));
        };
        let defined = self.types.define(source.name, is_library);
        self.types.set_origin(defined, origin.clone());
        // It can refer to itself.
        self.type_instances
            .insert(origin.clone(), GoType::Named(defined));
        let names = parameters
            .iter()
            .map(|parameter| parameter.name.text.clone());
        let types: Types = names.zip(arguments.iter().copied()).collect();
        self.unknown_types += 1;
        self.instance_depth += 1;
        let ty = self.nested(position, |checker| {
            checker.with_types(&types, is_library, |checker| checker.ty(&spec.ty))
        })?;
        self.instance_depth -= 1;
        self.unknown_types -= 1;
        self.types.complete(defined, ty);
        let ty = self.types.defined(defined);
        self.type_instances.insert(origin.clone(), ty);
        self.new_instances
            .push((position, ty, origin, self.instance_depth + 1));
        if self.unknown_types == 0 && self.is_declared {
            self.declare_instances()?;
        }
        Ok(ty)
    }

    /// Declares the methods of generic types that were created since the last time.
    fn declare_instances(&mut self) -> Result<()> {
        let outer_depth = self.instance_depth;
        while let Some((position, ty, (generic, arguments), depth)) = self.new_instances.pop() {
            self.instance_depth = depth;
            self.check_type(position, ty)?;
            let is_open = arguments.iter().any(|&ty| self.types.is_open(ty));
            if is_open && !self.is_only_checking {
                continue;
            }
            let source = &self.generics[generic];
            let is_library = source.is_library;
            let methods = match &source.kind {
                GenericKind::Type(_, methods) => methods.clone(),
                GenericKind::Function(_) => Vec::new(),
            };
            for function in methods {
                let Some(receiver) = &function.receiver else {
                    continue;
                };
                let types = self.receiver_types(receiver, &arguments)?;
                let index = self.new_function(Signature::default());
                let signature = self.with_types(&types, is_library, |checker| {
                    checker.signature(&function.signature)
                })?;
                self.functions[index] = signature;
                let is_pointer = matches!(receiver.ty.kind, TypeKind::Pointer(_));
                let receiver = if is_pointer {
                    self.types.pointer(ty)
                } else {
                    ty
                };
                self.receivers.insert(index, receiver);
                let name = &function.name;
                let fields = self.types.fields(ty).unwrap_or_default();
                if fields.iter().any(|field| field.name == name.text) {
                    let message = format!("field and method with the same name {}", name.text);
                    return name.position.semantic(message);
                }
                if let Some(defined) = ty.defined_index().filter(|_| name.text != "_")
                    && self
                        .methods
                        .insert((defined, name.text.clone()), index)
                        .is_some()
                {
                    let generic = self.generics[generic].name;
                    let message = format!("method {generic}.{} already declared", name.text);
                    return name.position.semantic(message);
                }
                self.add_instance(index, function, types, is_library);
            }
        }
        self.instance_depth = outer_depth;
        Ok(())
    }

    /// The meaning of the names in the receiver of a method.
    fn receiver_types(&self, receiver: &ast::Parameter, arguments: &[GoType]) -> Result<Types> {
        let position = receiver.ty.position;
        let Some((_, names)) = receiver_names(receiver) else {
            return position.semantic("cannot use generic type without instantiation");
        };
        if names.len() != arguments.len() {
            return position.semantic("receiver declares another number of type parameters");
        }
        let mut types = Types::new();
        for (name, &ty) in names.into_iter().zip(arguments) {
            let TypeKind::Name(text) = &name.kind else {
                let message = "receiver type parameter must be an identifier";
                return name.position.semantic(message);
            };
            types.push((text.clone(), ty));
        }
        Ok(types)
    }

    fn add_instance(
        &mut self,
        index: usize,
        function: &'a ast::Function,
        types: Types,
        is_library: bool,
    ) {
        if !self.is_only_checking {
            let depth = self.instance_depth + 1;
            let instance = Instance {
                function,
                types,
                is_library,
                depth,
            };
            self.pending.push((index, Pending::Instance(instance)));
        }
    }

    // Functions

    /// Returns a generic function for some types.
    pub(crate) fn function_instance(
        &mut self,
        position: Position,
        generic: usize,
        arguments: Vec<GoType>,
    ) -> Result<usize> {
        self.check_count(position, generic, arguments.len())?;
        let key = (generic, arguments);
        if let Some(&known) = self.function_instances.get(&key) {
            return Ok(known);
        }
        self.check_depth(position)?;
        let (_, arguments) = &key;
        self.check_arguments(position, generic, arguments)?;
        let source = &self.generics[generic];
        let (parameters, is_library) = (source.parameters, source.is_library);
        let GenericKind::Function(function) = source.kind else {
            return position.semantic(format!("{} is not a function", source.name));
        };
        let names = parameters
            .iter()
            .map(|parameter| parameter.name.text.clone());
        let types: Types = names.zip(arguments.iter().copied()).collect();
        let signature = self.with_types(&types, is_library, |checker| {
            checker.signature(&function.signature)
        })?;
        let first = arguments.first().copied().unwrap_or(GoType::Nil);
        let index = match Intrinsic::from_name(&function.name.text) {
            Some(intrinsic) if !function.has_body && !self.is_only_checking => {
                self.helper(match intrinsic {
                    Intrinsic::OrderOf => Helper::Order(first),
                    Intrinsic::CheckKey => Helper::Hash(first, true),
                    _ => Helper::Hash(first, false),
                })
                .0
            }
            _ => {
                let index = self.new_function(Signature::default());
                self.add_instance(index, function, types, is_library);
                index
            }
        };
        self.functions[index] = signature;
        self.function_instances.insert(key, index);
        Ok(index)
    }

    /// Returns a generic function of the library.
    pub(crate) fn library_instance(&mut self, name: &str, types: &[GoType]) -> Result<usize> {
        let generic = self.library_generic(name)?;
        self.function_instance(Position::LIBRARY, generic, types.to_vec())
    }

    /// Returns something generic of the library.
    pub(crate) fn library_generic(&mut self, name: &str) -> Result<usize> {
        if let Some(&known) = self.library_generics.get(name) {
            return Ok(known);
        }
        let library = self.library;
        let mut types = library.types.iter();
        let mut functions = library.functions.iter();
        let generic = if let Some(spec) = types.find(|spec| spec.name.text == name) {
            let kind = GenericKind::Type(spec, Vec::new());
            Generic::new(&spec.name.text, &spec.parameters, kind, true)
        } else if let Some(function) = functions.find(|function| function.name.text == name) {
            let kind = GenericKind::Function(function);
            Generic::new(&function.name.text, &function.type_parameters, kind, true)
        } else {
            return Position::LIBRARY.semantic(format!("the library has no {name}"));
        };
        self.generics.push(generic);
        let index = self.generics.len() - 1;
        self.library_generics.insert(name.to_owned(), index);
        Ok(index)
    }

    /// Whether something in the library is generic.
    pub(crate) fn is_generic_in_library(&self, name: &str) -> bool {
        let mut types = self.library.types.iter();
        let mut functions = self.library.functions.iter();
        types.any(|spec| spec.name.text == name && !spec.parameters.is_empty())
            || functions
                .any(|function| function.name.text == name && !function.type_parameters.is_empty())
    }

    /// Finds a generic function that an expression names, along with the types in brackets.
    pub(crate) fn generic_function(
        &mut self,
        source: &ast::Expression,
    ) -> Result<Option<(usize, Vec<GoType>)>> {
        let (base, arguments): (_, Vec<&ast::Expression>) = match &source.kind {
            ast::ExpressionKind::Group(inner) => return self.generic_function(inner),
            ast::ExpressionKind::Name(_) => (source, Vec::new()),
            ast::ExpressionKind::Index(base, argument) => (&**base, vec![argument]),
            ast::ExpressionKind::Instance(base, arguments) => (&**base, arguments.iter().collect()),
            _ => return Ok(None),
        };
        let ast::ExpressionKind::Name(name) = &base.kind else {
            return Ok(None);
        };
        let Some(Entity::GenericFunction(generic)) = self.lookup(name) else {
            return Ok(None);
        };
        let mut types = Vec::new();
        for argument in arguments {
            let Some(ty) = self.as_type(argument)? else {
                return argument.position.semantic("a type argument must be a type");
            };
            types.push(ty);
        }
        Ok(Some((generic, types)))
    }

    /// Returns a generic function as a value, for which all types must be given.
    pub(crate) fn generic_value(
        &mut self,
        position: Position,
        (generic, types): (usize, Vec<GoType>),
    ) -> Result<Operand> {
        let source = &self.generics[generic];
        if types.len() < source.parameters.len() {
            let message = format!(
                "cannot use generic function {} without instantiation",
                source.name
            );
            return position.semantic(message);
        }
        let function = self.function_instance(position, generic, types)?;
        Ok(self.function_value(position, function))
    }

    // Inference

    fn open_signature(&mut self, generic: usize) -> Result<(Types, Signature)> {
        if let Some(open) = &self.generics[generic].open {
            return Ok(open.clone());
        }
        let source = &self.generics[generic];
        let (parameters, is_library) = (source.parameters, source.is_library);
        let GenericKind::Function(function) = source.kind else {
            return Ok((Types::new(), Signature::default()));
        };
        let types = self.open_types(parameters, is_library)?;
        let signature = self.with_types(&types, is_library, |checker| {
            checker.signature(&function.signature)
        })?;
        self.generics[generic].open = Some((types.clone(), signature.clone()));
        Ok((types, signature))
    }

    /// Finds the types that a call of a generic function leaves out.
    pub(crate) fn infer(
        &mut self,
        position: Position,
        generic: usize,
        explicit: &[GoType],
        arguments: &[Operand],
        is_spread: bool,
    ) -> Result<Vec<GoType>> {
        let (types, signature) = self.open_signature(generic)?;
        if explicit.len() > types.len() {
            self.check_count(position, generic, explicit.len())?;
        }
        let mut known: HashMap<GoType, GoType> = HashMap::new();
        for ((_, parameter), &ty) in types.iter().zip(explicit) {
            known.insert(*parameter, ty);
        }
        let count = signature.parameters.len();
        let mut pairs = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            let last = count.checked_sub(1);
            let parameter = if signature.is_variadic && Some(index) >= last && !is_spread {
                let list = signature.parameters.last().copied();
                list.and_then(|list| self.types.element(list))
            } else {
                signature.parameters.get(index).copied()
            };
            if let Some(parameter) = parameter {
                pairs.push((parameter, argument));
            }
        }
        for (parameter, argument) in &pairs {
            if argument.ty != argument.ty.default() || argument.ty == GoType::Nil {
                continue;
            }
            if !self.types.unify(*parameter, argument.ty, &mut known) {
                let (ty, expected) = (self.types.name(argument.ty), self.types.name(*parameter));
                let message = format!("type {ty} does not match {expected}");
                return argument.position.semantic(message);
            }
        }
        self.infer_from_constraints(position, &types, &mut known)?;
        // Constants without a type only decide if nothing else does.
        for (parameter, _) in &pairs {
            if known.contains_key(parameter) || !matches!(parameter, GoType::Parameter(_)) {
                continue;
            }
            let constants = pairs.iter().filter(|(other, argument)| {
                other == parameter && argument.ty != argument.ty.default()
            });
            let found = constants.map(|(_, argument)| argument.ty).reduce(|a, b| {
                if a.is_untyped() && b.is_untyped() {
                    a.wider(b)
                } else {
                    a
                }
            });
            if let Some(found) = found {
                known.insert(*parameter, found.default());
            }
        }
        self.infer_from_constraints(position, &types, &mut known)?;
        let mut result = Vec::new();
        for (name, parameter) in &types {
            let Some(&ty) = known.get(parameter) else {
                if arguments.len() < count - usize::from(signature.is_variadic) {
                    return position.semantic("not enough arguments in call");
                }
                let function = self.generics[generic].name;
                let message = format!("in call to {function}, cannot infer {name}");
                return position.semantic(message);
            };
            result.push(ty);
        }
        Ok(result)
    }

    /// Uses constraints such as `~[]E`, which connect parameters with each other.
    fn infer_from_constraints(
        &mut self,
        position: Position,
        types: &Types,
        known: &mut HashMap<GoType, GoType>,
    ) -> Result<()> {
        for _ in 0..types.len() {
            for (name, parameter) in types {
                let Some(core) = self.types.core(*parameter) else {
                    continue;
                };
                match known.get(parameter) {
                    Some(&ty) => {
                        let ty = self.types.underlying(ty);
                        if !self.types.unify(core, ty, known) {
                            let (ty, core) = (self.types.name(ty), self.types.name(core));
                            let message = format!("{ty} does not match {core} for {name}");
                            return position.semantic(message);
                        }
                    }
                    None => {
                        if let Some(ty) = self.replace_types(core, known) {
                            known.insert(*parameter, ty);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Puts known types in the places of parameters, if all of them are known.
    fn replace_types(&mut self, ty: GoType, known: &HashMap<GoType, GoType>) -> Option<GoType> {
        if !self.types.is_open(ty) {
            return Some(ty);
        }
        if let Some(&known) = known.get(&ty) {
            return Some(known);
        }
        if let Some((key, value)) = self.types.entry(ty) {
            let key = self.replace_types(key, known)?;
            let value = self.replace_types(value, known)?;
            return self.map_type(Position::LIBRARY, key, value).ok();
        }
        if let Some((element, direction)) = self.types.channel(ty) {
            let element = self.replace_types(element, known)?;
            return self
                .channel_type(Position::LIBRARY, direction, element)
                .ok();
        }
        if let Some(target) = self.types.target(ty) {
            let target = self.replace_types(target, known)?;
            return Some(self.types.pointer(target));
        }
        if let Some(element) = self.types.element(ty) {
            let element = self.replace_types(element, known)?;
            return Some(match self.types.length(ty) {
                Some(length) => self.types.array(element, length),
                None => self.types.slice(element),
            });
        }
        let mut signature = self.types.signature(ty)?.clone();
        for ty in signature
            .parameters
            .iter_mut()
            .chain(&mut signature.results)
        {
            *ty = self.replace_types(*ty, known)?;
        }
        Some(self.types.function(signature))
    }

    // Checking generic code with types that stand for others

    /// Checks all generic code of a program.
    pub(crate) fn check_generics(&mut self, file: &'a ast::File) -> Result<()> {
        for index in 0..self.generics.len() {
            let source = &self.generics[index];
            let parameters = source.parameters;
            if let GenericKind::Type(..) = source.kind {
                let types = self.open_types(parameters, false)?;
                let types = types.into_iter().map(|(_, ty)| ty).collect();
                let position = parameters[0].name.position;
                self.generic_type(position, index, types)?;
            }
        }
        for function in &file.functions {
            let (types, receiver) = match &function.receiver {
                Some(receiver) => {
                    let Some((name, names)) = receiver_names(receiver) else {
                        continue;
                    };
                    let Some(Entity::GenericType(generic)) = self.lookup(name) else {
                        continue;
                    };
                    let parameters = self.generics[generic].parameters;
                    self.check_count(receiver.ty.position, generic, names.len())?;
                    let open = self.open_types(parameters, false)?;
                    let open: Vec<_> = open.into_iter().map(|(_, ty)| ty).collect();
                    let types = self.receiver_types(receiver, &open)?;
                    for (name, &ty) in types.iter().map(|(name, _)| name).zip(&open) {
                        self.types.rename(ty, name);
                    }
                    let position = receiver.ty.position;
                    let ty = self.generic_type(position, generic, open)?;
                    let is_pointer = matches!(receiver.ty.kind, TypeKind::Pointer(_));
                    let ty = if is_pointer {
                        self.types.pointer(ty)
                    } else {
                        ty
                    };
                    (types, Some(ty))
                }
                None if function.type_parameters.is_empty() => continue,
                None => (self.open_types(&function.type_parameters, false)?, None),
            };
            let index = self.new_function(Signature::default());
            let signature = self.with_types(&types, false, |checker| {
                checker.signature(&function.signature)
            })?;
            self.functions[index] = signature;
            if let Some(receiver) = receiver {
                self.receivers.insert(index, receiver);
            }
            self.function(index, function, false, &types)?;
        }
        Ok(())
    }

    /// Whether the code that is being checked is generic code for certain types.
    pub(crate) fn is_in_instance(&self) -> bool {
        let frame = self.outer.first().unwrap_or(&self.frame);
        !frame.types.is_empty()
    }

    /// A value of a type that generic code leaves open. It never becomes part of a program.
    fn open_value(&mut self, position: Position, ty: GoType) -> Operand {
        let parts = self.zero(ty);
        self.operand_at(position, ty, parts)
    }

    /// Checks an operation in generic code. Returns nothing if no operand is of an open type.
    pub(crate) fn open_binary(
        &mut self,
        position: Position,
        op: BinaryOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<Operand>> {
        let open = [lhs, rhs].map(|operand| match operand.ty {
            GoType::Parameter(_) => Some(operand.ty),
            _ => None,
        });
        let Some(ty) = open[0].or(open[1]) else {
            return Ok(None);
        };
        let symbol = op.symbol();
        for operand in [lhs, rhs] {
            if operand.ty == ty {
                continue;
            }
            if operand.ty != operand.ty.default() || operand.ty == GoType::Nil {
                self.assignable(operand.clone(), ty, "operation")?;
                continue;
            }
            let [lhs, rhs] = [lhs, rhs].map(|operand| self.types.name(operand.ty));
            let message = format!("mismatched types {lhs} and {rhs} for {symbol}");
            return position.semantic(message);
        }
        let is_nil = lhs.ty == GoType::Nil || rhs.ty == GoType::Nil;
        let is_equality = matches!(op, BinaryOp::Equal | BinaryOp::NotEqual);
        let is_defined = match op {
            _ if is_equality => is_nil || self.types.is_comparable(ty),
            BinaryOp::And | BinaryOp::Or => self.types.all(ty, |ty| ty.basic() == GoType::Bool),
            BinaryOp::Subtract | BinaryOp::Multiply | BinaryOp::Divide => {
                self.types.all(ty, GoType::is_numeric)
            }
            _ if op == BinaryOp::Add || op.is_comparison() => self
                .types
                .all(ty, |ty| ty.is_numeric() || ty.basic() == GoType::String),
            _ => self.types.all(ty, GoType::is_integer),
        };
        if !is_defined {
            let ty = self.types.name(ty);
            let message = format!("operator {symbol} not defined on values of type {ty}");
            return position.semantic(message);
        }
        let result = if op.is_comparison() {
            GoType::UntypedBool
        } else {
            ty
        };
        Ok(Some(self.open_result(position, result)))
    }

    /// A value that is not known, of any type.
    pub(crate) fn open_result(&mut self, position: Position, ty: GoType) -> Operand {
        if ty.is_scalar() {
            let zero = self.zero(ty.default());
            let value = zero
                .into_iter()
                .next()
                .unwrap_or_else(|| crate::lists::int(0));
            return Operand::value(position, ty, value);
        }
        self.open_value(position, ty)
    }

    /// Whether a constant can have any of the types that an open one stands for.
    pub(crate) fn open_constant(&mut self, operand: &Operand, ty: GoType) -> bool {
        let from = operand.ty;
        self.types.all(ty, |ty| match &operand.kind {
            _ if from == GoType::Nil => self.types.has_nil(ty),
            OperandKind::Constant(Value::Number(number)) if from.is_untyped() => {
                ty.is_numeric() && ty.represent(number).is_ok()
            }
            _ if from.is_untyped() => ty.is_numeric(),
            _ => from.basic() == ty.basic(),
        })
    }

    /// Whether a conversion exists for all types that open ones stand for.
    pub(crate) fn open_conversion(&mut self, operand: &Operand, to: GoType) -> bool {
        if operand.ty != operand.ty.default() {
            return self.open_constant(operand, to)
                || self
                    .types
                    .all(to, |to| self.can_convert(operand.ty.default(), to));
        }
        let from = operand.ty;
        self.types.all(from, |from| {
            self.types.all(to, |to| self.can_convert(from, to))
        })
    }

    fn can_convert(&self, from: GoType, to: GoType) -> bool {
        let is_text = |ty: GoType| ty.basic() == GoType::String;
        let is_list = |ty: GoType| {
            matches!(self.types.underlying(ty), GoType::Slice(_))
                && self
                    .types
                    .element(ty)
                    .is_some_and(|element| matches!(element.basic(), GoType::Uint8 | GoType::Int32))
        };
        self.have_same_values(from, to)
            || from.is_numeric() && to.is_numeric()
            || is_text(to) && (from.is_integer() || is_list(from))
            || is_text(from) && is_list(to)
    }

    /// Code for functions that are only checked, or that generic code replaces.
    pub(crate) fn empty_function(index: usize) -> hir::Function {
        hir::Function {
            name: format!("<generic {index}>"),
            parameter_count: 0,
            locals: Vec::new(),
            result: None,
            is_traced: false,
            is_uninterrupted: false,
            body: Vec::new(),
        }
    }

    /// Creates the code of all instances so far. What they refer to is remembered.
    pub(crate) fn run_instances(
        &mut self,
        references: &mut HashMap<usize, std::collections::BTreeSet<crate::check::Reference>>,
    ) -> Result<()> {
        loop {
            let is_instance =
                |(_, pending): &(usize, Pending<'_>)| matches!(pending, Pending::Instance(_));
            let Some(next) = self.pending.iter().position(is_instance) else {
                return Ok(());
            };
            let (index, pending) = self.pending.remove(next);
            if let Pending::Instance(instance) = pending {
                self.references.clear();
                self.run_instance(index, &instance)?;
                references.insert(index, std::mem::take(&mut self.references));
            }
        }
    }

    pub(crate) fn run_instance(&mut self, index: usize, instance: &Instance<'a>) -> Result<()> {
        let depth = std::mem::replace(&mut self.instance_depth, instance.depth);
        self.function(
            index,
            instance.function,
            instance.is_library,
            &instance.types,
        )?;
        self.instance_depth = depth;
        Ok(())
    }

    /// Creates a call of a generic function of the library.
    pub(crate) fn call_instance(
        &mut self,
        position: Position,
        name: &str,
        types: &[GoType],
        arguments: Vec<hir::Expression>,
    ) -> Result<(usize, hir::Expression)> {
        let function = self.library_instance(name, types)?;
        let call = self.invoke(position, function, arguments);
        Ok((function, call))
    }
}
