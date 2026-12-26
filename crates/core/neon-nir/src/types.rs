//! NIR value types and managed heap types.

use std::fmt;

use crate::{FieldIndex, HeapTypeId};

/// The type of an SSA value.
///
/// Integers carry no signedness; operations that depend on it say so, as in
/// [`BinaryOp::SDiv`](crate::BinaryOp::SDiv).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    /// A truth value.
    Bool,
    /// An 8-bit integer.
    I8,
    /// A 16-bit integer.
    I16,
    /// A 32-bit integer.
    I32,
    /// A 64-bit integer.
    I64,
    /// An IEEE 754 binary32 number.
    F32,
    /// An IEEE 754 binary64 number.
    F64,
    /// An unmanaged native address, invisible to the garbage collector.
    Ptr,
    /// A nullable garbage-collected reference to the given heap type.
    ///
    /// References are never interchangeable with [`Type::Ptr`].
    Ref(HeapTypeId),
}

impl Type {
    /// Returns whether this is an integer type. [`Type::Bool`] is not one.
    #[must_use]
    pub const fn is_integer(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32 | Self::I64)
    }

    /// Returns the width of an integer type, or `None` for other types.
    #[must_use]
    pub const fn integer_bits(self) -> Option<u32> {
        match self {
            Self::I8 => Some(8),
            Self::I16 => Some(16),
            Self::I32 => Some(32),
            Self::I64 => Some(64),
            _ => None,
        }
    }

    /// Returns the size of a number in bytes, or `None` for other types.
    #[must_use]
    pub const fn number_size(self) -> Option<usize> {
        match self {
            Self::I8 => Some(1),
            Self::I16 => Some(2),
            Self::I32 | Self::F32 => Some(4),
            Self::I64 | Self::F64 => Some(8),
            Self::Bool | Self::Ptr | Self::Ref(_) => None,
        }
    }

    /// Returns whether this is a floating-point type.
    #[must_use]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    /// Returns whether values of this type must be tracked by the collector.
    #[must_use]
    pub const fn is_managed(self) -> bool {
        matches!(self, Self::Ref(_))
    }
}

/// Formats the type without module context, so heap types appear by index.
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Bool => "bool",
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Ptr => "ptr",
            Self::Ref(heap_type) => return write!(f, "ref {heap_type}"),
        };
        f.write_str(name)
    }
}

/// A named type whose instances live on the managed heap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeapType {
    /// The name, unique among the module's heap types.
    pub name: String,
    /// The shape of the type's instances.
    pub kind: HeapTypeKind,
    /// The types whose operations also apply to instances of this one, without those
    /// that follow from them. If one is an object type, the fields of this type start
    /// with all of its fields.
    pub supertypes: Vec<HeapTypeId>,
}

/// The shape of a managed heap type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeapTypeKind {
    /// An object with a fixed list of fields.
    Object(Vec<Field>),
    /// A variable-length array of the given element type.
    Array(Type),
    /// A type whose layout is unknown to this module.
    Opaque,
}

/// A field of an object type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The name, unique within the object type.
    pub name: String,
    /// The type of the stored value.
    pub ty: Type,
}

impl HeapType {
    /// Creates an object type from `(name, type)` pairs.
    pub fn object<'a>(
        name: impl Into<String>,
        fields: impl IntoIterator<Item = (&'a str, Type)>,
    ) -> Self {
        let fields = fields
            .into_iter()
            .map(|(name, ty)| Field {
                name: name.to_owned(),
                ty,
            })
            .collect();
        Self {
            name: name.into(),
            kind: HeapTypeKind::Object(fields),
            supertypes: Vec::new(),
        }
    }

    /// Creates an array type.
    pub fn array(name: impl Into<String>, element: Type) -> Self {
        Self {
            name: name.into(),
            kind: HeapTypeKind::Array(element),
            supertypes: Vec::new(),
        }
    }

    /// Creates an opaque type.
    pub fn opaque(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: HeapTypeKind::Opaque,
            supertypes: Vec::new(),
        }
    }

    /// Declares supertypes.
    #[must_use]
    pub fn extends(mut self, supertypes: impl IntoIterator<Item = HeapTypeId>) -> Self {
        self.supertypes.extend(supertypes);
        self
    }

    /// Returns a field, or `None` if this is not an object or has no such field.
    #[must_use]
    pub fn field(&self, index: FieldIndex) -> Option<&Field> {
        match &self.kind {
            HeapTypeKind::Object(fields) => fields.get(index.index()),
            HeapTypeKind::Array(_) | HeapTypeKind::Opaque => None,
        }
    }
}
