//! Reads class files, as chapter 4 of the Java Virtual Machine Specification describes them.
//!
//! Nothing in them is trusted: whatever is missing or does not fit is an error.

use std::sync::Arc;

use crate::error::{JavaError, Position};

/// The version of class files for Java 21.
const NEWEST_VERSION: u16 = 65;

pub(super) const ACC_PUBLIC: u16 = 0x0001;
pub(super) const ACC_PRIVATE: u16 = 0x0002;
pub(super) const ACC_PROTECTED: u16 = 0x0004;
pub(super) const ACC_STATIC: u16 = 0x0008;
pub(super) const ACC_FINAL: u16 = 0x0010;
pub(super) const ACC_SYNCHRONIZED: u16 = 0x0020;
pub(super) const ACC_BRIDGE: u16 = 0x0040;
pub(super) const ACC_NATIVE: u16 = 0x0100;
pub(super) const ACC_INTERFACE: u16 = 0x0200;
pub(super) const ACC_ABSTRACT: u16 = 0x0400;

/// Why a class file cannot be used.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Damaged(&'static str),
    Unsupported(String),
}

impl Problem {
    pub(super) fn at(self, position: Position) -> JavaError {
        let result: Result<(), _> = match self {
            Self::Damaged(what) => position.semantic(format!("the class file is damaged: {what}")),
            Self::Unsupported(feature) => position.unsupported(feature),
        };
        result.expect_err("both create an error")
    }
}

type Result<T, E = Problem> = std::result::Result<T, E>;

/// An entry of the constant pool.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Constant {
    /// The first entry, and those after numbers of 64 bits, do not exist.
    Missing,
    Text(Vec<u16>),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    /// The position of the name.
    Class(u16),
    /// The position of the text.
    String(u16),
    /// A field or method: the positions of its class, and of its name and type.
    Member(u16, u16),
    /// The positions of a name and a descriptor.
    NameAndType(u16, u16),
    /// Only meaningful for features that are not supported.
    Other,
}

/// The constant pool.
#[derive(Debug, Default)]
pub(super) struct Constants(Vec<Constant>);

/// A field or method that code refers to.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Member {
    /// The name of the class, with `/` between packages.
    pub(super) class: String,
    pub(super) name: String,
    pub(super) descriptor: String,
}

impl Constants {
    pub(super) fn get(&self, index: u16) -> Result<&Constant> {
        match self.0.get(usize::from(index)) {
            None | Some(Constant::Missing) => Err(Problem::Damaged("a constant is missing")),
            Some(constant) => Ok(constant),
        }
    }

    /// The constants themselves, for finding out what a class mentions.
    pub(super) fn iter(&self) -> impl Iterator<Item = &Constant> {
        self.0.iter()
    }

    pub(super) fn units(&self, index: u16) -> Result<&[u16]> {
        match self.get(index)? {
            Constant::Text(units) => Ok(units),
            _ => Err(WRONG_KIND),
        }
    }

    /// A name or descriptor.
    pub(super) fn text(&self, index: u16) -> Result<String> {
        String::from_utf16(self.units(index)?)
            .map_err(|_| Problem::Damaged("a name is not valid text"))
    }

    pub(super) fn class(&self, index: u16) -> Result<String> {
        match self.get(index)? {
            Constant::Class(name) => self.text(*name),
            _ => Err(WRONG_KIND),
        }
    }

    pub(super) fn member(&self, index: u16) -> Result<Member> {
        let Constant::Member(class, name_and_type) = *self.get(index)? else {
            return Err(WRONG_KIND);
        };
        let Constant::NameAndType(name, descriptor) = *self.get(name_and_type)? else {
            return Err(WRONG_KIND);
        };
        Ok(Member {
            class: self.class(class)?,
            name: self.text(name)?,
            descriptor: self.text(descriptor)?,
        })
    }
}

const WRONG_KIND: Problem = Problem::Damaged("a constant is of the wrong kind");

