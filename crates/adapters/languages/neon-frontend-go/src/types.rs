//! Types and constant values.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use neon_nir::{Constant, ConvertOp, FieldIndex, HeapType, HeapTypeId, HeapTypeKind, Type};

use crate::ast::Direction;
use crate::number::Number;

/// A type of Go. `byte` and `rune` are other names for `uint8` and `int32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GoType {
    Bool,
    String,
    /// The type of `nil`.
    Nil,
    /// A slice, by its position in [`Types`].
    Slice(usize),
    /// An array, by its position in [`Types`].
    Array(usize),
    /// A pointer, by its position in [`Types`].
    Pointer(usize),
    /// A structure, by its position in [`Types`].
    Structure(usize),
    /// A function, by its position in [`Types`].
    Function(usize),
    /// An interface, by its position in [`Types`].
    Interface(usize),
    /// A map, by its position in [`Types`].
    Map(usize),
    /// A channel, by its position in [`Types`].
    Channel(usize),
    /// A type that generic code leaves open, by its position in [`Types`].
    Parameter(usize),
    /// A type that a program defines, by its position in [`Types`].
    Named(usize),
    /// The same for a type whose values are numbers, strings or `bool`, with their type.
    Basic(usize, &'static GoType),
    Int,
    Int8,
    Int16,
    Int32,
    Int64,
    Uint,
    Uint8,
    Uint16,
    Uint32,
    Uint64,
    Uintptr,
    Float32,
    Float64,
    // The types of numeric constants that have no type of their own yet. Operations on two of
    // them have the type that comes last.
    UntypedInt,
    UntypedRune,
    UntypedFloat,
    // The types of other constants and of comparisons that have no type of their own yet.
    UntypedBool,
    UntypedString,
}

/// Why a type cannot represent a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unrepresentable {
    Overflow,
    Truncated,
}

impl GoType {
    /// Finds a type by its predeclared name.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "bool" => Self::Bool,
            "string" => Self::String,
            "int" => Self::Int,
            "int8" => Self::Int8,
            "int16" => Self::Int16,
            "int32" | "rune" => Self::Int32,
            "int64" => Self::Int64,
            "uint" => Self::Uint,
            "uint8" | "byte" => Self::Uint8,
            "uint16" => Self::Uint16,
            "uint32" => Self::Uint32,
            "uint64" => Self::Uint64,
            "uintptr" => Self::Uintptr,
            "float32" => Self::Float32,
            "float64" => Self::Float64,
            _ => return None,
        })
    }

    /// The type itself, or the one that decides on the values and operations if it is defined by
    /// the program or untyped and not a number.
    pub(crate) fn basic(self) -> Self {
        match self {
            Self::Basic(_, basic) => *basic,
            Self::UntypedBool => Self::Bool,
            Self::UntypedString => Self::String,
            _ => self,
        }
    }

    /// The type that the program defines at a position, given what it consists of.
    fn defined(index: usize, underlying: Self) -> Self {
        let basic = match underlying {
            Self::Bool => &Self::Bool,
            Self::String => &Self::String,
            Self::Int => &Self::Int,
            Self::Int8 => &Self::Int8,
            Self::Int16 => &Self::Int16,
            Self::Int32 => &Self::Int32,
            Self::Int64 => &Self::Int64,
            Self::Uint => &Self::Uint,
            Self::Uint8 => &Self::Uint8,
            Self::Uint16 => &Self::Uint16,
            Self::Uint32 => &Self::Uint32,
            Self::Uint64 => &Self::Uint64,
            Self::Uintptr => &Self::Uintptr,
            Self::Float32 => &Self::Float32,
            Self::Float64 => &Self::Float64,
            _ => return Self::Named(index),
        };
        Self::Basic(index, basic)
    }

    /// The position of a type that the program defines.
    pub(crate) fn defined_index(self) -> Option<usize> {
        match self {
            Self::Named(index) | Self::Basic(index, _) => Some(index),
            _ => None,
        }
    }

    /// Whether the type has a name, so that others are not identical to it.
    pub(crate) fn has_name(self) -> bool {
        !matches!(
            self,
            Self::Slice(_)
                | Self::Array(_)
                | Self::Pointer(_)
                | Self::Structure(_)
                | Self::Function(_)
                | Self::Interface(_)
                | Self::Map(_)
                | Self::Channel(_)
        )
    }

    /// Whether it is the type of a constant number without a type.
    pub(crate) fn is_untyped(self) -> bool {
        matches!(
            self,
            Self::UntypedInt | Self::UntypedRune | Self::UntypedFloat
        )
    }

    pub(crate) fn is_float(self) -> bool {
        matches!(
            self.basic(),
            Self::Float32 | Self::Float64 | Self::UntypedFloat
        )
    }

    pub(crate) fn is_integer(self) -> bool {
        self.is_numeric() && !self.is_float()
    }

    pub(crate) fn is_numeric(self) -> bool {
        !matches!(
            self.basic(),
            Self::Bool
                | Self::String
                | Self::Nil
                | Self::Slice(_)
                | Self::Array(_)
                | Self::Pointer(_)
                | Self::Structure(_)
                | Self::Function(_)
                | Self::Interface(_)
                | Self::Map(_)
                | Self::Channel(_)
                | Self::Parameter(_)
                | Self::Named(_)
        )
    }

    /// Whether NIR has one type for the values. All others are taken apart.
    pub(crate) fn is_scalar(self) -> bool {
        self.is_numeric() || self.basic() == Self::Bool
    }

    pub(crate) fn is_unsigned(self) -> bool {
        matches!(
            self.basic(),
            Self::Uint | Self::Uint8 | Self::Uint16 | Self::Uint32 | Self::Uint64 | Self::Uintptr
        )
    }

    /// The type that a variable gets from a value of this type.
    pub(crate) fn default(self) -> Self {
        match self {
            Self::UntypedInt => Self::Int,
            Self::UntypedRune => Self::Int32,
            Self::UntypedFloat => Self::Float64,
            Self::UntypedBool => Self::Bool,
            Self::UntypedString => Self::String,
            _ => self,
        }
    }

    /// The type of an operation on this and another type, both of them untyped.
    pub(crate) fn wider(self, other: Self) -> Self {
        let rank = |ty| match ty {
            Self::UntypedInt => 0,
            Self::UntypedRune => 1,
            _ => 2,
        };
        if rank(self) < rank(other) {
            other
        } else {
            self
        }
    }

    /// The type of values in NIR, for scalar types. Constants without a type have that of
    /// their default type.
    pub(crate) fn nir(self) -> Type {
        match self.basic() {
            Self::Bool => Type::Bool,
            Self::Int8 | Self::Uint8 => Type::I8,
            Self::Int16 | Self::Uint16 => Type::I16,
            Self::Int32 | Self::Uint32 | Self::UntypedRune => Type::I32,
            Self::Int
            | Self::Int64
            | Self::Uint
            | Self::Uint64
            | Self::Uintptr
            | Self::UntypedInt => Type::I64,
            Self::Float32 => Type::F32,
            Self::Float64 | Self::UntypedFloat => Type::F64,
            // These are not scalar; see `Types::parts`.
            _ => Type::Ptr,
        }
    }

    /// The number of bits of an integer type, or 0.
    pub(crate) fn bits(self) -> u32 {
        self.nir().integer_bits().unwrap_or(0)
    }

    /// Converts a number to the nearest value of a numeric type, which must be exact for
    /// integers.
    pub(crate) fn represent(self, number: &Number) -> Result<Number, Unrepresentable> {
        let nearest = match self.basic() {
            Self::UntypedFloat => return Ok(number.clone()),
            Self::Float32 => number.to_f32().map(f64::from),
            Self::Float64 => number.to_f64(),
            _ if !number.is_integer() => return Err(Unrepresentable::Truncated),
            Self::UntypedInt | Self::UntypedRune => return Ok(number.clone()),
            _ => {
                let bits = self.bits() as usize;
                let fits = if self.is_unsigned() {
                    !number.is_negative() && number.bits() <= bits
                } else if number.is_negative() {
                    // The lowest number needs one bit more than its complement.
                    number
                        .combine(crate::number::BitOp::Xor, &(-1).into())
                        .bits()
                        < bits
                } else {
                    number.bits() < bits
                };
                return if fits {
                    Ok(number.clone())
                } else {
                    Err(Unrepresentable::Overflow)
                };
            }
        };
        nearest
            .map(Number::from_f64)
            .ok_or(Unrepresentable::Overflow)
    }

    /// Creates a constant for a number that the type can represent.
    pub(crate) fn constant(self, number: &Number) -> Constant {
        let bits = if self.is_integer() {
            number.low_bits()
        } else {
            0
        };
        match self.nir() {
            Type::I8 => Constant::I8(bits as i8),
            Type::I16 => Constant::I16(bits as i16),
            Type::I32 => Constant::I32(bits as i32),
            Type::F32 => Constant::F32(number.to_f32().unwrap_or(f32::INFINITY)),
            Type::F64 => Constant::F64(number.to_f64().unwrap_or(f64::INFINITY)),
            _ => Constant::I64(bits),
        }
    }

    /// The operation that converts to another numeric type, or `None` if the values stay as
    /// they are.
    pub(crate) fn conversion_to(self, to: Self) -> Option<ConvertOp> {
        let is_unsigned = self.is_unsigned();
        match (self.is_float(), to.is_float()) {
            (false, false) => match self.bits().cmp(&to.bits()) {
                std::cmp::Ordering::Less if is_unsigned => Some(ConvertOp::ZExt),
                std::cmp::Ordering::Less => Some(ConvertOp::SExt),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(ConvertOp::Trunc),
            },
            (false, true) if is_unsigned => Some(ConvertOp::UiToFp),
            (false, true) => Some(ConvertOp::SiToFp),
            (true, false) if to.is_unsigned() => Some(ConvertOp::FpToUi),
            (true, false) => Some(ConvertOp::FpToSi),
            (true, true) => match (self.nir(), to.nir()) {
                (Type::F32, Type::F64) => Some(ConvertOp::FpExt),
                (Type::F64, Type::F32) => Some(ConvertOp::FpTrunc),
                _ => None,
            },
        }
    }
}

