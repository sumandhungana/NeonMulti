//! The NIR verifier.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

use crate::cfg::Dominators;
use crate::{
    BlockId, DataId, FieldIndex, Function, FunctionId, FunctionKind, GlobalId, HeapType,
    HeapTypeId, HeapTypeKind, Instruction, InstructionKind, JumpTarget, Module, NirVersion,
    SourceFileId, SourceLocation, Terminator, TerminatorKind, Type, ValueId,
};

/// A violated NIR rule.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum VerifyErrorKind {
    /// The module uses an NIR version this crate does not understand.
    UnsupportedVersion(NirVersion),
    /// A module, function, heap type or field has an empty name.
    EmptyName,
    /// Two functions have the same name.
    DuplicateFunctionName(String),
    /// Two heap types have the same name.
    DuplicateHeapTypeName(String),
    /// Two pieces of constant data have the same name.
    DuplicateDataName(String),
    /// Two global variables have the same name.
    DuplicateGlobalName(String),
    /// A supertype leads back to the type itself, or has fields that the type does not
    /// start with.
    InvalidSupertype(HeapTypeId),
    /// Two fields of an object type have the same name.
    DuplicateFieldName(String),
    /// A function marked as defined has no blocks.
    MissingBody,
    /// An external or runtime function has blocks.
    UnexpectedBody,
    /// The entry block has parameters, which nothing could supply.
    EntryBlockHasParameters,
    /// A terminator targets the entry block.
    JumpToEntryBlock,
    /// A block has no terminator.
    MissingTerminator,
    /// A value identifier is not in the function's table.
    UnknownValue(ValueId),
    /// A block identifier is not in the function's table.
    UnknownBlock(BlockId),
    /// A function identifier is not in the module's table.
    UnknownFunction(FunctionId),
    /// A heap type identifier is not in the module's table.
    UnknownHeapType(HeapTypeId),
    /// A data identifier is not in the module's table.
    UnknownData(DataId),
    /// A global identifier is not in the module's table.
    UnknownGlobal(GlobalId),
    /// A source file identifier is not in the module's metadata.
    UnknownSourceFile(SourceFileId),
    /// An object type has no field at this position.
    UnknownField {
        /// The object type.
        heap_type: HeapTypeId,
        /// The missing field.
        field: FieldIndex,
    },
    /// A value is defined more than once.
    MultipleDefinitions(ValueId),
    /// A value is used but nothing defines it.
    UndefinedValue(ValueId),
    /// A value is used where its definition may not have executed.
    UseNotDominated(ValueId),
    /// A value does not have the one type its context requires.
    TypeMismatch {
        /// The offending value.
        value: ValueId,
        /// The required type.
        expected: Type,
        /// The actual type.
        found: Type,
    },
    /// An operation does not support the type of an operand.
    InvalidOperandType {
        /// The offending value.
        value: ValueId,
        /// The actual type.
        found: Type,
    },
    /// A conversion does not apply between two types.
    InvalidConversion {
        /// The type of the operand.
        from: Type,
        /// The requested type.
        to: Type,
    },
    /// An instruction's result is missing, superfluous or of the wrong type.
    ResultMismatch {
        /// What the operation produces.
        expected: Option<Type>,
        /// What the instruction declares.
        found: Option<Type>,
    },
    /// A return does or does not carry a value, contrary to the signature.
    ReturnMismatch {
        /// The function's result type.
        expected: Option<Type>,
    },
    /// A call or jump passes the wrong number of arguments.
    ArgumentCountMismatch {
        /// The number of parameters.
        expected: usize,
        /// The number of arguments.
        found: usize,
    },
    /// An object operation is applied to a type that is not an object type.
    NotAnObjectType(HeapTypeId),
    /// An array operation is applied to a type that is not an array type.
    NotAnArrayType(HeapTypeId),
    /// Constant data does not consist of whole elements of an array type.
    InvalidArrayData(DataId),
    /// A runtime function is called with an ordinary call, or vice versa.
    WrongCallKind(FunctionId),
    /// A managed reference would be placed in native memory, where the garbage
    /// collector cannot find it.
    ManagedReferenceInNativeMemory(HeapTypeId),
}

