//! Type arguments and variables: supertypes, replacing variables, and inference.
//!
//! Compiled code is shared by all type arguments, as in Java. Variables only exist while
//! checking; afterwards, values have the type that a variable is
//! [erased](JavaType::erased) to.

use std::cell::RefCell;

use crate::types::{ClassType, JavaType, OBJECT, intern_types};

/// What subtyping needs to know about the classes and type variables of the program that
/// this thread compiles, by their numbers.
#[derive(Default)]
struct Hierarchy {
    /// The type variables of each class.
    parameters: Vec<&'static [JavaType]>,
    /// The direct supertypes of each class, in terms of its variables.
    supertypes: Vec<&'static [JavaType]>,
    /// The bounds of each type variable.
    bounds: Vec<&'static [JavaType]>,
    /// The supertypes of `String`.
    string: &'static [JavaType],
}

thread_local! {
    static HIERARCHY: RefCell<Hierarchy> = RefCell::new(Hierarchy::default());
}

/// Forgets everything about the previous program.
pub(crate) fn reset() {
    HIERARCHY.with_borrow_mut(|hierarchy| *hierarchy = Hierarchy::default());
}

/// Creates a number for a type variable, whose bounds are not known yet.
pub(crate) fn new_variable() -> u32 {
    HIERARCHY.with_borrow_mut(|hierarchy| {
        hierarchy.bounds.push(&[]);
        u32::try_from(hierarchy.bounds.len() - 1).unwrap_or(u32::MAX)
    })
}

pub(crate) fn set_bounds(variable: u32, bounds: &[JavaType]) {
    let bounds = intern_types(bounds);
    HIERARCHY.with_borrow_mut(|hierarchy| {
        if let Some(entry) = hierarchy.bounds.get_mut(variable as usize) {
            *entry = bounds;
        }
    });
}

/// Adds the next class.
pub(crate) fn add_class(parameters: &[JavaType], supertypes: &[JavaType]) {
    let (parameters, supertypes) = (intern_types(parameters), intern_types(supertypes));
    HIERARCHY.with_borrow_mut(|hierarchy| {
        hierarchy.parameters.push(parameters);
        hierarchy.supertypes.push(supertypes);
    });
}

pub(crate) fn set_string_supertypes(supertypes: &[JavaType]) {
    let supertypes = intern_types(supertypes);
    HIERARCHY.with_borrow_mut(|hierarchy| hierarchy.string = supertypes);
}

/// The type variables of a class.
pub(crate) fn parameters(class: u32) -> &'static [JavaType] {
    let get = |hierarchy: &Hierarchy| hierarchy.parameters.get(class as usize).copied();
    HIERARCHY.with_borrow(get).unwrap_or_default()
}

/// The types that replace variables, by their numbers.
pub(crate) type Substitution = Vec<(u32, JavaType)>;

/// What a type is used for, which decides how to replace a variable by a wildcard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// Values of the type are produced.
    Out,
    /// Values are converted to the type.
    In,
}

fn variable_number(ty: JavaType) -> Option<u32> {
    match ty {
        JavaType::Variable(variable) => Some(variable.id),
        _ => None,
    }
}

/// Pairs variables with their replacements.
pub(crate) fn pair(variables: &[JavaType], types: &[JavaType]) -> Substitution {
    let numbers = variables.iter().filter_map(|&ty| variable_number(ty));
    numbers.zip(types.iter().copied()).collect()
}

/// The type of a member that a class declares in terms of its variables, for an object of
/// type `receiver`.
pub(crate) fn member_type(receiver: JavaType, class: u32, ty: JavaType, side: Side) -> JavaType {
    let variables = parameters(class);
    match receiver.as_super(class) {
        Some(_) if variables.is_empty() => ty,
        Some(found) if found.arguments.is_empty() => ty.erased(),
        Some(found) => ty.substitute(&pair(variables, found.arguments), side),
        None => ty,
    }
}