/// Shows the type without its elements; [`Types::name`] knows those.
impl fmt::Display for GoType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Bool => "bool",
            Self::String => "string",
            Self::Nil => "untyped nil",
            Self::Slice(_) => "slice",
            Self::Array(_) => "array",
            Self::Pointer(_) => "pointer",
            Self::Structure(_) => "struct",
            Self::Function(_) => "func",
            Self::Interface(_) => "interface",
            Self::Map(_) => "map",
            Self::Channel(_) => "chan",
            Self::Parameter(_) => "type parameter",
            Self::Named(_) => "type",
            Self::Basic(_, basic) => return basic.fmt(f),
            Self::Int => "int",
            Self::Int8 => "int8",
            Self::Int16 => "int16",
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Uint => "uint",
            Self::Uint8 => "uint8",
            Self::Uint16 => "uint16",
            Self::Uint32 => "uint32",
            Self::Uint64 => "uint64",
            Self::Uintptr => "uintptr",
            Self::Float32 => "float32",
            Self::Float64 => "float64",
            Self::UntypedInt => "untyped int",
            Self::UntypedRune => "untyped rune",
            Self::UntypedFloat => "untyped float",
            Self::UntypedBool => "untyped bool",
            Self::UntypedString => "untyped string",
        })
    }
}

/// What a slice or array consists of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct List {
    element: GoType,
    /// The number of elements of an array, or `None` for a slice.
    length: Option<i64>,
}

/// A field of a structure.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) ty: GoType,
    pub(crate) is_embedded: bool,
    pub(crate) tag: Vec<u8>,
}

/// The parameters and results of a function.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Signature {
    pub(crate) parameters: Vec<GoType>,
    /// Whether the last parameter, a slice, takes any number of arguments.
    pub(crate) is_variadic: bool,
    pub(crate) results: Vec<GoType>,
}

/// A method of an interface.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Method {
    pub(crate) name: String,
    pub(crate) signature: Signature,
}

/// An interface.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Interface {
    /// Sorted by their names.
    pub(crate) methods: Vec<Method>,
    /// The types that it is limited to if it is a constraint. Those with `true` stand for all
    /// types that are defined as this one.
    pub(crate) set: Option<Vec<(bool, GoType)>>,
    /// Whether all types must have `==`.
    pub(crate) is_comparable: bool,
}

/// A generic type or function, and the types that it is used with.
pub(crate) type Origin = (usize, Vec<GoType>);

/// A type that a program defines.
#[derive(Debug)]
struct Definition {
    name: String,
    /// Whether it belongs to the library. Its name then begins with that of its package.
    is_library: bool,
    /// What it is defined as, which can be another defined type, once that is known.
    ty: Option<GoType>,
    /// What it was created from if it is a generic type.
    origin: Option<Origin>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Map {
    key: GoType,
    value: GoType,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Channel {
    element: GoType,
    direction: Direction,
}

/// A type that generic code leaves open.
#[derive(Debug)]
struct Parameter {
    name: String,
    constraint: Option<GoType>,
}

/// What a pointer refers to, if that is neither a structure nor an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Target {
    /// A variable that has an object of its own, which is the pointer.
    Variable,
    /// An element: the array and the index.
    Element,
    /// A field: the object of the structure. Its type and the position are part of the type.
    Field(usize, usize),
    /// A variable of the package, by the first of its global variables.
    Global(usize),
}

/// The objects for pointers to values of a type.
#[derive(Debug)]
struct Pointers {
    /// The supertype of all others.
    any: HeapTypeId,
    targets: BTreeMap<Target, HeapTypeId>,
}

/// The most values that a structure may be taken apart into.
const MAXIMUM_PARTS: usize = 1000;

/// The most bytes that a value may have in Go.
const MAXIMUM_SIZE: i64 = 1 << 40;

/// Why a type cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unusable {
    /// It contains itself, not only through pointers and the like.
    Recursive(GoType),
    /// It is a slice that consists of slices of the same type.
    OnlyLists,
    TooLarge,
}