/// Formats an optional type the way signatures do.
struct TypeOrVoid(Option<Type>);

impl fmt::Display for TypeOrVoid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(ty) => ty.fmt(f),
            None => f.write_str("void"),
        }
    }
}

impl fmt::Display for VerifyErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => write!(
                f,
                "unsupported NIR version {version}; this verifier supports {}",
                NirVersion::CURRENT
            ),
            Self::EmptyName => f.write_str("name is empty"),
            Self::DuplicateFunctionName(name) => write!(f, "duplicate function name `{name}`"),
            Self::DuplicateHeapTypeName(name) => write!(f, "duplicate heap type name `{name}`"),
            Self::DuplicateDataName(name) => write!(f, "duplicate data name `{name}`"),
            Self::DuplicateGlobalName(name) => write!(f, "duplicate global name `{name}`"),
            Self::InvalidSupertype(heap_type) => {
                write!(
                    f,
                    "heap type {heap_type} cannot be a supertype of this type"
                )
            }
            Self::DuplicateFieldName(name) => write!(f, "duplicate field name `{name}`"),
            Self::MissingBody => f.write_str("defined function has no blocks"),
            Self::UnexpectedBody => f.write_str("declared function has blocks"),
            Self::EntryBlockHasParameters => f.write_str("entry block has parameters"),
            Self::JumpToEntryBlock => f.write_str("jump to the entry block"),
            Self::MissingTerminator => f.write_str("block has no terminator"),
            Self::UnknownValue(value) => write!(f, "unknown value {value}"),
            Self::UnknownBlock(block) => write!(f, "unknown block {block}"),
            Self::UnknownFunction(function) => write!(f, "unknown function {function}"),
            Self::UnknownHeapType(heap_type) => write!(f, "unknown heap type {heap_type}"),
            Self::UnknownData(data) => write!(f, "unknown data {data}"),
            Self::UnknownGlobal(global) => write!(f, "unknown global {global}"),
            Self::UnknownSourceFile(file) => write!(f, "unknown source file {file}"),
            Self::UnknownField { heap_type, field } => {
                write!(f, "heap type {heap_type} has no field {field}")
            }
            Self::MultipleDefinitions(value) => write!(f, "value {value} is defined twice"),
            Self::UndefinedValue(value) => write!(f, "value {value} is never defined"),
            Self::UseNotDominated(value) => {
                write!(f, "value {value} is used where it may not be defined")
            }
            Self::TypeMismatch {
                value,
                expected,
                found,
            } => write!(f, "value {value} has type {found}, expected {expected}"),
            Self::InvalidOperandType { value, found } => {
                write!(f, "operation does not support {value} of type {found}")
            }
            Self::InvalidConversion { from, to } => {
                write!(f, "conversion does not apply from {from} to {to}")
            }
            Self::ResultMismatch { expected, found } => write!(
                f,
                "instruction produces {}, but its result is declared as {}",
                TypeOrVoid(*expected),
                TypeOrVoid(*found)
            ),
            Self::ReturnMismatch { expected } => {
                write!(f, "function must return {}", TypeOrVoid(*expected))
            }
            Self::ArgumentCountMismatch { expected, found } => {
                write!(f, "expected {expected} arguments, found {found}")
            }
            Self::NotAnObjectType(heap_type) => {
                write!(f, "heap type {heap_type} is not an object type")
            }
            Self::NotAnArrayType(heap_type) => {
                write!(f, "heap type {heap_type} is not an array type")
            }
            Self::InvalidArrayData(data) => {
                write!(f, "data {data} cannot be the elements of this array type")
            }
            Self::WrongCallKind(function) => write!(
                f,
                "function {function} is called with the wrong kind of call for its declaration"
            ),
            Self::ManagedReferenceInNativeMemory(heap_type) => write!(
                f,
                "managed reference to {heap_type} cannot be placed in native memory"
            ),
        }
    }
}