#[derive(Debug)]
pub(super) struct Field {
    pub(super) flags: u16,
    pub(super) name: String,
    pub(super) descriptor: String,
    /// The position of the initial value among the constants.
    pub(super) value: Option<u16>,
}

#[derive(Debug)]
pub(super) struct Method {
    pub(super) flags: u16,
    pub(super) name: String,
    pub(super) descriptor: String,
    pub(super) code: Option<Code>,
}

/// What happens with exceptions in a part of a method. The numbers are positions in its code.
#[derive(Debug)]
pub(super) struct Handler {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) target: usize,
    /// The position of the class of exceptions among the constants, or 0 for any.
    pub(super) class: u16,
}

/// The instructions of a method.
#[derive(Debug)]
pub(crate) struct Code {
    pub(super) constants: Arc<Constants>,
    pub(super) maximum_stack: usize,
    pub(super) maximum_locals: usize,
    pub(super) bytes: Vec<u8>,
    /// The positions of instructions with the lines that begin there, in order.
    pub(super) lines: Vec<(usize, u32)>,
    /// The places that handle exceptions, in the order in which they are tried.
    pub(super) handlers: Vec<Handler>,
    /// Whether this initializes a class.
    pub(super) is_initializer: bool,
    /// Whether this initializes an object.
    pub(super) is_constructor: bool,
    /// Whether the method holds a lock while it runs.
    pub(super) is_synchronized: bool,
}

impl Code {
    /// The line that an instruction belongs to, or 0 if it is not known.
    pub(super) fn line(&self, offset: usize) -> u32 {
        let next = self.lines.partition_point(|&(start, _)| start <= offset);
        next.checked_sub(1).map_or(0, |index| self.lines[index].1)
    }
}

#[derive(Debug)]
pub(super) struct ClassFile {
    pub(super) flags: u16,
    /// With `/` between packages, as all names of classes here.
    pub(super) name: String,
    /// Only `Object` has none.
    pub(super) superclass: Option<String>,
    pub(super) interfaces: Vec<String>,
    pub(super) fields: Vec<Field>,
    pub(super) methods: Vec<Method>,
    pub(super) source_file: Option<String>,
    pub(super) constants: Arc<Constants>,
}

/// Reads numbers, which begin with their highest byte.
pub(super) struct Bytes<'a> {
    bytes: &'a [u8],
    pub(super) offset: usize,
}

impl<'a> Bytes<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    pub(super) const fn is_at_end(&self) -> bool {
        self.offset >= self.bytes.len()
    }

    pub(super) const fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    pub(super) fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self.offset.checked_add(count);
        let bytes = end.and_then(|end| self.bytes.get(self.offset..end));
        self.offset = self.offset.saturating_add(count);
        bytes.ok_or(Problem::Damaged("it ends too early"))
    }

    fn array<const COUNT: usize>(&mut self) -> Result<[u8; COUNT]> {
        let mut array = [0; COUNT];
        array.copy_from_slice(self.take(COUNT)?);
        Ok(array)
    }

    pub(super) fn u8(&mut self) -> Result<u8> {
        self.array::<1>().map(|[byte]| byte)
    }

    pub(super) fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_be_bytes)
    }

    pub(super) fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_be_bytes)
    }

    pub(super) fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_be_bytes)
    }

    fn i64(&mut self) -> Result<i64> {
        self.array().map(i64::from_be_bytes)
    }

    /// Reads a length and as many bytes.
    fn block(&mut self) -> Result<&'a [u8]> {
        let length = self.u32()?;
        self.take(usize::try_from(length).unwrap_or(usize::MAX))
    }
}

