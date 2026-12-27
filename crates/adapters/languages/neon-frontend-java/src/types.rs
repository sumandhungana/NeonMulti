//! The supported Java types and the conversions between them.

use std::collections::HashSet;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use neon_nir::{Constant, ConvertOp, HeapType, HeapTypeId, HeapTypeKind, Type};

/// The types that arrays can consist of in the end, whatever their dimensions.
const SCALARS: [JavaType; 9] = [
    JavaType::Boolean,
    JavaType::Byte,
    JavaType::Short,
    JavaType::Char,
    JavaType::Int,
    JavaType::Long,
    JavaType::Float,
    JavaType::Double,
    JavaType::String,
];

/// `long` as the elements of an array.
pub(crate) const LONG: Scalar = Scalar::Basic(5);

/// The class that all others extend.
pub(crate) const OBJECT: JavaType = JavaType::Class(ClassType {
    index: 0,
    is_interface: false,
    is_final: false,
    name: "Object",
    arguments: &[],
});

/// The primitive types with the classes for their values as objects. These follow `Object`
/// and `Number` in the library, in this order.
const WRAPPERS: [(JavaType, &str); 8] = [
    (JavaType::Byte, "Byte"),
    (JavaType::Short, "Short"),
    (JavaType::Char, "Character"),
    (JavaType::Int, "Integer"),
    (JavaType::Long, "Long"),
    (JavaType::Float, "Float"),
    (JavaType::Double, "Double"),
    (JavaType::Boolean, "Boolean"),
];

/// The position of the first of these classes.
const FIRST_WRAPPER: u32 = 2;

/// How many dimensions an array can have.
const MAXIMUM_DIMENSIONS: u8 = 8;

/// A class or interface as a type, with what is needed to compare it to others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ClassType {
    /// The position among all classes. `Object` is the first.
    pub(crate) index: u32,
    pub(crate) is_interface: bool,
    pub(crate) is_final: bool,
    pub(crate) name: &'static str,
    /// The type arguments. Empty for a generic class means that none were given.
    pub(crate) arguments: &'static [JavaType],
}

/// Stores a value for the rest of the process, once however often it is needed.
fn intern<T: ?Sized + Eq + std::hash::Hash>(
    values: &Mutex<Option<HashSet<&'static T>>>,
    value: &T,
    leak: impl FnOnce(&T) -> &'static T,
) -> &'static T {
    let mut values = values.lock().unwrap_or_else(PoisonError::into_inner);
    let values = values.get_or_insert_default();
    values.get(value).copied().unwrap_or_else(|| {
        let value = leak(value);
        values.insert(value);
        value
    })
}

impl ClassType {
    pub(crate) fn new(
        index: u32,
        name: &str,
        arguments: &[JavaType],
        is_interface: bool,
        is_final: bool,
    ) -> Self {
        static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
        Self {
            index,
            is_interface,
            is_final,
            name: intern(&NAMES, name, |name| Box::leak(name.into())),
            arguments: intern_types(arguments),
        }
    }
}

/// Stores a list of types for the rest of the process.
pub(crate) fn intern_types(types: &[JavaType]) -> &'static [JavaType] {
    static TYPES: Mutex<Option<HashSet<&'static [JavaType]>>> = Mutex::new(None);
    if types.is_empty() {
        return &[];
    }
    intern(&TYPES, types, |types| Box::leak(types.into()))
}

/// A type variable, such as `T`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct VariableType {
    /// Distinguishes it from the other ones in the program.
    pub(crate) id: u32,
    pub(crate) name: &'static str,
    /// The type that compiled code uses instead, which is that of the first bound.
    pub(crate) erasure: &'static JavaType,
}

impl VariableType {
    pub(crate) fn new(id: u32, name: &str, erasure: JavaType) -> Self {
        static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
        Self {
            id,
            name: intern(&NAMES, name, |name| Box::leak(name.into())),
            erasure: &intern_types(&[erasure])[0],
        }
    }
}

/// The innermost element type of an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Scalar {
    /// By its position in [`SCALARS`].
    Basic(u8),
    Class(ClassType),
    Variable(VariableType),
}

impl Scalar {
    pub(crate) const STRING: Self = Self::Basic(8);

    fn ty(self) -> JavaType {
        match self {
            Self::Basic(index) => SCALARS[usize::from(index)],
            Self::Class(class) => JavaType::Class(class),
            Self::Variable(variable) => JavaType::Variable(variable),
        }
    }
}

/// How many managed types there are before those of the first class: `String` and the
/// arrays of basic types.
const BASIC_HEAP_TYPES: u32 = 1 + SCALARS.len() as u32 * MAXIMUM_DIMENSIONS as u32;