/// A violated NIR rule and where it was found.
///
/// Messages show values and blocks by index, because debug names are optional
/// and need not be unique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyError {
    /// The violated rule.
    pub kind: VerifyErrorKind,
    /// The name of the function concerned, or `None` for module-level errors.
    pub function: Option<String>,
    /// The block concerned, if any.
    pub block: Option<BlockId>,
    /// The position of the instruction within its block, if any. The terminator
    /// is at the position after the last instruction.
    pub instruction: Option<usize>,
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(function) = &self.function {
            write!(f, "function `{function}`")?;
            if let Some(block) = self.block {
                write!(f, ", {block}")?;
            }
            if let Some(instruction) = self.instruction {
                write!(f, ", instruction {instruction}")?;
            }
            f.write_str(": ")?;
        }
        self.kind.fmt(f)
    }
}

impl Error for VerifyError {}

/// Every rule violation found in a module. Never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyErrors(Vec<VerifyError>);

impl VerifyErrors {
    /// Returns the individual errors.
    #[must_use]
    pub fn as_slice(&self) -> &[VerifyError] {
        &self.0
    }
}

impl fmt::Display for VerifyErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, error) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str("\n")?;
            }
            error.fmt(f)?;
        }
        Ok(())
    }
}

impl Error for VerifyErrors {}

/// Checks that a module is well formed.
///
/// Uses in blocks that cannot be reached from the entry block are type checked
/// but exempt from the dominance rule, which is meaningless there.
///
/// # Errors
///
/// Returns every violation found, not just the first.
pub fn verify_module(module: &Module) -> Result<(), VerifyErrors> {
    let mut errors = Vec::new();
    verify_module_level(module, &mut errors);
    for function in module.functions() {
        FunctionVerifier::new(module, function, &mut errors).verify();
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(VerifyErrors(errors))
    }
}

fn verify_module_level(module: &Module, errors: &mut Vec<VerifyError>) {
    let mut report = |kind| {
        errors.push(VerifyError {
            kind,
            function: None,
            block: None,
            instruction: None,
        });
    };

    if !module.metadata.version.is_supported() {
        report(VerifyErrorKind::UnsupportedVersion(module.metadata.version));
    }
    if module.name.is_empty() {
        report(VerifyErrorKind::EmptyName);
    }

    let mut names = HashSet::new();
    for (index, heap_type) in module.heap_types().iter().enumerate() {
        if heap_type.name.is_empty() {
            report(VerifyErrorKind::EmptyName);
        } else if !names.insert(heap_type.name.as_str()) {
            report(VerifyErrorKind::DuplicateHeapTypeName(
                heap_type.name.clone(),
            ));
        }
        match &heap_type.kind {
            HeapTypeKind::Object(fields) => {
                let mut names = HashSet::new();
                for field in fields {
                    if field.name.is_empty() {
                        report(VerifyErrorKind::EmptyName);
                    } else if !names.insert(field.name.as_str()) {
                        report(VerifyErrorKind::DuplicateFieldName(field.name.clone()));
                    }
                    if let Some(unknown) = unknown_heap_type(module, field.ty) {
                        report(VerifyErrorKind::UnknownHeapType(unknown));
                    }
                }
            }
            HeapTypeKind::Array(element) => {
                if let Some(unknown) = unknown_heap_type(module, *element) {
                    report(VerifyErrorKind::UnknownHeapType(unknown));
                }
            }
            HeapTypeKind::Opaque => {}
        }
        for &supertype in &heap_type.supertypes {
            if module.heap_type(supertype).is_none() {
                report(VerifyErrorKind::UnknownHeapType(supertype));
            } else if !is_valid_supertype(module, HeapTypeId::from_index(index), supertype) {
                report(VerifyErrorKind::InvalidSupertype(supertype));
            }
        }
    }

    let mut names = HashSet::new();
    for data in module.all_data() {
        if data.name.is_empty() {
            report(VerifyErrorKind::EmptyName);
        } else if !names.insert(data.name.as_str()) {
            report(VerifyErrorKind::DuplicateDataName(data.name.clone()));
        }
    }

    let mut names = HashSet::new();
    for global in module.globals() {
        if global.name.is_empty() {
            report(VerifyErrorKind::EmptyName);
        } else if !names.insert(global.name.as_str()) {
            report(VerifyErrorKind::DuplicateGlobalName(global.name.clone()));
        }
        if let Some(unknown) = unknown_heap_type(module, global.initial.ty()) {
            report(VerifyErrorKind::UnknownHeapType(unknown));
        }
    }

    let mut names = HashSet::new();
    for function in module.functions() {
        if function.name.is_empty() {
            report(VerifyErrorKind::EmptyName);
        } else if !names.insert(function.name.as_str()) {
            report(VerifyErrorKind::DuplicateFunctionName(
                function.name.clone(),
            ));
        }
    }
}