/// The fields of the object for a string or slice within an array.
pub(crate) const BOX_FIELDS: [&str; 4] = ["array", "start", "length", "capacity"];

/// The types that the program uses.
///
/// - Strings are three values: an array of bytes, where the string starts in it, and its
///   length. The array is null only if the length is 0.
/// - Slices are four values: an array, a start, a length and a capacity. The array is null for
///   `nil`.
/// - Arrays are an object, which belongs to one variable.
/// - In the arrays of NIR, strings and slices are objects with these values that never change,
///   or null for the zero value. Arrays and structures in arrays are created when they are first
///   needed.
/// - Structures are the values of all of their fields, or `false` if there are none. If something
///   refers to a variable, and in arrays and other structures, a structure is an object that
///   belongs there. All arrays and structures in it exist from the start.
/// - Pointers to structures and arrays are references to those objects. Others are objects that
///   know where the value is; see [`Target`]. Null is `nil`.
/// - Interfaces are objects with the parts of a value, whose type says which type the value has.
/// - Maps are references to a structure of the library, or null for `nil`.
/// - Functions are objects with what they need from the functions around them, or null for `nil`.
#[derive(Debug, Default)]
pub(crate) struct Types {
    lists: Vec<List>,
    /// The types that pointers refer to.
    pointers: Vec<GoType>,
    structures: Vec<Vec<Field>>,
    signatures: Vec<Signature>,
    interfaces: Vec<Interface>,
    maps: Vec<Map>,
    /// The pointers of the library that maps are, by the positions of these.
    map_pointers: HashMap<usize, GoType>,
    channels: Vec<Channel>,
    /// The same for channels.
    channel_pointers: HashMap<usize, GoType>,
    parameters: Vec<Parameter>,
    /// The supertype of the objects for values in interfaces.
    any: Option<HeapTypeId>,
    /// These objects by the type of the value.
    dynamic: Vec<(GoType, HeapTypeId)>,
    /// The type `error`.
    error: Option<GoType>,
    definitions: Vec<Definition>,
    /// Types that were found to be usable.
    usable: HashSet<GoType>,
    /// The number of bytes of structures in Go, and the alignment.
    sizes: HashMap<usize, (i64, i64)>,
    comparable: HashMap<usize, bool>,
    /// The objects for structures.
    objects: HashMap<usize, HeapTypeId>,
    /// The objects for pointers by what these refer to.
    pointer_objects: HashMap<GoType, Pointers>,
    /// The supertypes of all functions with the same signature.
    functions: HashMap<usize, HeapTypeId>,
    pub(crate) heap_types: Vec<HeapType>,
    /// The supertype of everything that has an address in Go.
    root: Option<HeapTypeId>,
    /// The supertype of all arrays, for functions of the runtime that take any of them.
    any_array: Option<HeapTypeId>,
    /// The arrays of NIR by the type of their elements.
    arrays: HashMap<Type, HeapTypeId>,
    /// The objects for strings and slices by the array and whether they have a capacity.
    boxes: HashMap<(HeapTypeId, bool), HeapTypeId>,
}

impl Types {
    fn list(&mut self, list: List) -> usize {
        let known = self.lists.iter().position(|&known| known == list);
        known.unwrap_or_else(|| {
            self.lists.push(list);
            self.lists.len() - 1
        })
    }

    pub(crate) fn slice(&mut self, element: GoType) -> GoType {
        GoType::Slice(self.list(List {
            element,
            length: None,
        }))
    }

    pub(crate) fn array(&mut self, element: GoType, length: i64) -> GoType {
        GoType::Array(self.list(List {
            element,
            length: Some(length),
        }))
    }

    pub(crate) fn pointer(&mut self, target: GoType) -> GoType {
        GoType::Pointer(position_of(&mut self.pointers, target))
    }

    pub(crate) fn structure(&mut self, fields: Vec<Field>) -> GoType {
        GoType::Structure(position_of(&mut self.structures, fields))
    }

    pub(crate) fn function(&mut self, signature: Signature) -> GoType {
        GoType::Function(position_of(&mut self.signatures, signature))
    }

    pub(crate) fn map(&mut self, key: GoType, value: GoType) -> GoType {
        GoType::Map(position_of(&mut self.maps, Map { key, value }))
    }

    /// The types of the keys and values of a map.
    pub(crate) fn entry(&self, ty: GoType) -> Option<(GoType, GoType)> {
        match self.underlying(ty) {
            GoType::Map(index) => Some((self.maps[index].key, self.maps[index].value)),
            _ => None,
        }
    }

    /// The pointer of the library that a map is.
    pub(crate) fn map_pointer(&self, ty: GoType) -> Option<GoType> {
        match self.underlying(ty) {
            GoType::Map(index) => self.map_pointers.get(&index).copied(),
            _ => None,
        }
    }

    pub(crate) fn set_map_pointer(&mut self, ty: GoType, pointer: GoType) {
        if let GoType::Map(index) = ty {
            self.map_pointers.insert(index, pointer);
        }
    }

    pub(crate) fn channel_of(&mut self, element: GoType, direction: Direction) -> GoType {
        let channel = Channel { element, direction };
        GoType::Channel(position_of(&mut self.channels, channel))
    }

    /// The type of the elements of a channel, and what can be done with it.
    pub(crate) fn channel(&self, ty: GoType) -> Option<(GoType, Direction)> {
        match self.underlying(ty) {
            GoType::Channel(index) => {
                let channel = self.channels[index];
                Some((channel.element, channel.direction))
            }
            _ => None,
        }
    }

    /// Whether a channel can take the place of one that permits less.
    pub(crate) fn is_restricted(&self, from: GoType, to: GoType) -> bool {
        match (self.channel(from), self.channel(to)) {
            (Some((from_element, Direction::Both)), Some((to_element, _))) => {
                from_element == to_element && !(from.has_name() && to.has_name())
            }
            _ => false,
        }
    }

    /// The pointer of the library that a channel is.
    pub(crate) fn channel_pointer(&self, ty: GoType) -> Option<GoType> {
        match self.underlying(ty) {
            GoType::Channel(index) => self.channel_pointers.get(&index).copied(),
            _ => None,
        }
    }

    pub(crate) fn set_channel_pointer(&mut self, ty: GoType, pointer: GoType) {
        if let GoType::Channel(index) = ty {
            self.channel_pointers.insert(index, pointer);
        }
    }

    /// Adds a type that generic code leaves open.
    pub(crate) fn parameter(&mut self, name: &str) -> GoType {
        self.parameters.push(Parameter {
            name: name.to_owned(),
            constraint: None,
        });
        GoType::Parameter(self.parameters.len() - 1)
    }

    pub(crate) fn constrain(&mut self, parameter: GoType, constraint: GoType) {
        if let GoType::Parameter(index) = parameter {
            self.parameters[index].constraint = Some(constraint);
        }
    }