/// How many managed types a class has: itself, and arrays of it.
const CLASS_HEAP_TYPES: u32 = 1 + MAXIMUM_DIMENSIONS as u32;

/// Describes the managed types behind all reference types, in the order that
/// [`JavaType::heap_type`] assumes, given the classes with their shapes and supertypes.
pub(crate) fn heap_types(
    classes: impl IntoIterator<Item = (ClassType, HeapTypeKind, Vec<JavaType>)>,
) -> Vec<HeapType> {
    let string_supertypes: Vec<_> = JavaType::String
        .supertypes()
        .into_iter()
        .map(JavaType::erased)
        .collect();
    let string = HeapType::array("String", Type::I16);
    let mut types = vec![string.extends(string_supertypes.iter().map(|ty| ty.heap_type()))];
    for scalar in SCALARS {
        let supertypes: &[_] = if scalar == JavaType::String {
            &string_supertypes
        } else {
            &[]
        };
        add_arrays(scalar, supertypes, &mut types);
    }
    for (class, kind, supertypes) in classes {
        types.push(HeapType {
            name: class.name.to_owned(),
            kind,
            supertypes: supertypes.iter().map(|ty| ty.heap_type()).collect(),
        });
        add_arrays(JavaType::Class(class), &supertypes, &mut types);
    }
    types
}

/// Adds the arrays of a type, given its direct supertypes. An array is also one of those.
fn add_arrays(mut ty: JavaType, supertypes: &[JavaType], types: &mut Vec<HeapType>) {
    let mut supertypes = supertypes.to_vec();
    while let Some(array) = ty.array() {
        supertypes = supertypes.into_iter().filter_map(JavaType::array).collect();
        supertypes.push(OBJECT);
        let array_type = HeapType::array(array.to_string(), ty.stored().nir());
        types.push(array_type.extends(supertypes.iter().map(|ty| ty.heap_type())));
        ty = array;
    }
}

/// A type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum JavaType {
    Boolean,
    Byte,
    Short,
    Char,
    Int,
    Long,
    Float,
    Double,
    String,
    Class(ClassType),
    /// An array with the given number of dimensions.
    Array(Scalar, u8),
    /// The type of `null`.
    Null,
    Variable(VariableType),
    /// Only as a type argument: `? extends` the type, or `? super` if the flag is set.
    Wildcard(&'static JavaType, bool),
    /// Only as a type argument that was inferred for an argument of another call: the type or
    /// any supertype, depending on what that call needs. `Null` if nothing is known.
    Loose(&'static JavaType),
}

impl fmt::Display for JavaType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Boolean => "boolean",
            Self::Byte => "byte",
            Self::Short => "short",
            Self::Char => "char",

            Self::Int => "int",
            Self::Long => "long",
            Self::Float => "float",
            Self::Double => "double",
            Self::String => "String",
            Self::Null => "null",
            Self::Variable(variable) => variable.name,
            Self::Class(class) => {
                f.write_str(class.name)?;
                for (index, argument) in class.arguments.iter().enumerate() {
                    f.write_str(if index == 0 { "<" } else { ", " })?;
                    write!(f, "{argument}")?;
                }
                return f.write_str(if class.arguments.is_empty() { "" } else { ">" });
            }
            Self::Loose(bound) if **bound == Self::Null => "?",
            Self::Loose(bound) => return write!(f, "{bound}"),
            Self::Wildcard(bound, false) if **bound == OBJECT => "?",
            Self::Wildcard(bound, is_super) => {
                let word = if *is_super { "super" } else { "extends" };
                return write!(f, "? {word} {bound}");
            }
            Self::Array(scalar, dimensions) => {
                write!(f, "{}", scalar.ty())?;
                return (0..*dimensions).try_for_each(|_| f.write_str("[]"));
            }
        })
    }
}

impl JavaType {
    pub(crate) fn from_keyword(word: &str) -> Option<Self> {
        Some(match word {
            "boolean" => Self::Boolean,
            "byte" => Self::Byte,
            "short" => Self::Short,
            "char" => Self::Char,
            "int" => Self::Int,
            "long" => Self::Long,
            "float" => Self::Float,
            "double" => Self::Double,
            _ => return None,
        })
    }

    pub(crate) fn nir(self) -> Type {
        match self {
            Self::Boolean => Type::Bool,
            Self::Byte => Type::I8,
            Self::Short | Self::Char => Type::I16,
            Self::Int => Type::I32,
            Self::Long => Type::I64,
            Self::Float => Type::F32,
            Self::Double => Type::F64,
            Self::String
            | Self::Class(_)
            | Self::Variable(_)
            | Self::Wildcard(..)
            | Self::Loose(_)
            | Self::Array(..)
            | Self::Null => Type::Ref(self.heap_type()),
        }
    }