/// Whether a type can declare a supertype: the relation must not be circular, and
/// code for the supertype must find its fields or elements in the same places.
fn is_valid_supertype(module: &Module, heap_type: HeapTypeId, supertype: HeapTypeId) -> bool {
    let fields = |id| match module.heap_type(id).map(|ty| &ty.kind) {
        Some(HeapTypeKind::Object(fields)) => &fields[..],
        _ => &[],
    };
    // Otherwise, elements could be stored that the array cannot hold.
    let has_elements = match module.heap_type(supertype).map(|ty| &ty.kind) {
        Some(kind @ HeapTypeKind::Array(_)) => {
            module.heap_type(heap_type).map(|ty| &ty.kind) == Some(kind)
        }
        _ => true,
    };
    has_elements
        && !module.is_subtype(supertype, heap_type)
        && fields(heap_type).starts_with(fields(supertype))
}

/// Returns the heap type `ty` refers to if the module does not define it.
fn unknown_heap_type(module: &Module, ty: Type) -> Option<HeapTypeId> {
    match ty {
        Type::Ref(heap_type) if module.heap_type(heap_type).is_none() => Some(heap_type),
        _ => None,
    }
}

/// Where a value becomes available.
#[derive(Clone, Copy)]
enum Definition {
    FunctionParameter,
    BlockParameter(BlockId),
    Instruction(BlockId, usize),
}

/// What an instruction should produce: `Some(None)` for nothing, and `None` if
/// an error already reported makes it impossible to tell.
type ExpectedResult = Option<Option<Type>>;

struct FunctionVerifier<'a> {
    module: &'a Module,
    function: &'a Function,
    errors: &'a mut Vec<VerifyError>,
    dominators: Dominators,
    /// Indexed by value.
    definitions: Vec<Option<Definition>>,
    /// The position being checked, for error reports and dominance.
    block: Option<BlockId>,
    instruction: Option<usize>,
}

impl<'a> FunctionVerifier<'a> {
    fn new(module: &'a Module, function: &'a Function, errors: &'a mut Vec<VerifyError>) -> Self {
        Self {
            module,
            function,
            errors,
            dominators: Dominators::compute(function),
            definitions: vec![None; function.values().len()],
            block: None,
            instruction: None,
        }
    }

    fn report(&mut self, kind: VerifyErrorKind) {
        self.errors.push(VerifyError {
            kind,
            function: Some(self.function.name.clone()),
            block: self.block,
            instruction: self.instruction,
        });
    }