    /// The interface that limits a type which generic code leaves open.
    pub(crate) fn constraint(&self, ty: GoType) -> Option<&Interface> {
        match ty {
            GoType::Parameter(index) => self.interface_of(self.parameters[index].constraint?),
            _ => None,
        }
    }

    pub(crate) fn interface_of(&self, ty: GoType) -> Option<&Interface> {
        match self.underlying(ty) {
            GoType::Interface(index) => Some(&self.interfaces[index]),
            _ => None,
        }
    }

    /// The type that all types of a constraint are defined as, if there is only one.
    pub(crate) fn core(&self, ty: GoType) -> Option<GoType> {
        let mut set = self.constraint(ty)?.set.as_ref()?.iter();
        let first = self.underlying(set.next()?.1);
        set.all(|&(_, ty)| self.underlying(ty) == first)
            .then_some(first)
    }

    /// Whether something is true for a type, or all that can take its place in generic code.
    pub(crate) fn all(&self, ty: GoType, is_true: impl Fn(GoType) -> bool) -> bool {
        match (ty, self.constraint(ty)) {
            (GoType::Parameter(_), Some(Interface { set: Some(set), .. })) => {
                !set.is_empty() && set.iter().all(|&(_, ty)| is_true(ty))
            }
            (GoType::Parameter(_), _) => false,
            _ => is_true(ty),
        }
    }

    /// Gives a type that generic code leaves open another name.
    pub(crate) fn rename(&mut self, ty: GoType, name: &str) {
        if let GoType::Parameter(index) = ty {
            name.clone_into(&mut self.parameters[index].name);
        }
    }