/// Decodes text in the variant of UTF-8 that class files have: each UTF-16 unit is encoded on its
/// own, and zero takes two bytes.
fn decode(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut units = Vec::with_capacity(bytes.len());
    let mut bytes = bytes.iter().map(|&byte| u16::from(byte));
    while let Some(first) = bytes.next() {
        let mut next = || {
            let byte = bytes.next()?;
            (byte & 0xc0 == 0x80).then_some(byte & 0x3f)
        };
        units.push(match first {
            0x01..=0x7f => first,
            0xc0..=0xdf => (first & 0x1f) << 6 | next()?,
            0xe0..=0xef => (first & 0x0f) << 12 | next()? << 6 | next()?,
            _ => return None,
        });
    }
    Some(units)
}

fn constants(bytes: &mut Bytes<'_>) -> Result<Constants> {
    let count = usize::from(bytes.u16()?);
    let mut constants = vec![Constant::Missing];
    while constants.len() < count {
        let tag = bytes.u8()?;
        let constant = match tag {
            1 => {
                let length = usize::from(bytes.u16()?);
                let text = decode(bytes.take(length)?);
                Constant::Text(text.ok_or(Problem::Damaged("a constant is not valid text"))?)
            }
            3 => Constant::Integer(bytes.i32()?),
            4 => Constant::Float(f32::from_bits(bytes.u32()?)),
            5 => Constant::Long(bytes.i64()?),
            6 => Constant::Double(f64::from_bits(bytes.i64()?.cast_unsigned())),
            7 => Constant::Class(bytes.u16()?),
            8 => Constant::String(bytes.u16()?),
            9..=11 => Constant::Member(bytes.u16()?, bytes.u16()?),
            12 => Constant::NameAndType(bytes.u16()?, bytes.u16()?),
            // Method handles and types, dynamic constants and calls, modules and packages.
            15 => {
                bytes.take(3)?;
                Constant::Other
            }
            16 | 19 | 20 => {
                bytes.take(2)?;
                Constant::Other
            }
            17 | 18 => {
                bytes.take(4)?;
                Constant::Other
            }
            _ => return Err(Problem::Damaged("a constant is of an unknown kind")),
        };
        constants.push(constant);
        if matches!(tag, 5 | 6) {
            constants.push(Constant::Missing);
        }
    }
    Ok(Constants(constants))
}

/// Reads attributes and calls `visit` with the name and contents of each.
fn attributes<'a>(
    bytes: &mut Bytes<'a>,
    constants: &Constants,
    mut visit: impl FnMut(&str, &mut Bytes<'a>) -> Result<()>,
) -> Result<()> {
    for _ in 0..bytes.u16()? {
        let name = constants.text(bytes.u16()?)?;
        visit(&name, &mut Bytes::new(bytes.block()?))?;
    }
    Ok(())
}

fn code(bytes: &mut Bytes<'_>, constants: &Arc<Constants>, name: &str) -> Result<Code> {
    let maximum_stack = usize::from(bytes.u16()?);
    let maximum_locals = usize::from(bytes.u16()?);
    let instructions = bytes.block()?.to_vec();
    if instructions.is_empty() || instructions.len() > usize::from(u16::MAX) {
        return Err(Problem::Damaged("the code of a method has an invalid size"));
    }
    let mut handlers = Vec::new();
    for _ in 0..bytes.u16()? {
        handlers.push(Handler {
            start: bytes.u16()?.into(),
            end: bytes.u16()?.into(),
            target: bytes.u16()?.into(),
            class: bytes.u16()?,
        });
    }
    let mut lines = Vec::new();
    attributes(bytes, constants, |name, bytes| {
        if name == "LineNumberTable" {
            for _ in 0..bytes.u16()? {
                lines.push((usize::from(bytes.u16()?), u32::from(bytes.u16()?)));
            }
        }
        Ok(())
    })?;
    lines.sort_by_key(|&(start, _)| start);
    Ok(Code {
        constants: Arc::clone(constants),
        maximum_stack,
        maximum_locals,
        bytes: instructions,
        lines,
        handlers,
        is_initializer: name == "<clinit>",
        is_constructor: name == "<init>",
        is_synchronized: false,
    })
}