    fn verify(mut self) {
        let function = self.function;
        match (function.kind(), function.blocks()) {
            (FunctionKind::Defined, []) => self.report(VerifyErrorKind::MissingBody),
            (FunctionKind::External | FunctionKind::Runtime, [_, ..]) => {
                self.report(VerifyErrorKind::UnexpectedBody);
            }
            _ => {}
        }

        // Parameters are values, so this covers the whole signature.
        if let Some(result) = function.signature().result {
            self.check_type(result);
        }
        for value in function.values() {
            self.check_type(value.ty);
        }

        self.collect_definitions();

        for (index, block) in function.blocks().iter().enumerate() {
            self.block = Some(BlockId::from_index(index));
            self.instruction = None;
            if index == 0 && !block.parameters.is_empty() {
                self.report(VerifyErrorKind::EntryBlockHasParameters);
            }
            for (position, instruction) in block.instructions.iter().enumerate() {
                self.instruction = Some(position);
                self.check_instruction(instruction);
            }
            self.instruction = Some(block.instructions.len());
            match &block.terminator {
                Some(terminator) => self.check_terminator(terminator),
                None => self.report(VerifyErrorKind::MissingTerminator),
            }
        }
    }

    fn collect_definitions(&mut self) {
        let function = self.function;
        for &parameter in function.parameters() {
            self.define(parameter, Definition::FunctionParameter);
        }
        for (index, block) in function.blocks().iter().enumerate() {
            let id = BlockId::from_index(index);
            self.block = Some(id);
            self.instruction = None;
            for &parameter in &block.parameters {
                self.define(parameter, Definition::BlockParameter(id));
            }
            for (position, instruction) in block.instructions.iter().enumerate() {
                self.instruction = Some(position);
                if let Some(result) = instruction.result {
                    self.define(result, Definition::Instruction(id, position));
                }
            }
        }
    }

    fn define(&mut self, value: ValueId, definition: Definition) {
        match self.definitions.get_mut(value.index()) {
            None => self.report(VerifyErrorKind::UnknownValue(value)),
            Some(Some(_)) => self.report(VerifyErrorKind::MultipleDefinitions(value)),
            Some(slot) => *slot = Some(definition),
        }
    }

    fn check_type(&mut self, ty: Type) {
        if let Some(unknown) = unknown_heap_type(self.module, ty) {
            self.report(VerifyErrorKind::UnknownHeapType(unknown));
        }
    }

    fn check_location(&mut self, location: Option<SourceLocation>) {
        if let Some(location) = location
            && self.module.metadata.source_file(location.file).is_none()
        {
            self.report(VerifyErrorKind::UnknownSourceFile(location.file));
        }
    }

    /// Checks that a value is available at the current position and returns its
    /// type, or `None` if the value does not exist.
    fn use_value(&mut self, value: ValueId) -> Option<Type> {
        let Some(data) = self.function.value(value) else {
            self.report(VerifyErrorKind::UnknownValue(value));
            return None;
        };
        match self.definitions[value.index()] {
            None => self.report(VerifyErrorKind::UndefinedValue(value)),
            Some(definition) if !self.is_available(definition) => {
                self.report(VerifyErrorKind::UseNotDominated(value));
            }
            Some(_) => {}
        }
        Some(data.ty)
    }

    fn is_available(&self, definition: Definition) -> bool {
        let (Some(block), Some(position)) = (self.block, self.instruction) else {
            return true;
        };
        match definition {
            Definition::FunctionParameter => true,
            Definition::BlockParameter(defining) => self.dominators.dominates(defining, block),
            Definition::Instruction(defining, defined_at) if defining == block => {
                defined_at < position || !self.dominators.is_reachable(block)
            }
            Definition::Instruction(defining, _) => self.dominators.dominates(defining, block),
        }
    }

    /// Checks a use that requires exactly one type.
    fn expect_type(&mut self, value: ValueId, expected: Type) {
        if let Some(found) = self.use_value(value)
            && found != expected
        {
            self.report(VerifyErrorKind::TypeMismatch {
                value,
                expected,
                found,
            });
        }
    }