    /// The managed type behind a reference type, by its position in [`heap_types`].
    pub(crate) fn heap_type(self) -> HeapTypeId {
        HeapTypeId::from_raw(match self.erased() {
            Self::Array(Scalar::Basic(scalar), dimensions) => {
                scalar as u32 * MAXIMUM_DIMENSIONS as u32 + dimensions as u32
            }
            Self::Class(class) => BASIC_HEAP_TYPES + class.index * CLASS_HEAP_TYPES,
            Self::Array(Scalar::Class(class), dimensions) => {
                BASIC_HEAP_TYPES + class.index * CLASS_HEAP_TYPES + dimensions as u32
            }
            _ => 0,
        })
    }

    /// The type of arrays with elements of this type, or `None` if they would have
    /// too many dimensions.
    pub(crate) fn array(self) -> Option<Self> {
        if let Self::Array(scalar, dimensions) = self {
            return (dimensions < MAXIMUM_DIMENSIONS)
                .then_some(Self::Array(scalar, dimensions + 1));
        }
        if let Self::Class(class) = self {
            return Some(Self::Array(Scalar::Class(class), 1));
        }
        if let Self::Variable(variable) = self {
            return Some(Self::Array(Scalar::Variable(variable), 1));
        }
        let scalar = SCALARS.iter().position(|&scalar| scalar == self)?;
        Some(Self::Array(Scalar::Basic(u8::try_from(scalar).ok()?), 1))
    }

    /// The type as which arrays hold elements of this type. It is the same for all objects, so
    /// that arrays can be used as arrays of a superclass.
    pub(crate) fn stored(self) -> Self {
        if self.is_reference() { OBJECT } else { self }
    }

    /// Whether there can be objects of other types behind references of this type.
    pub(crate) fn has_subtypes(self) -> bool {
        match self {
            Self::Class(class) => !class.is_final,
            Self::Variable(_) => true,
            Self::Array(..) => self.element().is_some_and(Self::has_subtypes),
            _ => false,
        }
    }

    /// The type of the elements of an array.
    pub(crate) fn element(self) -> Option<Self> {
        match self {
            Self::Array(scalar, 1) => Some(scalar.ty()),
            Self::Array(scalar, dimensions) => Some(Self::Array(scalar, dimensions - 1)),
            _ => None,
        }
    }

    /// The class for values of a primitive type as objects.
    pub(crate) fn boxed(self) -> Option<Self> {
        let mut wrappers = (FIRST_WRAPPER..).zip(WRAPPERS);
        let (index, (_, name)) = wrappers.find(|&(_, (ty, _))| ty == self)?;
        Some(Self::Class(ClassType {
            index,
            is_interface: false,
            is_final: true,
            name,
            arguments: &[],
        }))
    }

    /// The primitive type whose values the objects of a class hold.
    pub(crate) fn unboxed(self) -> Option<Self> {
        let Self::Class(class) = self else {
            return None;
        };
        let index = class.index.checked_sub(FIRST_WRAPPER)?;
        let (ty, _) = WRAPPERS.get(usize::try_from(index).ok()?)?;
        Some(*ty)
    }

    /// The type itself if it is primitive, or that of the values in its objects.
    pub(crate) fn primitive(self) -> Option<Self> {
        if self.is_reference() {
            self.unboxed()
        } else {
            Some(self)
        }
    }

    /// Whether a value converts implicitly, also between primitive types and objects.
    pub(crate) fn adapts_to(self, to: Self) -> bool {
        let adapts = |ty: Option<Self>| ty.is_some_and(|ty| ty.widens_to(to));
        self.widens_to(to) || adapts(self.boxed()) || adapts(self.unboxed())
    }

    pub(crate) fn is_reference(self) -> bool {
        matches!(
            self,
            Self::String
                | Self::Class(_)
                | Self::Variable(_)
                | Self::Wildcard(..)
                | Self::Loose(_)
                | Self::Array(..)
                | Self::Null
        )
    }

    /// The value that fields have until they are assigned.
    pub(crate) fn zero(self) -> Constant {
        match self {
            Self::Boolean => Constant::Bool(false),
            Self::Byte => Constant::I8(0),
            Self::Short | Self::Char => Constant::I16(0),
            Self::Int => Constant::I32(0),
            Self::Long => Constant::I64(0),
            Self::Float => Constant::F32(0.0),
            Self::Double => Constant::F64(0.0),
            Self::String
            | Self::Class(_)
            | Self::Variable(_)
            | Self::Wildcard(..)
            | Self::Loose(_)
            | Self::Array(..)
            | Self::Null => Constant::NullRef(self.heap_type()),
        }
    }