impl JavaType {
    /// The direct supertypes of a reference type.
    pub(crate) fn supertypes(self) -> Vec<Self> {
        match self {
            Self::String => HIERARCHY.with_borrow(|hierarchy| hierarchy.string).to_vec(),
            Self::Variable(variable) => HIERARCHY
                .with_borrow(|hierarchy| hierarchy.bounds.get(variable.id as usize).copied())
                .unwrap_or_default()
                .to_vec(),
            Self::Class(class) => {
                let supertypes = HIERARCHY
                    .with_borrow(|hierarchy| {
                        hierarchy.supertypes.get(class.index as usize).copied()
                    })
                    .unwrap_or_default();
                let variables = parameters(class.index);
                let is_raw = class.arguments.is_empty() && !variables.is_empty();
                let map = pair(variables, class.arguments);
                let view = |ty: &Self| match () {
                    () if is_raw => ty.erased(),
                    () => ty.substitute(&map, Side::Out),
                };
                supertypes.iter().map(view).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The bounds of a type variable.
    pub(crate) fn bounds(self) -> Vec<Self> {
        match self {
            Self::Variable(_) => self.supertypes(),
            _ => Vec::new(),
        }
    }

    /// The type of a class, with its arguments, that this type is or extends.
    pub(crate) fn as_super(self, class: u32) -> Option<ClassType> {
        let mut pending = vec![self];
        let mut seen = Vec::new();
        while let Some(ty) = pending.pop() {
            if let Self::Class(found) = ty {
                if found.index == class {
                    return Some(found);
                }
                if seen.contains(&found.index) {
                    continue;
                }
                seen.push(found.index);
            }
            pending.extend(ty.supertypes());
        }
        match OBJECT {
            Self::Class(object) if class == object.index && self.is_reference() => Some(object),
            _ => None,
        }
    }

    /// Whether every object of this reference type also is one of another. Types without
    /// arguments are compatible with those that have some.
    pub(crate) fn is_subtype(self, to: Self) -> bool {
        if self == to {
            return true;
        }
        if let Self::Variable(_) = self
            && self
                .supertypes()
                .into_iter()
                .any(|bound| bound.is_subtype(to))
        {
            return true;
        }
        match to {
            Self::Class(target) => self.as_super(target.index).is_some_and(|found| {
                let is_raw = found.arguments.is_empty() || target.arguments.is_empty();
                let mut pairs = found.arguments.iter().zip(target.arguments);
                is_raw || pairs.all(|(from, to)| from.is_contained_in(*to))
            }),
            Self::Array(..) => self.element().zip(to.element()).is_some_and(|(from, to)| {
                from.is_reference() && to.is_reference() && from.is_subtype(to)
            }),
            _ => false,
        }
    }

    /// Whether a type argument is one of those that another stands for.
    fn is_contained_in(self, to: Self) -> bool {
        match (self, to) {
            _ if self == to => true,
            (Self::Loose(from), Self::Wildcard(to, true)) => {
                *from == Self::Null || from.is_subtype(*to) || to.is_subtype(*from)
            }
            (Self::Loose(from), Self::Wildcard(to, false) | Self::Loose(to)) => {
                *from == Self::Null || from.is_subtype(*to)
            }
            (Self::Loose(from), to) => *from == Self::Null || from.is_subtype(to),
            (Self::Wildcard(..), Self::Loose(_)) => true,
            (from, Self::Loose(to)) => {
                *to == Self::Null || from.is_subtype(*to) || to.is_subtype(from)
            }
            (Self::Wildcard(from, false), Self::Wildcard(to, false)) => from.is_subtype(*to),
            (Self::Wildcard(from, true), Self::Wildcard(to, true)) => to.is_subtype(*from),
            (Self::Wildcard(..), Self::Wildcard(to, false)) => *to == OBJECT,
            (Self::Wildcard(..), _) => false,
            (from, Self::Wildcard(to, false)) => from.is_subtype(*to),
            (from, Self::Wildcard(to, true)) => to.is_subtype(from),
            // `List<List>` and `List<List<String>>` differ.
            _ => false,
        }
    }

    /// The type that compiled code uses instead.
    pub(crate) fn erased(self) -> Self {
        match self {
            Self::Class(class) => Self::Class(ClassType {
                arguments: &[],
                ..class
            }),
            Self::Variable(variable) => *variable.erasure,
            Self::Wildcard(bound, false) | Self::Loose(bound) => bound.erased(),
            Self::Wildcard(_, true) => OBJECT,
            Self::Array(..) => {
                let element = self.element().map(Self::erased);
                element.and_then(Self::array).unwrap_or(self)
            }
            _ => self,
        }
    }

    /// Replaces variables.
    pub(crate) fn substitute(self, map: &[(u32, Self)], side: Side) -> Self {
        let find = |id| {
            map.iter()
                .find(|(other, _)| *other == id)
                .map(|&(_, ty)| ty)
        };
        match self {
            Self::Variable(variable) => match (find(variable.id), side) {
                (Some(Self::Wildcard(bound, false)), Side::Out)
                | (Some(Self::Wildcard(bound, true)), Side::In) => *bound,
                (Some(Self::Wildcard(_, true)), Side::Out) => *variable.erasure,
                // Nothing is known to be of this type.
                (Some(Self::Wildcard(_, false)), Side::In) => Self::Null,
                (Some(Self::Loose(bound)), _) if *bound == Self::Null => *variable.erasure,
                (Some(Self::Loose(bound)), _) => *bound,
                (Some(ty), _) => ty,
                (None, _) => self,
            },
            Self::Class(class) if !class.arguments.is_empty() => {
                let replace = |&argument: &Self| argument.substitute_argument(map, side);
                let arguments: Vec<Self> = class.arguments.iter().map(replace).collect();
                Self::Class(ClassType {
                    arguments: intern_types(&arguments),
                    ..class
                })
            }
            Self::Array(..) => {
                let element = self.element().map(|ty| ty.substitute(map, side));
                element.and_then(Self::array).unwrap_or(self)
            }
            _ => self,
        }
    }

    fn substitute_argument(self, map: &[(u32, Self)], side: Side) -> Self {
        match self {
            Self::Variable(variable) => {
                let found = map.iter().find(|(other, _)| *other == variable.id);
                found.map_or(self, |&(_, ty)| ty)
            }
            Self::Wildcard(bound, is_super) => match bound.substitute_argument(map, side) {
                Self::Wildcard(inner, other) if is_super == other => Self::Wildcard(inner, other),
                // What accepts any `U` accepts all that extend it, so a parameter can ask for that.
                Self::Wildcard(inner, _) if side == Side::In => Self::wildcard(*inner, is_super),
                Self::Wildcard(..) => Self::any(),
                Self::Loose(bound) if *bound == Self::Null => Self::any(),
                Self::Loose(bound) => Self::wildcard(*bound, is_super),
                bound => Self::wildcard(bound, is_super),
            },
            _ => self.substitute(map, Side::Out),
        }
    }

    pub(crate) fn wildcard(bound: Self, is_super: bool) -> Self {
        Self::Wildcard(&intern_types(&[bound])[0], is_super)
    }

    fn loose(bound: Self) -> Self {
        Self::Loose(&intern_types(&[bound])[0])
    }

    /// The type without type arguments that could still be replaced by supertypes.
    pub(crate) fn settled(self) -> Self {
        match self {
            Self::Loose(bound) if *bound != Self::Null => bound.settled(),
            Self::Class(class) if !class.arguments.is_empty() => {
                let arguments: Vec<Self> = class.arguments.iter().map(|ty| ty.settled()).collect();
                Self::Class(ClassType {
                    arguments: intern_types(&arguments),
                    ..class
                })
            }
            _ => self,
        }
    }

    /// The type argument `?`.
    pub(crate) fn any() -> Self {
        Self::wildcard(OBJECT, false)
    }

    /// Whether a type mentions one of several variables.
    fn mentions(self, variables: &[u32]) -> bool {
        match self {
            Self::Variable(variable) => variables.contains(&variable.id),
            Self::Wildcard(bound, _) | Self::Loose(bound) => bound.mentions(variables),
            Self::Class(class) => class.arguments.iter().any(|ty| ty.mentions(variables)),
            Self::Array(..) => self.element().is_some_and(|ty| ty.mentions(variables)),
            _ => false,
        }
    }

    /// The type that suits two others for `?:`, `switch` and type arguments, or `None` if it
    /// cannot be expressed.
    pub(crate) fn common(self, other: Self) -> Option<Self> {
        let (left, right) = (self.boxed().unwrap_or(self), other.boxed().unwrap_or(other));
        if left == Self::Null {
            return Some(right);
        }
        if left.is_subtype(right) {
            // `List` and `List<String>` are compatible both ways.
            let is_raw = matches!(right, Self::Class(class) if class.arguments.is_empty());
            return Some(if is_raw && right.is_subtype(left) {
                left
            } else {
                right
            });
        }
        if right.is_subtype(left) || right == Self::Null {
            return Some(left);
        }
        // The first supertypes that both have. Nearly all basic classes are `Comparable`, which
        // is of no use between different ones.
        let mut shared: Vec<ClassType> = Vec::new();
        let mut pending = left.supertypes();
        while !pending.is_empty() {
            let mut next = Vec::new();
            for ty in pending {
                let Self::Class(class) = ty else { continue };
                if class.name == "Comparable" || ty == OBJECT {
                    continue;
                }
                match right.as_super(class.index) {
                    Some(other) if other == class => shared.push(class),
                    Some(_) => shared.push(ClassType {
                        arguments: &[],
                        ..class
                    }),
                    None => next.extend(ty.supertypes()),
                }
            }
            pending = next;
        }
        shared.dedup();
        match shared[..] {
            [] => Some(OBJECT),
            [class] => Some(Self::Class(class)),
            _ => None,
        }
    }
}

/// The type that surrounding code expects of a call or object creation.
#[derive(Clone, Copy, Default)]
pub(crate) enum Context {
    #[default]
    Unknown,
    /// Some type, since the value is an argument of another call. What cannot be inferred
    /// stays open.
    Argument,
    Type(JavaType),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Relation {
    /// The variable must be a supertype.
    Above,
    Equal,
    /// The variable must be a subtype.
    Below,
}

/// What is known about the types that replace the variables of a method.
#[derive(Clone)]
pub(crate) struct Inference {
    types: Vec<JavaType>,
    variables: Vec<u32>,
    found: Vec<(u32, Relation, JavaType)>,
    /// What follows from the type that is expected of the result, which matters less.
    outside: Vec<(u32, Relation, JavaType)>,
}

impl Inference {
    /// Learns from the fact that `formal`, which has variables, relates to `actual`.
    pub(crate) fn relate(&mut self, formal: JavaType, actual: JavaType, relation: Relation) {
        if actual == JavaType::Null || !formal.mentions(&self.variables) {
            return;
        }
        let actual = actual.boxed().unwrap_or(actual);
        match formal {
            JavaType::Variable(variable) => self.found.push((variable.id, relation, actual)),
            JavaType::Array(..) => {
                if let (Some(formal), Some(actual)) = (formal.element(), actual.element())
                    && actual.is_reference()
                {
                    self.relate(formal, actual, relation);
                }
            }
            JavaType::Class(class) => {
                let pair = match (relation, actual) {
                    (Relation::Below, JavaType::Class(actual)) => {
                        formal.as_super(actual.index).map(|formal| (formal, actual))
                    }
                    _ => actual.as_super(class.index).map(|actual| (class, actual)),
                };
                let Some((formal, actual)) = pair else {
                    return;
                };
                for (&formal, &actual) in formal.arguments.iter().zip(actual.arguments) {
                    self.relate_arguments(formal, actual, relation);
                }
            }
            _ => {}
        }
    }

    fn relate_arguments(&mut self, formal: JavaType, actual: JavaType, relation: Relation) {
        match (formal, actual) {
            (JavaType::Wildcard(formal, _), JavaType::Loose(actual)) => {
                self.relate(*formal, *actual, Relation::Above);
            }
            (formal, JavaType::Loose(actual)) => self.relate(formal, *actual, Relation::Above),
            (JavaType::Wildcard(formal, false), JavaType::Wildcard(actual, false)) => {
                self.relate(*formal, *actual, Relation::Above);
            }
            (JavaType::Wildcard(formal, true), JavaType::Wildcard(actual, true)) => {
                self.relate(*formal, *actual, Relation::Below);
            }
            (JavaType::Wildcard(formal, false), actual) => {
                self.relate(*formal, actual, Relation::Above);
            }
            (JavaType::Wildcard(formal, true), actual) => {
                self.relate(*formal, actual, Relation::Below);
            }
            // An expected `?` says nothing.
            (_, JavaType::Wildcard(bound, false))
                if relation == Relation::Below && *bound == OBJECT => {}
            // Only for the expected type, as in `List<? extends Number> x = f()`.
            (formal, JavaType::Wildcard(actual, false)) if relation == Relation::Below => {
                self.relate(formal, *actual, Relation::Below);
            }
            (formal, JavaType::Wildcard(actual, true)) if relation == Relation::Below => {
                self.relate(formal, *actual, Relation::Above);
            }
            (formal, actual) => self.relate(formal, actual, Relation::Equal),
        }
    }

    /// Learns from the arguments of a call and the type that is expected of its result.
    pub(crate) fn new(
        variables: &[JavaType],
        parameters: &[JavaType],
        arguments: &[JavaType],
        result: Option<JavaType>,
        expected: Context,
    ) -> Self {
        let numbers = variables.iter().filter_map(|&ty| variable_number(ty));
        let mut inference = Self {
            types: variables.to_vec(),
            variables: numbers.collect(),
            found: Vec::new(),
            outside: Vec::new(),
        };
        if let (Some(result), Context::Type(expected)) = (result, expected) {
            inference.relate(result, expected, Relation::Below);
            inference.outside = std::mem::take(&mut inference.found);
        }
        for (&parameter, &argument) in parameters.iter().zip(arguments) {
            inference.relate(parameter, argument, Relation::Above);
        }
        inference
    }

    /// Finds the types for the variables, or `None` if there are none within the bounds.
    pub(crate) fn solve(&self) -> Option<Inferred> {
        let (types, open, loose) = self.types();
        // The bound of a known variable can tell more, as with `K` in `M extends Map<K, V>`.
        let mut more = Self {
            found: Vec::new(),
            ..self.clone()
        };
        for (variable, &(number, ty)) in self.types.iter().zip(&types) {
            if !open.is_empty() && !open.contains(&number) {
                for bound in variable.bounds() {
                    more.relate(bound, ty, Relation::Above);
                }
            }
        }
        more.found.retain(|(number, ..)| open.contains(number));
        let (types, open, loose) = if more.found.is_empty() {
            (types, open, loose)
        } else {
            more.outside.append(&mut more.found);
            more.found.clone_from(&self.found);
            more.types()
        };
        let known = |&(number, ty): &(u32, JavaType)| {
            let is_open = open.contains(&number);
            let unknown = || JavaType::loose(JavaType::Null);
            (number, if is_open { unknown() } else { ty })
        };
        let known: Substitution = types.iter().map(known).collect();
        let is_valid = |(&variable, &(number, ty)): (&JavaType, &(u32, JavaType))| {
            open.contains(&number)
                || matches!(ty, JavaType::Wildcard(..))
                || is_within_bounds(variable, ty, &known)
        };
        let is_valid = self.types.iter().zip(&types).all(is_valid);
        is_valid.then_some(Inferred { types, loose, open })
    }

    /// The types for the variables, and which of them are open or loose, as in `Inferred`.
    fn types(&self) -> (Substitution, Vec<u32>, Vec<u32>) {
        let of = |known: &[(u32, Relation, JavaType)], variable: u32, relation: Relation| {
            let is_match =
                |entry: &&(u32, Relation, JavaType)| entry.0 == variable && entry.1 == relation;
            let types: Vec<JavaType> = known.iter().filter(is_match).map(|entry| entry.2).collect();
            types
        };
        let mut types = Substitution::new();
        let mut open = Vec::new();
        let mut loose = Vec::new();
        for (&variable, &number) in self.types.iter().zip(&self.variables) {
            let first = |relation| of(&self.found, number, relation).first().copied();
            let outside = |relation| of(&self.outside, number, relation);
            let above = of(&self.found, number, Relation::Above);
            let suits = |ty: &JavaType| above.iter().all(|argument| argument.is_subtype(*ty));
            let lower = || {
                let (&first, rest) = above.split_first()?;
                rest.iter().copied().try_fold(first, JavaType::common)
            };
            let equal = first(Relation::Equal);
            if equal.is_none() {
                loose.push(number);
            }
            let ty = equal
                .or_else(|| outside(Relation::Equal).into_iter().find(suits))
                .or_else(lower)
                .or_else(|| first(Relation::Below))
                .or_else(|| outside(Relation::Above).first().copied())
                .or_else(|| outside(Relation::Below).first().copied());
            types.push((
                number,
                ty.unwrap_or_else(|| {
                    open.push(number);
                    variable.erased()
                }),
            ));
        }
        (types, open, loose)
    }
}

/// The result of inferring the variables of a method.
#[derive(Clone)]
pub(crate) struct Inferred {
    pub(crate) types: Substitution,
    /// The variables that could be replaced by supertypes just as well.
    loose: Vec<u32>,
    /// The variables that nothing is known about. They are replaced by a bound.
    open: Vec<u32>,
}

impl Inferred {
    /// Uses types that the program gives. Returns `None` if they are not within the bounds.
    pub(crate) fn explicit(variables: &[JavaType], types: &[JavaType]) -> Option<Self> {
        let types = pair(variables, types);
        let is_valid = |(&variable, &(_, ty)): (&JavaType, &(u32, JavaType))| {
            is_within_bounds(variable, ty, &types)
        };
        let is_valid = variables.iter().zip(&types).all(is_valid);
        is_valid.then_some(Self {
            types,
            loose: Vec::new(),
            open: Vec::new(),
        })
    }

    /// Whether nothing is known about a variable that a type mentions.
    pub(crate) fn is_open(&self, ty: JavaType) -> bool {
        ty.mentions(&self.open)
    }

    /// A type as far as it is known.
    pub(crate) fn known(&self, ty: JavaType) -> JavaType {
        let loosen = |&(number, ty): &(u32, JavaType)| {
            let is_open = self.open.contains(&number);
            let unknown = || JavaType::loose(JavaType::Null);
            (number, if is_open { unknown() } else { ty })
        };
        let types: Substitution = self.types.iter().map(loosen).collect();
        ty.substitute(&types, Side::Out)
    }

    /// The type of the call's result, given the one in terms of the variables.
    pub(crate) fn result(&self, result: JavaType, expected: Context) -> JavaType {
        if matches!(expected, Context::Argument) {
            let loosen = |&(number, ty): &(u32, JavaType)| {
                let ty = if self.open.contains(&number) {
                    JavaType::loose(JavaType::Null)
                } else if self.loose.contains(&number) {
                    JavaType::loose(ty)
                } else {
                    ty
                };
                (number, ty)
            };
            let types: Substitution = self.types.iter().map(loosen).collect();
            return result.substitute(&types, Side::Out);
        }
        result.substitute(&self.types, Side::Out)
    }
}

/// Whether a type can replace a variable, given the replacements of all variables that the
/// bounds may mention.
pub(crate) fn is_within_bounds(variable: JavaType, ty: JavaType, map: &[(u32, JavaType)]) -> bool {
    let mut bounds = variable.supertypes().into_iter();
    bounds.all(|bound| ty.is_subtype(bound.substitute(map, Side::Out)))
}