    /// Checks a use that supports several types.
    fn expect_accepted(
        &mut self,
        value: ValueId,
        accepts: impl FnOnce(Type) -> bool,
    ) -> Option<Type> {
        let found = self.use_value(value)?;
        if accepts(found) {
            Some(found)
        } else {
            self.report(VerifyErrorKind::InvalidOperandType { value, found });
            None
        }
    }

    /// Checks two operands that must share a supported type.
    fn expect_operands(
        &mut self,
        lhs: ValueId,
        rhs: ValueId,
        accepts: impl FnOnce(Type) -> bool,
    ) -> Option<Type> {
        let ty = self.expect_accepted(lhs, accepts);
        match ty {
            Some(ty) => self.expect_type(rhs, ty),
            None => {
                self.use_value(rhs);
            }
        }
        ty
    }

    fn check_arguments(&mut self, arguments: &[ValueId], parameters: &[Type]) {
        if arguments.len() != parameters.len() {
            self.report(VerifyErrorKind::ArgumentCountMismatch {
                expected: parameters.len(),
                found: arguments.len(),
            });
        }
        for (index, &argument) in arguments.iter().enumerate() {
            match parameters.get(index) {
                Some(&parameter) => self.expect_type(argument, parameter),
                None => {
                    self.use_value(argument);
                }
            }
        }
    }

    fn check_instruction(&mut self, instruction: &Instruction) {
        self.check_location(instruction.location);
        let expected = self.check_operation(&instruction.kind);
        let found = match instruction.result {
            None => None,
            Some(result) => match self.function.value(result) {
                Some(data) => Some(data.ty),
                // Already reported while collecting definitions.
                None => return,
            },
        };
        if let Some(expected) = expected
            && expected != found
        {
            self.report(VerifyErrorKind::ResultMismatch { expected, found });
        }
    }

