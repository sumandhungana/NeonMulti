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
    ancestors: &[],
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
    name: &'static str,
    /// The positions of all superclasses and interfaces, direct or not.
    ancestors: &'static [u32],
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
        ancestors: &[u32],
        is_interface: bool,
        is_final: bool,
    ) -> Self {
        static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
        static ANCESTORS: Mutex<Option<HashSet<&'static [u32]>>> = Mutex::new(None);
        Self {
            index,
            is_interface,
            is_final,
            name: intern(&NAMES, name, |name| Box::leak(name.into())),
            ancestors: intern(&ANCESTORS, ancestors, |ancestors| {
                Box::leak(ancestors.into())
            }),
        }
    }

    fn extends(self, other: Self) -> bool {
        self.index == other.index || self.ancestors.contains(&other.index)
    }
}

/// The innermost element type of an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Scalar {
    /// By its position in [`SCALARS`].
    Basic(u8),
    Class(ClassType),
}

impl Scalar {
    fn ty(self) -> JavaType {
        match self {
            Self::Basic(index) => SCALARS[usize::from(index)],
            Self::Class(class) => JavaType::Class(class),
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
    classes: impl IntoIterator<Item = (ClassType, HeapTypeKind, Vec<HeapTypeId>)>,
) -> Vec<HeapType> {
    let mut types = vec![HeapType::array("String", Type::I16).extends([OBJECT.heap_type()])];
    for scalar in SCALARS {
        add_arrays(scalar, &mut types);
    }
    for (class, kind, supertypes) in classes {
        types.push(HeapType {
            name: class.name.to_owned(),
            kind,
            supertypes,
        });
        add_arrays(JavaType::Class(class), &mut types);
    }
    types
}

fn add_arrays(mut ty: JavaType, types: &mut Vec<HeapType>) {
    while let Some(array) = ty.array() {
        let array_type = HeapType::array(array.to_string(), ty.nir());
        types.push(array_type.extends([OBJECT.heap_type()]));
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
            Self::Class(class) => class.name,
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

    pub(crate) const fn nir(self) -> Type {
        match self {
            Self::Boolean => Type::Bool,
            Self::Byte => Type::I8,
            Self::Short | Self::Char => Type::I16,
            Self::Int => Type::I32,
            Self::Long => Type::I64,
            Self::Float => Type::F32,
            Self::Double => Type::F64,
            Self::String | Self::Class(_) | Self::Array(..) | Self::Null => {
                Type::Ref(self.heap_type())
            }
        }
    }

    /// The managed type behind a reference type, by its position in [`heap_types`].
    pub(crate) const fn heap_type(self) -> HeapTypeId {
        HeapTypeId::from_raw(match self {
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
        let scalar = SCALARS.iter().position(|&scalar| scalar == self)?;
        Some(Self::Array(Scalar::Basic(u8::try_from(scalar).ok()?), 1))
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
        let is_number = !matches!(self, Self::Char | Self::Boolean);
        Some(Self::Class(ClassType {
            index,
            is_interface: false,
            is_final: true,
            name,
            ancestors: if is_number { &[0, 1] } else { &[0] },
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

    /// The type that suits two others for `?:` and `switch`, or `None` if that is not
    /// known or cannot be expressed.
    pub(crate) fn common(self, other: Self) -> Option<Self> {
        let (left, right) = (self.boxed().unwrap_or(self), other.boxed().unwrap_or(other));
        if left.widens_to(right) {
            return Some(right);
        }
        if right.widens_to(left) {
            return Some(left);
        }
        if let (Self::Class(left), Self::Class(right)) = (left, right) {
            let mut shared = left.ancestors.iter();
            if shared.any(|class| *class != 0 && right.ancestors.contains(class)) {
                return None;
            }
        }
        Some(OBJECT)
    }

    pub(crate) const fn is_reference(self) -> bool {
        matches!(
            self,
            Self::String | Self::Class(_) | Self::Array(..) | Self::Null
        )
    }

    /// The value that fields have until they are assigned.
    pub(crate) const fn zero(self) -> Constant {
        match self {
            Self::Boolean => Constant::Bool(false),
            Self::Byte => Constant::I8(0),
            Self::Short | Self::Char => Constant::I16(0),
            Self::Int => Constant::I32(0),
            Self::Long => Constant::I64(0),
            Self::Float => Constant::F32(0.0),
            Self::Double => Constant::F64(0.0),
            Self::String | Self::Class(_) | Self::Array(..) | Self::Null => {
                Constant::NullRef(self.heap_type())
            }
        }
    }

    pub(crate) const fn is_numeric(self) -> bool {
        !matches!(self, Self::Boolean) && !self.is_reference()
    }

    pub(crate) const fn is_floating(self) -> bool {
        matches!(self, Self::Float | Self::Double)
    }

    pub(crate) const fn is_integral(self) -> bool {
        self.is_numeric() && !self.is_floating()
    }

    /// Whether a cast from a reference type to another can succeed for some object.
    pub(crate) fn can_be(self, to: Self) -> bool {
        let is_open = |ty| matches!(ty, Self::Class(class) if !class.is_final);
        let is_interface = |ty| matches!(ty, Self::Class(class) if class.is_interface);
        self.is_reference()
            && to.is_reference()
            && (self.widens_to(to)
                || to.widens_to(self)
                || (is_interface(self) && is_open(to))
                || (is_interface(to) && is_open(self)))
    }

    /// Whether a value converts implicitly, by identity or widening.
    pub(crate) fn widens_to(self, to: Self) -> bool {
        use JavaType::{Boolean, Byte, Char, Double, Float, Int, Long, Null, Short};
        self == to
            || match self {
                Null => to.is_reference(),
                Boolean | Double => false,
                Self::Class(class) => matches!(to, Self::Class(to) if class.extends(to)),
                Self::String | Self::Array(..) => to == OBJECT,
                Byte => matches!(to, Short | Int | Long | Float | Double),
                Short | Char => matches!(to, Int | Long | Float | Double),
                Int => matches!(to, Long | Float | Double),
                Long => matches!(to, Float | Double),
                Float => to == Double,
            }
    }

    /// The type that arithmetic on a single operand of this type is done in.
    pub(crate) const fn promoted(self) -> Self {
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
    pub(crate) const fn small_range(self) -> Option<(i64, i64)> {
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