    pub(crate) fn is_numeric(self) -> bool {
        !matches!(self, Self::Boolean) && !self.is_reference()
    }

    pub(crate) fn is_floating(self) -> bool {
        matches!(self, Self::Float | Self::Double)
    }

    pub(crate) fn is_integral(self) -> bool {
        self.is_numeric() && !self.is_floating()
    }

    /// Whether a cast from a reference type to another can succeed for some object.
    pub(crate) fn can_be(self, to: Self) -> bool {
        if let (Self::Class(from), Self::Class(target)) = (self, to)
            && from.index == target.index
        {
            let is_exact = |ty: &Self| !matches!(ty, Self::Wildcard(..) | Self::Variable(_));
            let mut pairs = from.arguments.iter().zip(target.arguments);
            return !pairs.any(|(from, to)| from != to && is_exact(from) && is_exact(to));
        }
        let (from, to) = (self.erased(), to.erased());
        let is_open = |ty| matches!(ty, Self::Class(class) if !class.is_final);
        let is_interface = |ty| matches!(ty, Self::Class(class) if class.is_interface);
        if let (Some(element), Some(to)) = (self.element(), to.element()) {
            return element == to || element.can_be(to);
        }
        from.is_reference()
            && to.is_reference()
            && (from.widens_to(to)
                || to.widens_to(from)
                || (is_interface(from) && is_open(to))
                || (is_interface(to) && is_open(from)))
    }

    /// Whether a value converts implicitly, by identity or widening.
    pub(crate) fn widens_to(self, to: Self) -> bool {
        use JavaType::{Boolean, Byte, Char, Double, Float, Int, Long, Null, Short};
        self == to
            || match self {
                Null => to.is_reference(),
                Boolean | Double => false,
                Self::String
                | Self::Class(_)
                | Self::Variable(_)
                | Self::Wildcard(..)
                | Self::Loose(_)
                | Self::Array(..) => self.is_subtype(to),
                Byte => matches!(to, Short | Int | Long | Float | Double),
                Short | Char => matches!(to, Int | Long | Float | Double),
                Int => matches!(to, Long | Float | Double),
                Long => matches!(to, Float | Double),
                Float => to == Double,
            }
    }

    /// The type that arithmetic on a single operand of this type is done in.
    pub(crate) fn promoted(self) -> Self {
        match self {
            Self::Byte | Self::Short | Self::Char => Self::Int,
            other => other,
        }
    }

    /// The type that arithmetic on two numeric operands is done in.
    pub(crate) fn promoted_with(self, other: Self) -> Self {
        [Self::Double, Self::Float, Self::Long]
            .into_iter()
            .find(|&ty| self == ty || other == ty)
            .unwrap_or(Self::Int)
    }

    /// The range of values, for the types that constants narrow to implicitly.
    pub(crate) fn small_range(self) -> Option<(i64, i64)> {
        match self {
            Self::Byte => Some((-0x80, 0x7f)),
            Self::Short => Some((-0x8000, 0x7fff)),
            Self::Char => Some((0, 0xffff)),
            _ => None,
        }
    }

    /// The operations that convert a numeric value, with the type after each.
    pub(crate) fn conversion_to(self, to: Self) -> Vec<(ConvertOp, Type)> {
        let (from, target) = (self.nir(), to.nir());
        match (self.is_floating(), to.is_floating()) {
            (false, false) => match from.integer_bits().cmp(&target.integer_bits()) {
                // Includes `short` to `char` and back, which keep their bits.
                std::cmp::Ordering::Equal => Vec::new(),
                std::cmp::Ordering::Greater => vec![(ConvertOp::Trunc, target)],
                std::cmp::Ordering::Less if self == Self::Char => vec![(ConvertOp::ZExt, target)],
                std::cmp::Ordering::Less => vec![(ConvertOp::SExt, target)],
            },
            (false, true) => {
                let mut steps = self.conversion_to(self.promoted());
                steps.push((ConvertOp::SiToFp, target));
                steps
            }
            // Types narrower than `int` are reached through `int`.
            (true, false) if to == Self::Long => vec![(ConvertOp::FpToSi, target)],
            (true, false) => {
                let mut steps = vec![(ConvertOp::FpToSi, Type::I32)];
                steps.extend(Self::Int.conversion_to(to));
                steps
            }
            (true, true) => match (self, to) {
                (Self::Float, Self::Double) => vec![(ConvertOp::FpExt, target)],
                (Self::Double, Self::Float) => vec![(ConvertOp::FpTrunc, target)],
                _ => Vec::new(),
            },
        }
    }
}