    fn check_operation(&mut self, kind: &InstructionKind) -> ExpectedResult {
        match *kind {
            InstructionKind::Const(constant) => {
                self.check_type(constant.ty());
                Some(Some(constant.ty()))
            }
            InstructionKind::Binary { op, lhs, rhs } => self
                .expect_operands(lhs, rhs, |ty| op.accepts(ty))
                .map(Some),
            InstructionKind::Convert { op, ty, operand } => {
                if let Some(from) = self.use_value(operand)
                    && !op.accepts(from, ty)
                {
                    self.report(VerifyErrorKind::InvalidConversion { from, to: ty });
                }
                Some(Some(ty))
            }
            InstructionKind::DataAddress(data) => {
                if self.module.data(data).is_none() {
                    self.report(VerifyErrorKind::UnknownData(data));
                }
                Some(Some(Type::Ptr))
            }
            InstructionKind::GetGlobal(global) => self.check_global(global).map(Some),
            InstructionKind::SetGlobal { global, value } => {
                let ty = self.check_global(global);
                self.check_stored_value(value, ty);
                Some(None)
            }
            InstructionKind::FNeg(operand) => {
                self.expect_accepted(operand, Type::is_float).map(Some)
            }
            InstructionKind::ICmp {
                predicate,
                lhs,
                rhs,
            } => {
                self.expect_operands(lhs, rhs, |ty| predicate.accepts(ty));
                Some(Some(Type::Bool))
            }
            InstructionKind::FCmp { lhs, rhs, .. } => {
                self.expect_operands(lhs, rhs, Type::is_float);
                Some(Some(Type::Bool))
            }
            InstructionKind::Call {
                callee,
                ref arguments,
            } => self.check_call(callee, arguments, false),
            InstructionKind::RuntimeCall {
                callee,
                ref arguments,
            } => self.check_call(callee, arguments, true),
            InstructionKind::StackAlloc(ty) => {
                self.check_native_memory_type(ty);
                Some(Some(Type::Ptr))
            }
            InstructionKind::Load { ty, address } => {
                self.expect_type(address, Type::Ptr);
                self.check_native_memory_type(ty);
                Some(Some(ty))
            }
            InstructionKind::Store { address, value } => {
                self.expect_type(address, Type::Ptr);
                if let Some(ty) = self.use_value(value) {
                    self.check_native_memory_type(ty);
                }
                Some(None)
            }
            InstructionKind::NewObject(heap_type) => {
                match self.module.heap_type(heap_type) {
                    None => self.report(VerifyErrorKind::UnknownHeapType(heap_type)),
                    Some(definition) => {
                        if !matches!(definition.kind, HeapTypeKind::Object(_)) {
                            self.report(VerifyErrorKind::NotAnObjectType(heap_type));
                        }
                    }
                }
                Some(Some(Type::Ref(heap_type)))
            }
            InstructionKind::GetField { object, field } => {
                self.check_field(object, field).map(Some)
            }
            InstructionKind::SetField {
                object,
                field,
                value,
            } => {
                let ty = self.check_field(object, field);
                self.check_stored_value(value, ty);
                Some(None)
            }
            InstructionKind::NewArray { heap_type, length } => {
                self.expect_type(length, Type::I64);
                match self.module.heap_type(heap_type) {
                    None => self.report(VerifyErrorKind::UnknownHeapType(heap_type)),
                    Some(definition) => {
                        if !matches!(definition.kind, HeapTypeKind::Array(_)) {
                            self.report(VerifyErrorKind::NotAnArrayType(heap_type));
                        }
                    }
                }
                Some(Some(Type::Ref(heap_type)))
            }
            InstructionKind::TypeOf(value) => {
                self.expect_accepted(value, Type::is_managed);
                Some(Some(Type::I32))
            }
            InstructionKind::TypeIndex(heap_type) => {
                self.check_type(Type::Ref(heap_type));
                Some(Some(Type::I32))
            }
            InstructionKind::InstanceOf { heap_type, value } => {
                self.check_type(Type::Ref(heap_type));
                self.expect_accepted(value, Type::is_managed);
                Some(Some(Type::Bool))
            }
            InstructionKind::Cast { heap_type, value } => {
                self.check_type(Type::Ref(heap_type));
                self.expect_accepted(value, Type::is_managed);
                Some(Some(Type::Ref(heap_type)))
            }
            InstructionKind::DataArray { heap_type, data } => {
                let element = match self.module.heap_type(heap_type).map(|ty| &ty.kind) {
                    None => {
                        self.report(VerifyErrorKind::UnknownHeapType(heap_type));
                        None
                    }
                    Some(HeapTypeKind::Array(element)) => Some(*element),
                    Some(_) => {
                        self.report(VerifyErrorKind::NotAnArrayType(heap_type));
                        None
                    }
                };
                match (self.module.data(data), element) {
                    (None, _) => self.report(VerifyErrorKind::UnknownData(data)),
                    (Some(info), Some(element)) => {
                        let is_valid = element
                            .number_size()
                            .is_some_and(|size| info.bytes.len() % size == 0);
                        if !is_valid {
                            self.report(VerifyErrorKind::InvalidArrayData(data));
                        }
                    }
                    (Some(_), None) => {}
                }
                Some(Some(Type::Ref(heap_type)))
            }
            InstructionKind::ArrayLength(array) => {
                self.check_array(array);
                Some(Some(Type::I64))
            }
            InstructionKind::ArrayGet { array, index } => {
                let element = self.check_array(array);
                self.expect_type(index, Type::I64);
                element.map(Some)
            }
            InstructionKind::ArraySet {
                array,
                index,
                value,
            } => {
                let element = self.check_array(array);
                self.expect_type(index, Type::I64);
                self.check_stored_value(value, element);
                Some(None)
            }
            InstructionKind::Safepoint => Some(None),
        }
    }

    fn check_call(
        &mut self,
        callee: FunctionId,
        arguments: &[ValueId],
        is_runtime_call: bool,
    ) -> ExpectedResult {
        let Some(function) = self.module.function(callee) else {
            self.report(VerifyErrorKind::UnknownFunction(callee));
            for &argument in arguments {
                self.use_value(argument);
            }
            return None;
        };
        if is_runtime_call != (function.kind() == FunctionKind::Runtime) {
            self.report(VerifyErrorKind::WrongCallKind(callee));
        }
        self.check_arguments(arguments, &function.signature().parameters);
        Some(function.signature().result)
    }