impl ClassFile {
    pub(super) fn read(bytes: &[u8]) -> Result<Self> {
        let bytes = &mut Bytes::new(bytes);
        if bytes.u32() != Ok(0xcafe_babe) {
            return Err(Problem::Damaged("it does not begin like one"));
        }
        let minor = bytes.u16()?;
        let version = bytes.u16()?;
        if version > NEWEST_VERSION {
            let java = version - 44;
            return Err(Problem::Unsupported(format!("class files for Java {java}")));
        }
        if minor == u16::MAX {
            return Err(Problem::Unsupported(
                "class files with preview features".to_owned(),
            ));
        }
        let constants = Arc::new(constants(bytes)?);
        let flags = bytes.u16()?;
        let name = constants.class(bytes.u16()?)?;
        let superclass = match bytes.u16()? {
            0 => None,
            index => Some(constants.class(index)?),
        };
        let interfaces: Result<Vec<_>> = (0..bytes.u16()?)
            .map(|_| constants.class(bytes.u16()?))
            .collect();
        let interfaces = interfaces?;

        let mut fields = Vec::new();
        for _ in 0..bytes.u16()? {
            let flags = bytes.u16()?;
            let name = constants.text(bytes.u16()?)?;
            let descriptor = constants.text(bytes.u16()?)?;
            let mut value = None;
            attributes(bytes, &constants, |name, bytes| {
                if name == "ConstantValue" {
                    value = Some(bytes.u16()?);
                }
                Ok(())
            })?;
            fields.push(Field {
                flags,
                name,
                descriptor,
                value,
            });
        }
        let mut methods = Vec::new();
        for _ in 0..bytes.u16()? {
            let flags = bytes.u16()?;
            let name = constants.text(bytes.u16()?)?;
            let descriptor = constants.text(bytes.u16()?)?;
            let method = &name;
            let mut found = None;
            attributes(bytes, &constants, |name, bytes| {
                if name == "Code" {
                    found = Some(code(bytes, &constants, method)?);
                }
                Ok(())
            })?;
            if found.is_some() == (flags & (ACC_ABSTRACT | ACC_NATIVE) != 0) {
                return Err(Problem::Damaged(
                    "a method has no code, or should have none",
                ));
            }
            methods.push(Method {
                flags,
                name,
                descriptor,
                code: found,
            });
        }
        let mut source_file = None;
        attributes(bytes, &constants, |name, bytes| {
            if name == "SourceFile" {
                source_file = Some(constants.text(bytes.u16()?)?);
            }
            Ok(())
        })?;
        Ok(Self {
            flags,
            name,
            superclass,
            interfaces,
            fields,
            methods,
            source_file,
            constants,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_decoded_unit_by_unit() {
        assert_eq!(decode(b"a\xc0\x80"), Some(vec![0x61, 0]));
        // A character outside of the first plane takes two units.
        let smile = decode(b"\xed\xa0\xbd\xed\xb8\x80");
        assert_eq!(smile, Some(vec![0xd83d, 0xde00]));
        for damaged in [
            &b"\0"[..],
            b"\x80",
            b"\xc3",
            b"\xc3a",
            b"\xe2\x82",
            b"\xf0\x9f\x98\x80",
        ] {
            assert_eq!(decode(damaged), None, "{damaged:?}");
        }
    }

    #[test]
    fn unknown_formats_are_rejected() {
        let read = |bytes: &[u8]| ClassFile::read(bytes).unwrap_err();
        assert_eq!(read(b""), Problem::Damaged("it does not begin like one"));
        assert_eq!(
            read(b"\xca\xfe\xba\xbe\0\0\0\x46"),
            Problem::Unsupported("class files for Java 26".to_owned())
        );
        assert_eq!(
            read(b"\xca\xfe\xba\xbe\0\0\0\x41\0\x02\x63"),
            Problem::Damaged("a constant is of an unknown kind")
        );
    }
}
