//! Types and constant values.

use std::collections::HashMap;
use std::fmt;

use neon_nir::{Constant, ConvertOp, HeapType, HeapTypeId, Type};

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

    pub(crate) fn is_untyped(self) -> bool {
        matches!(
            self,
            Self::UntypedInt | Self::UntypedRune | Self::UntypedFloat
        )
    }

    pub(crate) fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::Float64 | Self::UntypedFloat)
    }

    pub(crate) fn is_integer(self) -> bool {
        self.is_numeric() && !self.is_float()
    }

    pub(crate) fn is_numeric(self) -> bool {
        !matches!(
            self,
            Self::Bool | Self::String | Self::Nil | Self::Slice(_) | Self::Array(_)
        )
    }

    /// Whether NIR has one type for the values. All others are taken apart.
    pub(crate) fn is_scalar(self) -> bool {
        self.is_numeric() || self == Self::Bool
    }

    pub(crate) fn is_unsigned(self) -> bool {
        matches!(
            self,
            Self::Uint | Self::Uint8 | Self::Uint16 | Self::Uint32 | Self::Uint64 | Self::Uintptr
        )
    }

    /// The type that a variable gets from a value of this type.
    pub(crate) fn default(self) -> Self {
        match self {
            Self::UntypedInt => Self::Int,
            Self::UntypedRune => Self::Int32,
            Self::UntypedFloat => Self::Float64,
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
        match self {
            Self::Bool => Type::Bool,
            // These are not scalar; see `Types::parts`.
            Self::String | Self::Nil | Self::Slice(_) | Self::Array(_) => Type::Ptr,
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
        }
    }

    /// The number of bits of an integer type, or 0.
    pub(crate) fn bits(self) -> u32 {
        self.nir().integer_bits().unwrap_or(0)
    }

    /// Converts a number to the nearest value of a numeric type, which must be exact for
    /// integers.
    pub(crate) fn represent(self, number: &Number) -> Result<Number, Unrepresentable> {
        let nearest = match self {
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
///   or null for the zero value. Arrays in arrays are created when they are first needed.
#[derive(Debug, Default)]
pub(crate) struct Types {
    lists: Vec<List>,
    pub(crate) heap_types: Vec<HeapType>,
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

    /// The type of the elements of a list or string.
    pub(crate) fn element(&self, ty: GoType) -> Option<GoType> {
        match ty {
            GoType::String => Some(GoType::Uint8),
            GoType::Slice(index) | GoType::Array(index) => Some(self.lists[index].element),
            _ => None,
        }
    }

    /// The length of an array type.
    pub(crate) fn length(&self, ty: GoType) -> Option<i64> {
        match ty {
            GoType::Array(index) => self.lists[index].length,
            _ => None,
        }
    }

    pub(crate) fn name(&self, ty: GoType) -> String {
        let (GoType::Slice(index) | GoType::Array(index)) = ty else {
            return ty.to_string();
        };
        let list = self.lists[index];
        let length = list.length.map(|length| length.to_string());
        format!(
            "[{}]{}",
            length.unwrap_or_default(),
            self.name(list.element)
        )
    }

    /// Whether `==` is defined on the values of a type.
    pub(crate) fn is_comparable(&self, ty: GoType) -> bool {
        match ty {
            GoType::Slice(_) | GoType::Nil => false,
            GoType::Array(index) => self.is_comparable(self.lists[index].element),
            _ => true,
        }
    }

    fn heap_type(&mut self, heap_type: HeapType) -> HeapTypeId {
        self.heap_types.push(heap_type);
        HeapTypeId::from_raw(u32::try_from(self.heap_types.len() - 1).unwrap_or(u32::MAX))
    }

    pub(crate) fn any_array(&mut self) -> HeapTypeId {
        if let Some(known) = self.any_array {
            return known;
        }
        let any = self.heap_type(HeapType::opaque("array"));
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
        match (ty, self.element(ty)) {
            (_, None) => ty.nir(),
            (GoType::Array(_), Some(element)) => Type::Ref(self.array_of(element)),
            _ => Type::Ref(self.box_of(ty)),
        }
    }

    /// The object for a string or slice within an array.
    pub(crate) fn box_of(&mut self, ty: GoType) -> HeapTypeId {
        let array = self.array_of(self.element(ty).unwrap_or(GoType::Uint8));
        let has_capacity = ty != GoType::String;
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
        let Some(element) = self.element(ty) else {
            return if ty == GoType::Nil {
                Vec::new()
            } else {
                vec![ty.nir()]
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
    pub(crate) fn go_size(&self, ty: GoType) -> i64 {
        match ty {
            GoType::String => 16,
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

    /// Whether a value contains pointers in Go.
    pub(crate) fn has_pointers(&self, ty: GoType) -> bool {
        match ty {
            GoType::String | GoType::Slice(_) => true,
            GoType::Array(index) => {
                let list = self.lists[index];
                list.length != Some(0) && self.has_pointers(list.element)
            }
            _ => false,
        }
    }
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