    /// Checks a global variable and returns its type.
    fn check_global(&mut self, global: GlobalId) -> Option<Type> {
        let found = self.module.global(global);
        if found.is_none() {
            self.report(VerifyErrorKind::UnknownGlobal(global));
        }
        found.map(|global| global.initial.ty())
    }

    fn check_native_memory_type(&mut self, ty: Type) {
        if let Type::Ref(heap_type) = ty {
            self.report(VerifyErrorKind::ManagedReferenceInNativeMemory(heap_type));
        }
    }

    /// Checks a value written to a field or element whose type may be unknown.
    fn check_stored_value(&mut self, value: ValueId, ty: Option<Type>) {
        match ty {
            Some(ty) => self.expect_type(value, ty),
            None => {
                self.use_value(value);
            }
        }
    }

    /// Checks that a value is a managed reference and returns its heap type.
    fn check_reference(&mut self, value: ValueId) -> Option<(HeapTypeId, &'a HeapType)> {
        match self.expect_accepted(value, Type::is_managed)? {
            // An unknown heap type was already reported with the value's type.
            Type::Ref(id) => Some((id, self.module.heap_type(id)?)),
            _ => None,
        }
    }

    /// Checks a field access and returns the field's type.
    fn check_field(&mut self, object: ValueId, field: FieldIndex) -> Option<Type> {
        let (id, heap_type) = self.check_reference(object)?;
        if !matches!(heap_type.kind, HeapTypeKind::Object(_)) {
            self.report(VerifyErrorKind::NotAnObjectType(id));
            return None;
        }
        let found = heap_type.field(field);
        if found.is_none() {
            self.report(VerifyErrorKind::UnknownField {
                heap_type: id,
                field,
            });
        }
        found.map(|field| field.ty)
    }

    /// Checks an array operand and returns its element type.
    fn check_array(&mut self, array: ValueId) -> Option<Type> {
        let (id, heap_type) = self.check_reference(array)?;
        if let HeapTypeKind::Array(element) = heap_type.kind {
            Some(element)
        } else {
            self.report(VerifyErrorKind::NotAnArrayType(id));
            None
        }
    }

    fn check_terminator(&mut self, terminator: &Terminator) {
        self.check_location(terminator.location);
        match &terminator.kind {
            TerminatorKind::Return(value) => match (*value, self.function.signature().result) {
                (Some(value), Some(expected)) => self.expect_type(value, expected),
                (None, None) => {}
                (value, expected) => {
                    if let Some(value) = value {
                        self.use_value(value);
                    }
                    self.report(VerifyErrorKind::ReturnMismatch { expected });
                }
            },
            TerminatorKind::Branch { condition, .. } => self.expect_type(*condition, Type::Bool),
            TerminatorKind::Jump(_) | TerminatorKind::Unreachable => {}
        }
        for target in terminator.kind.targets() {
            self.check_target(target);
        }
    }

    fn check_target(&mut self, target: &JumpTarget) {
        let function = self.function;
        let Some(block) = function.block(target.block) else {
            self.report(VerifyErrorKind::UnknownBlock(target.block));
            for &argument in &target.arguments {
                self.use_value(argument);
            }
            return;
        };
        if target.block.index() == 0 {
            self.report(VerifyErrorKind::JumpToEntryBlock);
        }
        // An unknown parameter was already reported while collecting definitions;
        // skipping the arguments avoids misaligning the remaining ones.
        let parameters: Option<Vec<Type>> = block
            .parameters
            .iter()
            .map(|&parameter| function.value(parameter).map(|data| data.ty))
            .collect();
        if let Some(parameters) = parameters {
            self.check_arguments(&target.arguments, &parameters);
        }
    }
}