    /// Finds out which types make a pattern with open types equal to another type. Returns whether
    /// that is possible. A pattern without open types suits everything, since that is checked
    /// later.
    pub(crate) fn unify(
        &self,
        pattern: GoType,
        ty: GoType,
        known: &mut HashMap<GoType, GoType>,
    ) -> bool {
        if let GoType::Parameter(_) = pattern {
            return match known.get(&pattern).copied() {
                None => {
                    known.insert(pattern, ty);
                    true
                }
                Some(known_ty) if known_ty == ty => true,
                // One of them can be a defined type, which then decides.
                Some(known_ty) => {
                    let is_same = self.underlying(known_ty) == self.underlying(ty);
                    if is_same && !known_ty.has_name() {
                        known.insert(pattern, ty);
                    }
                    is_same && !(known_ty.has_name() && ty.has_name())
                }
            };
        }
        if !self.is_open(pattern) {
            return true;
        }
        if let Some((generic, types)) = self.origin(pattern) {
            let Some((other, others)) = self.origin(ty) else {
                // Interfaces accept other types, and types without a name suit others that are
                // defined in the same way.
                return self.interface_of(pattern).is_some()
                    || !ty.has_name() && self.unify(self.underlying(pattern), ty, known);
            };
            let mut pairs = types.iter().zip(others);
            return generic == other && pairs.all(|(&a, &b)| self.unify(a, b, known));
        }
        let ty = if ty.has_name() {
            self.underlying(ty)
        } else {
            ty
        };
        match (pattern, ty) {
            (GoType::Slice(a), GoType::Slice(b)) => {
                self.unify(self.lists[a].element, self.lists[b].element, known)
            }
            (GoType::Array(a), GoType::Array(b)) => {
                self.lists[a].length == self.lists[b].length
                    && self.unify(self.lists[a].element, self.lists[b].element, known)
            }
            (GoType::Pointer(a), GoType::Pointer(b)) => {
                self.unify(self.pointers[a], self.pointers[b], known)
            }
            (GoType::Map(a), GoType::Map(b)) => {
                self.unify(self.maps[a].key, self.maps[b].key, known)
                    && self.unify(self.maps[a].value, self.maps[b].value, known)
            }
            (GoType::Channel(a), GoType::Channel(b)) => {
                let (a, b) = (self.channels[a], self.channels[b]);
                (a.direction == b.direction || b.direction == Direction::Both)
                    && self.unify(a.element, b.element, known)
            }
            (GoType::Function(a), GoType::Function(b)) => {
                let (a, b) = (&self.signatures[a], &self.signatures[b]);
                let mut all = |a: &[GoType], b: &[GoType]| {
                    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| self.unify(a, b, known))
                };
                a.is_variadic == b.is_variadic
                    && all(&a.parameters, &b.parameters)
                    && all(&a.results, &b.results)
            }
            (GoType::Structure(a), GoType::Structure(b)) => {
                let (a, b) = (&self.structures[a], &self.structures[b]);
                a.len() == b.len()
                    && a.iter()
                        .zip(b)
                        .all(|(a, b)| a.name == b.name && self.unify(a.ty, b.ty, known))
            }
            (GoType::Interface(_), _) => true,
            _ => false,
        }
    }

    /// Whether a type contains one that generic code leaves open.
    pub(crate) fn is_open(&self, ty: GoType) -> bool {
        self.is_open_within(ty, &mut HashSet::new())
    }

    fn is_open_within(&self, ty: GoType, seen: &mut HashSet<GoType>) -> bool {
        if !seen.insert(ty) {
            return false;
        }
        let mut any = |types: &[GoType]| types.iter().any(|&ty| self.is_open_within(ty, seen));
        let mut signature =
            |signature: &Signature| any(&signature.parameters) || any(&signature.results);
        match ty {
            GoType::Parameter(_) => true,
            GoType::Slice(index) | GoType::Array(index) => any(&[self.lists[index].element]),
            GoType::Pointer(index) => any(&[self.pointers[index]]),
            GoType::Map(index) => any(&[self.maps[index].key, self.maps[index].value]),
            GoType::Channel(index) => any(&[self.channels[index].element]),
            GoType::Function(index) => signature(&self.signatures[index]),
            GoType::Structure(index) => {
                let fields = self.structures[index].iter();
                any(&fields.map(|field| field.ty).collect::<Vec<_>>())
            }
            GoType::Interface(index) => {
                let mut methods = self.interfaces[index].methods.iter();
                methods.any(|method| signature(&method.signature))
            }
            GoType::Named(index) | GoType::Basic(index, _) => {
                let origin = &self.definitions[index].origin;
                origin.as_ref().is_some_and(|(_, types)| any(types))
            }
            _ => false,
        }
    }

    /// What a type was created from if it is a generic one.
    pub(crate) fn origin(&self, ty: GoType) -> Option<&Origin> {
        self.definitions[ty.defined_index()?].origin.as_ref()
    }

    pub(crate) fn set_origin(&mut self, index: usize, origin: Origin) {
        self.definitions[index].origin = Some(origin);
    }

    /// Returns an interface that limits types.
    pub(crate) fn constraint_interface(&mut self, interface: Interface) -> GoType {
        GoType::Interface(position_of(&mut self.interfaces, interface))
    }

    /// Returns the methods of an interface or constraint.
    pub(crate) fn method_set(&self, ty: GoType) -> Option<&[Method]> {
        let constraint = self.constraint(ty).map(|interface| &interface.methods[..]);
        constraint.or_else(|| self.methods(ty))
    }

    /// The type `any`.
    pub(crate) fn any(&mut self) -> GoType {
        self.constraint_interface(Interface::default())
    }

    /// The type `error`.
    pub(crate) fn error(&mut self) -> GoType {
        if let Some(known) = self.error {
            return known;
        }
        let signature = Signature {
            results: vec![GoType::String],
            ..Signature::default()
        };
        let name = "Error".to_owned();
        let interface = self.constraint_interface(Interface {
            methods: vec![Method { name, signature }],
            ..Interface::default()
        });
        let index = self.define("error", true);
        self.complete(index, interface);
        *self.error.insert(GoType::Named(index))
    }

    pub(crate) fn methods(&self, ty: GoType) -> Option<&[Method]> {
        match self.underlying(ty) {
            GoType::Interface(index) => Some(&self.interfaces[index].methods),
            _ => None,
        }
    }

    /// The supertype of all objects for values in interfaces.
    pub(crate) fn any_object(&mut self) -> HeapTypeId {
        if let Some(known) = self.any {
            return known;
        }
        let any = self.opaque("interface".to_owned());
        *self.any.insert(any)
    }

    /// The object for a value of a type in an interface.
    pub(crate) fn dynamic_object(&mut self, ty: GoType) -> HeapTypeId {
        if let Some((_, known)) = self.dynamic.iter().find(|(known, _)| *known == ty) {
            return *known;
        }
        let any = self.any_object();
        let name = format!("value {}", self.dynamic.len());
        let object = self.heap_type(HeapType::opaque(&name));
        self.dynamic.push((ty, object));
        let types = self.parts(ty);
        self.set_fields(object, &name, &types, Some(any));
        object
    }

    /// All types whose values are in interfaces somewhere, with their objects.
    pub(crate) fn dynamic_types(&self) -> Vec<(GoType, HeapTypeId)> {
        self.dynamic.clone()
    }

    /// Changes whenever the program uses another kind of pointer or type in interfaces.
    pub(crate) fn variety(&self) -> usize {
        let pointers = self.pointer_objects.values();
        self.dynamic.len()
            + pointers
                .map(|pointers| pointers.targets.len())
                .sum::<usize>()
    }

    /// Adds a type that the program defines, whose meaning is not known yet.
    pub(crate) fn define(&mut self, name: &str, is_library: bool) -> usize {
        self.definitions.push(Definition {
            is_library,
            name: name.to_owned(),
            ty: None,
            origin: None,
        });
        self.definitions.len() - 1
    }

    /// Decides what a defined type is.
    pub(crate) fn complete(&mut self, index: usize, ty: GoType) {
        self.definitions[index].ty = Some(ty);
    }

    /// The type that the program defines at a position.
    pub(crate) fn defined(&self, index: usize) -> GoType {
        GoType::defined(index, self.underlying(GoType::Named(index)))
    }

    /// The type that decides on the values and operations of a type. It is a defined one only if
    /// that is not known yet or defined as itself.
    pub(crate) fn underlying(&self, ty: GoType) -> GoType {
        let mut ty = match ty {
            // Generic code can use it like that type.
            GoType::Parameter(_) => return self.core(ty).unwrap_or(ty),
            _ => ty.basic(),
        };
        for _ in 0..=self.definitions.len() {
            let GoType::Named(index) = ty else {
                return ty;
            };
            match self.definitions[index].ty {
                Some(next) => ty = next.basic(),
                None => return ty,
            }
        }
        ty
    }

    /// What a pointer refers to.
    pub(crate) fn target(&self, ty: GoType) -> Option<GoType> {
        match self.underlying(ty) {
            GoType::Pointer(index) => Some(self.pointers[index]),
            _ => None,
        }
    }

    pub(crate) fn fields(&self, ty: GoType) -> Option<&[Field]> {
        match self.underlying(ty) {
            GoType::Structure(index) => Some(&self.structures[index]),
            _ => None,
        }
    }

    pub(crate) fn signature(&self, ty: GoType) -> Option<&Signature> {
        match self.underlying(ty) {
            GoType::Function(index) => Some(&self.signatures[index]),
            _ => None,
        }
    }

    /// Whether `nil` is a value of the type.
    pub(crate) fn has_nil(&self, ty: GoType) -> bool {
        matches!(
            self.underlying(ty),
            GoType::Slice(_)
                | GoType::Pointer(_)
                | GoType::Function(_)
                | GoType::Interface(_)
                | GoType::Map(_)
                | GoType::Channel(_)
        )
    }

    /// Whether an array or structure belongs to the variable that holds it, so that assigning
    /// copies it.
    pub(crate) fn is_compound(&self, ty: GoType) -> bool {
        matches!(self.underlying(ty), GoType::Array(_) | GoType::Structure(_))
    }

    /// Checks that values of a type can exist, once all types in it are known.
    pub(crate) fn check(&mut self, ty: GoType) -> Result<(), Unusable> {
        self.count_parts(ty, &mut Vec::new())?;
        // A list of lists of the same type has no end.
        let mut element = Some(ty);
        for _ in 0..self.definitions.len() + self.lists.len() + 2 {
            element = element.and_then(|ty| self.element(ty));
        }
        if element.is_some() {
            return Err(Unusable::OnlyLists);
        }
        if self.go_size(ty) > MAXIMUM_SIZE {
            return Err(Unusable::TooLarge);
        }
        Ok(())
    }

    /// Counts the values of a type, given the types around it.
    fn count_parts(&mut self, ty: GoType, outer: &mut Vec<GoType>) -> Result<usize, Unusable> {
        if outer.contains(&ty) || matches!(self.underlying(ty), GoType::Named(_)) {
            return Err(Unusable::Recursive(ty));
        }
        let inner: Vec<GoType> = match self.underlying(ty) {
            GoType::Array(index) => vec![self.lists[index].element],
            GoType::Structure(index) => {
                let fields = &self.structures[index];
                fields.iter().map(|field| field.ty).collect()
            }
            GoType::String => return Ok(3),
            GoType::Slice(_) => return Ok(4),
            _ => return Ok(1),
        };
        if self.usable.contains(&ty) {
            // This is not exponential, since the number is limited.
            return Ok(self.parts_count(ty));
        }
        outer.push(ty);
        let mut count: usize = 0;
        for inner in inner {
            count += self.count_parts(inner, outer)?;
            if count > MAXIMUM_PARTS {
                return Err(Unusable::TooLarge);
            }
        }
        outer.pop();
        self.usable.insert(ty);
        Ok(self.parts_count(ty))
    }

    /// The number of values that a value consists of.
    pub(crate) fn parts_count(&self, ty: GoType) -> usize {
        match self.underlying(ty) {
            GoType::Structure(index) => {
                let fields = self.structures[index].iter();
                let count: usize = fields.map(|field| self.parts_count(field.ty)).sum();
                count.max(1)
            }
            GoType::String => 3,
            GoType::Slice(_) => 4,
            GoType::Nil => 0,
            _ => 1,
        }
    }

    /// The types of the fields of a structure, those of structures in it, and so on. A structure
    /// without any counts as `bool`. For other types, the type itself.
    pub(crate) fn leaves(&self, ty: GoType) -> Vec<GoType> {
        match self.fields(ty) {
            None => vec![ty],
            Some([]) => vec![GoType::Bool],
            Some(fields) => {
                let fields = fields.iter();
                fields.flat_map(|field| self.leaves(field.ty)).collect()
            }
        }
    }

    /// The type of the elements of a list or string.
    pub(crate) fn element(&self, ty: GoType) -> Option<GoType> {
        match self.underlying(ty) {
            GoType::String => Some(GoType::Uint8),
            GoType::Slice(index) | GoType::Array(index) => Some(self.lists[index].element),
            _ => None,
        }
    }

    /// The length of an array type.
    pub(crate) fn length(&self, ty: GoType) -> Option<i64> {
        match self.underlying(ty) {
            GoType::Array(index) => self.lists[index].length,
            _ => None,
        }
    }

    /// Whether a type with this position belongs to the library.
    pub(crate) fn is_from_library(&self, defined: usize) -> bool {
        self.definitions[defined].is_library
    }

    fn channel_name(&self, channel: Channel, element: String) -> String {
        let inner = match channel.element {
            GoType::Channel(index) => Some(self.channels[index].direction),
            _ => None,
        };
        match (channel.direction, inner) {
            // Otherwise, the arrow would belong to the outer one.
            (Direction::Both, Some(Direction::Receive)) => format!("chan ({element})"),
            (Direction::Both, _) => format!("chan {element}"),
            (Direction::Send, _) => format!("chan<- {element}"),
            (Direction::Receive, _) => format!("<-chan {element}"),
        }
    }

    pub(crate) fn name(&self, ty: GoType) -> String {
        let index = match ty {
            GoType::Slice(index) | GoType::Array(index) => index,
            GoType::Pointer(index) => return format!("*{}", self.name(self.pointers[index])),
            GoType::Named(index) | GoType::Basic(index, _) => {
                let definition = &self.definitions[index];
                let name = if definition.is_library {
                    definition.name.replacen('_', ".", 1)
                } else {
                    definition.name.clone()
                };
                return match &definition.origin {
                    None => name,
                    Some((_, types)) => {
                        let types: Vec<_> = types.iter().map(|&ty| self.name(ty)).collect();
                        format!("{name}[{}]", types.join(","))
                    }
                };
            }
            GoType::Map(index) => {
                let map = self.maps[index];
                return format!("map[{}]{}", self.name(map.key), self.name(map.value));
            }
            GoType::Channel(index) => {
                let channel = self.channels[index];
                return self.channel_name(channel, self.name(channel.element));
            }
            GoType::Parameter(index) => return self.parameters[index].name.clone(),
            GoType::Structure(index) => {
                let fields = self.structures[index].iter().map(|field| {
                    let ty = self.name(field.ty);
                    if field.is_embedded {
                        ty
                    } else {
                        format!("{} {ty}", field.name)
                    }
                });
                return format!("struct{{{}}}", fields.collect::<Vec<_>>().join("; "));
            }
            GoType::Function(index) => return self.signature_name(&self.signatures[index]),
            GoType::Interface(index) => {
                let methods = self.interfaces[index].methods.iter().map(|method| {
                    let signature = self.signature_name(&method.signature);
                    format!("{}{}", method.name, &signature["func".len()..])
                });
                let methods: Vec<_> = methods.collect();
                return if methods.is_empty() {
                    "any".to_owned()
                } else {
                    format!("interface{{{}}}", methods.join("; "))
                };
            }
            _ => return ty.to_string(),
        };
        let list = self.lists[index];
        let length = list.length.map(|length| length.to_string());
        format!(
            "[{}]{}",
            length.unwrap_or_default(),
            self.name(list.element)
        )
    }

    /// The name of a type when the program runs, as `%T` shows it.
    pub(crate) fn full_name(&self, ty: GoType) -> String {
        match ty {
            GoType::Slice(index) | GoType::Array(index) => {
                let list = self.lists[index];
                let length = list.length.map(|length| length.to_string());
                let element = self.full_name(list.element);
                format!("[{}]{element}", length.unwrap_or_default())
            }
            GoType::Pointer(index) => format!("*{}", self.full_name(self.pointers[index])),
            GoType::Channel(index) => {
                let channel = self.channels[index];
                self.channel_name(channel, self.full_name(channel.element))
            }
            GoType::Map(index) => {
                let map = self.maps[index];
                format!(
                    "map[{}]{}",
                    self.full_name(map.key),
                    self.full_name(map.value)
                )
            }
            GoType::Named(index) | GoType::Basic(index, _) => {
                let definition = &self.definitions[index];
                let name = if definition.is_library {
                    definition.name.replacen('_', ".", 1)
                } else {
                    format!("main.{}", definition.name)
                };
                match &definition.origin {
                    None => name,
                    Some((_, types)) => {
                        let types: Vec<_> = types.iter().map(|&ty| self.full_name(ty)).collect();
                        format!("{name}[{}]", types.join(","))
                    }
                }
            }
            GoType::Structure(index) => {
                let fields = self.structures[index].iter().map(|field| {
                    let ty = self.full_name(field.ty);
                    let tag = if field.tag.is_empty() {
                        String::new()
                    } else {
                        format!(" {:?}", String::from_utf8_lossy(&field.tag))
                    };
                    if field.is_embedded {
                        format!("{ty}{tag}")
                    } else {
                        format!("{} {ty}{tag}", field.name)
                    }
                });
                let fields: Vec<_> = fields.collect();
                if fields.is_empty() {
                    "struct {}".to_owned()
                } else {
                    format!("struct {{ {} }}", fields.join("; "))
                }
            }
            GoType::Function(index) => {
                self.signature_with(&self.signatures[index], &|ty| self.full_name(ty))
            }
            GoType::Interface(index) => {
                let methods = self.interfaces[index].methods.iter().map(|method| {
                    let signature =
                        self.signature_with(&method.signature, &|ty| self.full_name(ty));
                    format!("{}{}", method.name, &signature["func".len()..])
                });
                let methods: Vec<_> = methods.collect();
                if methods.is_empty() {
                    "interface {}".to_owned()
                } else {
                    format!("interface {{ {} }}", methods.join("; "))
                }
            }
            _ => ty.to_string(),
        }
    }

    fn signature_name(&self, signature: &Signature) -> String {
        self.signature_with(signature, &|ty| self.name(ty))
    }

    fn signature_with(&self, signature: &Signature, name: &dyn Fn(GoType) -> String) -> String {
        let names =
            |types: &[GoType]| -> Vec<String> { types.iter().map(|&ty| name(ty)).collect() };
        let mut parameters = names(&signature.parameters);
        if let (true, Some(last)) = (signature.is_variadic, parameters.last_mut()) {
            *last = format!("...{}", &last[2..]);
        }
        let parameters = parameters.join(", ");
        let results = names(&signature.results);
        match &results[..] {
            [] => format!("func({parameters})"),
            [result] => format!("func({parameters}) {result}"),
            _ => format!("func({parameters}) ({})", results.join(", ")),
        }
    }

    /// Whether `==` is defined on the values of a type.
    pub(crate) fn is_comparable(&mut self, ty: GoType) -> bool {
        match self.underlying(ty) {
            GoType::Slice(_) | GoType::Nil | GoType::Function(_) | GoType::Map(_) => false,
            GoType::Parameter(_) => match self.constraint(ty).cloned() {
                Some(Interface { set: Some(set), .. }) => {
                    set.into_iter().all(|(_, ty)| self.is_comparable(ty))
                }
                Some(constraint) => constraint.is_comparable,
                None => false,
            },
            GoType::Array(index) => self.is_comparable(self.lists[index].element),
            GoType::Structure(index) => {
                if let Some(&known) = self.comparable.get(&index) {
                    return known;
                }
                let types: Vec<_> = self.structures[index]
                    .iter()
                    .map(|field| field.ty)
                    .collect();
                let is_comparable = types.into_iter().all(|ty| self.is_comparable(ty));
                self.comparable.insert(index, is_comparable);
                is_comparable
            }
            _ => true,
        }
    }

    /// The object for a structure. Each field has the types that [`held`](Self::held) returns.
    pub(crate) fn object(&mut self, index: usize) -> HeapTypeId {
        if let Some(&known) = self.objects.get(&index) {
            return known;
        }
        let name = format!("struct {index}");
        // The fields can refer to objects of the same type.
        let object = self.heap_type(HeapType::opaque(&name));
        self.objects.insert(index, object);
        let types: Vec<_> = self.structures[index]
            .iter()
            .map(|field| field.ty)
            .collect();
        let types: Vec<Type> = types.into_iter().flat_map(|ty| self.held(ty)).collect();
        let root = self.root();
        self.set_fields(object, &name, &types, Some(root));
        object
    }

    /// Decides on the fields of an object type that was created before.
    pub(crate) fn set_fields(
        &mut self,
        object: HeapTypeId,
        name: &str,
        types: &[Type],
        supertype: Option<HeapTypeId>,
    ) {
        let names: Vec<String> = (0..types.len()).map(|index| format!("f{index}")).collect();
        let fields = names.iter().map(String::as_str).zip(types.iter().copied());
        let object_type = HeapType::object(name, fields).extends(supertype);
        self.heap_types[object.as_u32() as usize] = object_type;
    }

    /// The types of the fields in objects that hold a value: those of its parts, or a reference
    /// to another object for a structure.
    pub(crate) fn held(&mut self, ty: GoType) -> Vec<Type> {
        match self.underlying(ty) {
            GoType::Structure(index) => vec![Type::Ref(self.object(index))],
            _ => self.parts(ty),
        }
    }

    /// The position of a structure and of the first value of one of its fields in the object.
    pub(crate) fn field_start(&self, ty: GoType, field: usize) -> (usize, usize) {
        let GoType::Structure(index) = self.underlying(ty) else {
            return (0, 0);
        };
        let fields = self.structures[index][..field].iter();
        let counts = fields.map(|field| match self.underlying(field.ty) {
            GoType::Structure(_) => 1,
            _ => self.parts_count(field.ty),
        });
        (index, counts.sum())
    }

    fn pointers_to(&mut self, target: GoType) -> &mut Pointers {
        let target = self.underlying(target);
        let any = match self.pointer_objects.get(&target) {
            Some(known) => known.any,
            None => {
                let name = format!("pointer {}", self.pointer_objects.len());
                self.opaque(name)
            }
        };
        let targets = BTreeMap::new();
        let entry = self.pointer_objects.entry(target);
        entry.or_insert(Pointers { any, targets })
    }

    /// The type of references that are pointers to a type.
    pub(crate) fn pointer_type(&mut self, target: GoType) -> Type {
        Type::Ref(match self.underlying(target) {
            GoType::Structure(index) => self.object(index),
            GoType::Array(index) => self.array_of(self.lists[index].element),
            _ => self.pointers_to(target).any,
        })
    }

    /// The object for a pointer to a value that is neither a structure nor an array.
    pub(crate) fn pointer_object(&mut self, ty: GoType, target: Target) -> HeapTypeId {
        let pointers = self.pointers_to(ty);
        if let Some(&known) = pointers.targets.get(&target) {
            return known;
        }
        let any = pointers.any;
        let name = self.heap_types[any.as_u32() as usize].name.clone();
        let (name, types) = match target {
            Target::Variable => (format!("{name} variable"), self.parts(ty)),
            Target::Element => {
                let array = Type::Ref(self.array_of(ty));
                (format!("{name} element"), vec![array, Type::I64])
            }
            Target::Field(structure, field) => {
                let holder = Type::Ref(self.object(structure));
                (format!("{name} field {structure}.{field}"), vec![holder])
            }
            Target::Global(global) => (format!("{name} global {global}"), Vec::new()),
        };
        let object = self.heap_type(HeapType::opaque(&name));
        self.set_fields(object, &name, &types, Some(any));
        self.pointers_to(ty).targets.insert(target, object);
        object
    }

    pub(crate) fn field_count(&self, object: HeapTypeId) -> usize {
        match &self.heap_types[object.as_u32() as usize].kind {
            HeapTypeKind::Object(fields) => fields.len(),
            _ => 0,
        }
    }

    /// The type of a field of an object.
    pub(crate) fn field_type(&self, object: HeapTypeId, field: usize) -> Type {
        let object = &self.heap_types[object.as_u32() as usize];
        let field = FieldIndex::from_raw(u32::try_from(field).unwrap_or(u32::MAX));
        object.field(field).map_or(Type::Ptr, |field| field.ty)
    }

    /// Everything that pointers to a type refer to, with the types of the objects.
    pub(crate) fn pointer_targets(&mut self, ty: GoType) -> Vec<(Target, HeapTypeId)> {
        let targets = &self.pointers_to(ty).targets;
        targets
            .iter()
            .map(|(&target, &object)| (target, object))
            .collect()
    }

    /// The supertype of all functions with a signature.
    pub(crate) fn function_object(&mut self, index: usize) -> HeapTypeId {
        if let Some(&known) = self.functions.get(&index) {
            return known;
        }
        let object = self.opaque(format!("func {index}"));
        self.functions.insert(index, object);
        object
    }

    pub(crate) fn heap_type(&mut self, heap_type: HeapType) -> HeapTypeId {
        self.heap_types.push(heap_type);
        HeapTypeId::from_raw(u32::try_from(self.heap_types.len() - 1).unwrap_or(u32::MAX))
    }

    /// The supertype of all pointers, functions, arrays and interfaces.
    pub(crate) fn root(&mut self) -> HeapTypeId {
        if let Some(known) = self.root {
            return known;
        }
        let root = self.heap_type(HeapType::opaque("object"));
        *self.root.insert(root)
    }

    /// Creates a type directly below the root.
    fn opaque(&mut self, name: String) -> HeapTypeId {
        let root = self.root();
        self.heap_type(HeapType::opaque(name).extends([root]))
    }

    pub(crate) fn any_array(&mut self) -> HeapTypeId {
        if let Some(known) = self.any_array {
            return known;
        }
        let any = self.opaque("array".to_owned());
        *self.any_array.insert(any)
    }

    /// The array of NIR for elements of a type.
    pub(crate) fn array_of(&mut self, element: GoType) -> HeapTypeId {
        let stored = self.stored(element);
        if let Some(&known) = self.arrays.get(&stored) {
            return known;
        }
        let name = match stored {
            Type::Ref(heap_type) => {
                format!("[]{}", self.heap_types[heap_type.as_u32() as usize].name)
            }
            other => format!("[]{other}"),
        };
        let any = self.any_array();
        let array = self.heap_type(HeapType::array(name, stored).extends([any]));
        self.arrays.insert(stored, array);
        array
    }

    /// The type of the elements of arrays in NIR, given their type in Go.
    pub(crate) fn stored(&mut self, ty: GoType) -> Type {
        // Looking at the elements more than once here would take exponential time for nested types.
        match (self.underlying(ty), self.element(ty)) {
            (GoType::Array(_), Some(element)) => Type::Ref(self.array_of(element)),
            (_, Some(_)) => Type::Ref(self.box_of(ty)),
            _ => self.held(ty).first().copied().unwrap_or(Type::Ptr),
        }
    }

    /// The object for a string or slice within an array.
    pub(crate) fn box_of(&mut self, ty: GoType) -> HeapTypeId {
        let array = self.array_of(self.element(ty).unwrap_or(GoType::Uint8));
        let has_capacity = self.underlying(ty) != GoType::String;
        if let Some(&known) = self.boxes.get(&(array, has_capacity)) {
            return known;
        }
        let kind = if has_capacity { "slice" } else { "string" };
        let name = &self.heap_types[array.as_u32() as usize].name;
        let name = format!("{kind} {name}");
        let types = [Type::Ref(array), Type::I64, Type::I64, Type::I64];
        let count = if has_capacity { 4 } else { 3 };
        let fields = BOX_FIELDS.into_iter().zip(types).take(count);
        let object = self.heap_type(HeapType::object(name, fields));
        self.boxes.insert((array, has_capacity), object);
        object
    }

    /// The types of the values that a value consists of.
    pub(crate) fn parts(&mut self, ty: GoType) -> Vec<Type> {
        let ty = self.underlying(ty);
        let Some(element) = self.element(ty) else {
            return match ty {
                GoType::Nil => Vec::new(),
                GoType::Pointer(index) => vec![self.pointer_type(self.pointers[index])],
                GoType::Function(index) => vec![Type::Ref(self.function_object(index))],
                GoType::Interface(_) | GoType::Parameter(_) => {
                    vec![Type::Ref(self.any_object())]
                }
                GoType::Map(index) => match self.map_pointers.get(&index) {
                    Some(&pointer) => self.parts(pointer),
                    // Only generic code that is not compiled has others.
                    None => vec![Type::Ref(self.any_object())],
                },
                GoType::Channel(index) => match self.channel_pointers.get(&index) {
                    Some(&pointer) => self.parts(pointer),
                    None => vec![Type::Ref(self.any_object())],
                },
                GoType::Structure(_) => {
                    let leaves = self.leaves(ty).into_iter();
                    leaves.flat_map(|leaf| self.parts(leaf)).collect()
                }
                _ => vec![ty.nir()],
            };
        };
        let array = Type::Ref(self.array_of(element));
        match ty {
            GoType::Array(_) => vec![array],
            GoType::String => vec![array, Type::I64, Type::I64],
            _ => vec![array, Type::I64, Type::I64, Type::I64],
        }
    }

    /// The number of bytes of an element in an array of NIR.
    pub(crate) fn stored_size(&mut self, ty: GoType) -> i64 {
        match self.stored(ty) {
            Type::Bool => 1,
            stored => stored.number_size().map_or(8, |size| size as i64),
        }
    }

    /// The number of bytes that a value has in Go, on which the capacity of slices depends.
    pub(crate) fn go_size(&mut self, ty: GoType) -> i64 {
        match self.underlying(ty) {
            GoType::Pointer(_)
            | GoType::Function(_)
            | GoType::Named(_)
            | GoType::Map(_)
            | GoType::Channel(_)
            | GoType::Parameter(_) => 8,
            GoType::Structure(index) => self.layout(index).0,
            GoType::String | GoType::Interface(_) => 16,
            GoType::Slice(_) => 24,
            GoType::Array(index) => {
                let list = self.lists[index];
                let size = self.go_size(list.element);
                size.saturating_mul(list.length.unwrap_or(0))
            }
            GoType::Bool => 1,
            _ => ty.nir().number_size().map_or(0, |size| size as i64),
        }
    }

    /// The size and alignment of a structure in Go.
    fn layout(&mut self, index: usize) -> (i64, i64) {
        if let Some(&known) = self.sizes.get(&index) {
            return known;
        }
        let types: Vec<_> = self.structures[index]
            .iter()
            .map(|field| field.ty)
            .collect();
        let (mut end, mut greatest, mut last) = (0_i64, 1, 1);
        let round_up =
            |size: i64, alignment: i64| size.saturating_add(alignment - 1) / alignment * alignment;
        for ty in types {
            let alignment = self.alignment(ty);
            greatest = greatest.max(alignment);
            last = self.go_size(ty);
            end = round_up(end, alignment).saturating_add(last);
        }
        // A pointer to the last field must not refer to what follows the structure.
        if last == 0 && end > 0 {
            end += 1;
        }
        let layout = (round_up(end, greatest), greatest);
        self.sizes.insert(index, layout);
        layout
    }

    fn alignment(&mut self, ty: GoType) -> i64 {
        match self.underlying(ty) {
            GoType::Array(index) => self.alignment(self.lists[index].element),
            GoType::Structure(index) => self.layout(index).1,
            _ => self.go_size(ty).clamp(1, 8),
        }
    }

    /// Whether a value contains pointers in Go.
    pub(crate) fn has_pointers(&self, ty: GoType) -> bool {
        // There are never more leaves than the limit, however deeply structures nest.
        self.leaves(ty)
            .into_iter()
            .any(|leaf| match self.underlying(leaf) {
                GoType::String
                | GoType::Interface(_)
                | GoType::Map(_)
                | GoType::Channel(_)
                | GoType::Slice(_)
                | GoType::Pointer(_)
                | GoType::Function(_) => true,
                GoType::Array(index) => {
                    let list = self.lists[index];
                    list.length != Some(0) && self.has_pointers(list.element)
                }
                _ => false,
            })
    }
}

/// Returns the position of a value in a list, and adds it if it is new.
fn position_of<T: PartialEq>(list: &mut Vec<T>, value: T) -> usize {
    let known = list.iter().position(|known| *known == value);
    known.unwrap_or_else(|| {
        list.push(value);
        list.len() - 1
    })
}

/// The value of a constant.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Value {
    Bool(bool),
    Number(Number),
    /// The bytes of a string, which need not be valid UTF-8.
    Text(Vec<u8>),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
            Self::Text(value) => write!(f, "{:?}", String::from_utf8_lossy(value)),
        }
    }
}
