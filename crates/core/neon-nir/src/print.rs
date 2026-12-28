//! The textual NIR printer.
//!
//! Printing never fails on malformed modules, so it can be used to inspect IR
//! that the verifier rejects. Identifiers that name nothing print as
//! `<unknown %7>`.

use std::collections::HashSet;
use std::fmt::{self, Display, Formatter, Write as _};

use crate::lex::{is_word_part, is_word_start};
use crate::{
    BinaryOp, BlockId, Constant, ConvertOp, DataId, FieldIndex, FloatPredicate, Function,
    FunctionId, FunctionKind, GlobalId, HeapTypeId, HeapTypeKind, InstructionKind, IntPredicate,
    JumpTarget, Module, NirVersion, SourceLocation, TerminatorKind, Type, ValueId,
};

/// Prints the module as text.
///
/// The NIR version is shown only if it is not [`NirVersion::CURRENT`]. Debug
/// names that occur more than once in a function are made unique.
impl Display for Module {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(f, "module {}", Name(&self.name))?;
        if self.metadata.version != NirVersion::CURRENT {
            writeln!(f, "nir_version {}", self.metadata.version)?;
        }
        if let Some(producer) = &self.metadata.producer {
            writeln!(f, "producer {}", Quoted(producer))?;
        }
        for (index, path) in self.metadata.source_files().iter().enumerate() {
            writeln!(f, "source {index} {}", Quoted(path))?;
        }

        if !self.heap_types().is_empty() {
            writeln!(f)?;
        }
        for heap_type in self.heap_types() {
            write!(f, "type ${} = ", Name(&heap_type.name))?;
            match &heap_type.kind {
                HeapTypeKind::Object(fields) if fields.is_empty() => write!(f, "object {{}}")?,
                HeapTypeKind::Object(fields) => {
                    let fields = fields
                        .iter()
                        .map(|field| (Name(&field.name), TypeName(self, field.ty)))
                        .map(|(name, ty)| format!("{name}: {ty}"));
                    write!(f, "object {{ {} }}", CommaSeparated::new(fields))?;
                }
                HeapTypeKind::Array(element) => {
                    write!(f, "array {}", TypeName(self, *element))?;
                }
                HeapTypeKind::Opaque => write!(f, "opaque")?,
            }
            for (index, &supertype) in heap_type.supertypes.iter().enumerate() {
                f.write_str(if index == 0 { " extends " } else { ", " })?;
                write!(f, "{}", HeapTypeName(self, supertype))?;
            }
            writeln!(f)?;
        }

        if !self.all_data().is_empty() {
            writeln!(f)?;
        }
        for data in self.all_data() {
            write!(f, "data &{} = ", Name(&data.name))?;
            match std::str::from_utf8(&data.bytes) {
                Ok(text) => writeln!(f, "{}", Quoted(text))?,
                Err(_) => {
                    f.write_str("hex \"")?;
                    for byte in &data.bytes {
                        write!(f, "{byte:02x}")?;
                    }
                    writeln!(f, "\"")?;
                }
            }
        }

        if !self.globals().is_empty() {
            writeln!(f)?;
        }
        for global in self.globals() {
            write!(f, "global !{} = ", Name(&global.name))?;
            print_constant(f, self, global.initial)?;
            writeln!(f)?;
        }

        for function in self.functions() {
            writeln!(f)?;
            FunctionPrinter::new(self, function).print(f)?;
        }
        Ok(())
    }
}

/// A name, quoted unless it is a plain identifier.
struct Name<'a>(&'a str);

impl Display for Name<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut characters = self.0.chars();
        let is_plain = characters.next().is_some_and(is_word_start) && characters.all(is_word_part);
        if is_plain {
            f.write_str(self.0)
        } else {
            Quoted(self.0).fmt(f)
        }
    }
}

/// A string in double quotes with special characters escaped.
struct Quoted<'a>(&'a str);

impl Display for Quoted<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        for character in self.0.chars() {
            match character {
                '"' => f.write_str("\\\"")?,
                '\\' => f.write_str("\\\\")?,
                c if c.is_control() => write!(f, "\\u{{{:x}}}", u32::from(c))?,
                c => f.write_char(c)?,
            }
        }
        f.write_char('"')
    }
}

/// Items joined with `, `.
struct CommaSeparated(Vec<String>);

impl CommaSeparated {
    fn new(items: impl IntoIterator<Item = impl Display>) -> Self {
        Self(items.into_iter().map(|item| item.to_string()).collect())
    }
}

impl Display for CommaSeparated {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(", "))
    }
}

/// A heap type shown by name.
struct HeapTypeName<'a>(&'a Module, HeapTypeId);

impl Display for HeapTypeName<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.0.heap_type(self.1) {
            Some(heap_type) => write!(f, "${}", Name(&heap_type.name)),
            None => write!(f, "<unknown {}>", self.1),
        }
    }
}

/// A type with heap types shown by name.
struct TypeName<'a>(&'a Module, Type);

impl Display for TypeName<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.1 {
            Type::Ref(heap_type) => write!(f, "ref {}", HeapTypeName(self.0, heap_type)),
            scalar => scalar.fmt(f),
        }
    }
}

/// Assigns printable names, adding a suffix to any that are already taken.
#[derive(Default)]
struct UniqueNames(HashSet<String>);

impl UniqueNames {
    fn assign(&mut self, name: &str, index: usize) -> String {
        let mut candidate = name.to_owned();
        while !self.0.insert(candidate.clone()) {
            write!(candidate, ".{index}").expect("writing to a string cannot fail");
        }
        candidate
    }
}

struct FunctionPrinter<'a> {
    module: &'a Module,
    function: &'a Function,
    /// Indexed by value. `None` for unnamed values, which print by index.
    value_names: Vec<Option<String>>,
    /// Indexed by block.
    block_names: Vec<String>,
}

impl<'a> FunctionPrinter<'a> {
    fn new(module: &'a Module, function: &'a Function) -> Self {
        let mut unique = UniqueNames::default();
        let value_names = function
            .values()
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let name = value.name.as_ref()?;
                Some(unique.assign(name, index))
            })
            .collect();

        let mut unique = UniqueNames::default();
        let block_names = function
            .blocks()
            .iter()
            .enumerate()
            .map(|(index, block)| match &block.name {
                Some(name) => unique.assign(name, index),
                None => unique.assign(&BlockId::from_index(index).to_string(), index),
            })
            .collect();

        Self {
            module,
            function,
            value_names,
            block_names,
        }
    }

    fn value(&self, id: ValueId) -> String {
        match self.value_names.get(id.index()) {
            Some(Some(name)) => format!("%{}", Name(name)),
            Some(None) => id.to_string(),
            None => format!("<unknown {id}>"),
        }
    }

    fn values(&self, ids: &[ValueId]) -> CommaSeparated {
        CommaSeparated::new(ids.iter().map(|&id| self.value(id)))
    }

    /// A value definition with its type, as in `%x: i32`.
    fn typed_values(&self, ids: &[ValueId]) -> CommaSeparated {
        CommaSeparated::new(ids.iter().map(|&id| match self.function.value(id) {
            Some(data) => format!("{}: {}", self.value(id), TypeName(self.module, data.ty)),
            None => self.value(id),
        }))
    }

    fn callee(&self, id: FunctionId) -> String {
        match self.module.function(id) {
            Some(function) => format!("@{}", Name(&function.name)),
            None => format!("<unknown {id}>"),
        }
    }

    fn data(&self, id: DataId) -> String {
        match self.module.data(id) {
            Some(data) => format!("&{}", Name(&data.name)),
            None => format!("<unknown {id}>"),
        }
    }

    fn global(&self, id: GlobalId) -> String {
        match self.module.global(id) {
            Some(global) => format!("!{}", Name(&global.name)),
            None => format!("<unknown {id}>"),
        }
    }

    fn field(&self, object: ValueId, index: FieldIndex) -> String {
        let field = match self.function.value(object).map(|data| data.ty) {
            Some(Type::Ref(heap_type)) => self
                .module
                .heap_type(heap_type)
                .and_then(|heap_type| heap_type.field(index)),
            _ => None,
        };
        match field {
            Some(field) => Name(&field.name).to_string(),
            None => format!("<unknown {index}>"),
        }
    }

    fn target(&self, target: &JumpTarget) -> String {
        let block = match self.block_names.get(target.block.index()) {
            Some(name) => Name(name).to_string(),
            None => format!("<unknown {}>", target.block),
        };
        if target.arguments.is_empty() {
            block
        } else {
            format!("{block}({})", self.values(&target.arguments))
        }
    }

    fn print(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let function = self.function;
        let name = Name(&function.name);
        let signature = function.signature();
        let result = match signature.result {
            Some(ty) => TypeName(self.module, ty).to_string(),
            None => "void".to_owned(),
        };
        let keyword = match function.kind() {
            FunctionKind::Defined => "function",
            FunctionKind::External => "external function",
            FunctionKind::Runtime => "runtime function",
        };
        if function.kind() != FunctionKind::Defined && function.blocks().is_empty() {
            let parameters = signature.parameters.iter();
            let parameters =
                CommaSeparated::new(parameters.map(|&parameter| TypeName(self.module, parameter)));
            return writeln!(f, "{keyword} @{name}({parameters}) -> {result}");
        }

        let parameters = self.typed_values(function.parameters());
        writeln!(f, "{keyword} @{name}({parameters}) -> {result} {{")?;
        for (block, label) in function.blocks().iter().zip(&self.block_names) {
            write!(f, "{}", Name(label))?;
            if !block.parameters.is_empty() {
                write!(f, "({})", self.typed_values(&block.parameters))?;
            }
            writeln!(f, ":")?;
            for instruction in &block.instructions {
                f.write_str("    ")?;
                if let Some(result) = instruction.result {
                    write!(f, "{} = ", self.value(result))?;
                }
                self.print_operation(f, &instruction.kind)?;
                print_location(f, instruction.location)?;
            }
            f.write_str("    ")?;
            match &block.terminator {
                Some(terminator) => {
                    self.print_terminator(f, &terminator.kind)?;
                    print_location(f, terminator.location)?;
                }
                None => writeln!(f, "<missing terminator>")?,
            }
        }
        writeln!(f, "}}")
    }

    fn print_operation(&self, f: &mut Formatter<'_>, kind: &InstructionKind) -> fmt::Result {
        match *kind {
            InstructionKind::Const(constant) => print_constant(f, self.module, constant),
            InstructionKind::Binary { op, lhs, rhs } => {
                write!(f, "{} {}", binary_mnemonic(op), self.values(&[lhs, rhs]))
            }
            InstructionKind::Convert { op, ty, operand } => {
                let ty = TypeName(self.module, ty);
                write!(f, "{} {ty}, {}", convert_mnemonic(op), self.value(operand))
            }
            InstructionKind::DataAddress(data) => write!(f, "data_address {}", self.data(data)),
            InstructionKind::GetGlobal(global) => write!(f, "get_global {}", self.global(global)),
            InstructionKind::SetGlobal { global, value } => {
                let global = self.global(global);
                write!(f, "set_global {global}, {}", self.value(value))
            }
            InstructionKind::FNeg(operand) => write!(f, "fneg {}", self.value(operand)),
            InstructionKind::ICmp {
                predicate,
                lhs,
                rhs,
            } => {
                let predicate = int_predicate_mnemonic(predicate);
                write!(f, "icmp.{predicate} {}", self.values(&[lhs, rhs]))
            }
            InstructionKind::FCmp {
                predicate,
                lhs,
                rhs,
            } => {
                let predicate = float_predicate_mnemonic(predicate);
                write!(f, "fcmp.{predicate} {}", self.values(&[lhs, rhs]))
            }
            InstructionKind::Call {
                callee,
                ref arguments,
            } => write!(
                f,
                "call {}({})",
                self.callee(callee),
                self.values(arguments)
            ),
            InstructionKind::RuntimeCall {
                callee,
                ref arguments,
            } => {
                let callee = self.callee(callee);
                write!(f, "runtime_call {callee}({})", self.values(arguments))
            }
            InstructionKind::StackAlloc(ty) => {
                write!(f, "stack_alloc {}", TypeName(self.module, ty))
            }
            InstructionKind::Load { ty, address } => {
                let ty = TypeName(self.module, ty);
                write!(f, "load {ty}, {}", self.value(address))
            }
            InstructionKind::Store { address, value } => {
                write!(f, "store {}", self.values(&[address, value]))
            }
            InstructionKind::NewObject(heap_type) => {
                write!(f, "new_object {}", HeapTypeName(self.module, heap_type))
            }
            InstructionKind::GetField { object, field } => {
                let field = self.field(object, field);
                write!(f, "get_field {}, {field}", self.value(object))
            }
            InstructionKind::SetField {
                object,
                field,
                value,
            } => {
                let field = self.field(object, field);
                let value = self.value(value);
                write!(f, "set_field {}, {field}, {value}", self.value(object))
            }
            InstructionKind::NewArray { heap_type, length } => {
                let heap_type = HeapTypeName(self.module, heap_type);
                write!(f, "new_array {heap_type}, {}", self.value(length))
            }
            InstructionKind::TypeOf(value) => write!(f, "type_of {}", self.value(value)),
            InstructionKind::TypeIndex(heap_type) => {
                write!(f, "type_index {}", HeapTypeName(self.module, heap_type))
            }
            InstructionKind::InstanceOf { heap_type, value } => {
                let heap_type = HeapTypeName(self.module, heap_type);
                write!(f, "instance_of {heap_type}, {}", self.value(value))
            }
            InstructionKind::Cast { heap_type, value } => {
                let heap_type = HeapTypeName(self.module, heap_type);
                write!(f, "cast {heap_type}, {}", self.value(value))
            }
            InstructionKind::DataArray { heap_type, data } => {
                let heap_type = HeapTypeName(self.module, heap_type);
                write!(f, "data_array {heap_type}, {}", self.data(data))
            }
            InstructionKind::ArrayLength(array) => {
                write!(f, "array_length {}", self.value(array))
            }
            InstructionKind::ArrayGet { array, index } => {
                write!(f, "array_get {}", self.values(&[array, index]))
            }
            InstructionKind::ArraySet {
                array,
                index,
                value,
            } => write!(f, "array_set {}", self.values(&[array, index, value])),
            InstructionKind::Safepoint => f.write_str("safepoint"),
        }
    }

    fn print_terminator(&self, f: &mut Formatter<'_>, kind: &TerminatorKind) -> fmt::Result {
        match kind {
            TerminatorKind::Return(None) => f.write_str("return"),
            TerminatorKind::Return(Some(value)) => write!(f, "return {}", self.value(*value)),
            TerminatorKind::Jump(target) => write!(f, "jump {}", self.target(target)),
            TerminatorKind::Branch {
                condition,
                then_target,
                else_target,
            } => write!(
                f,
                "branch {}, {}, {}",
                self.value(*condition),
                self.target(then_target),
                self.target(else_target)
            ),
            TerminatorKind::Unreachable => f.write_str("unreachable"),
        }
    }
}

/// Ends a line, preceded by the source location as `file:line:column`, where
/// `file` is the number shown in the module's `source` lines.
fn print_location(f: &mut Formatter<'_>, location: Option<SourceLocation>) -> fmt::Result {
    if let Some(SourceLocation { file, line, column }) = location {
        write!(f, " loc({}:{line}:{column})", file.as_u32())?;
    }
    writeln!(f)
}

pub(crate) const fn binary_mnemonic(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "add",
        BinaryOp::Sub => "sub",
        BinaryOp::Mul => "mul",
        BinaryOp::SDiv => "sdiv",
        BinaryOp::UDiv => "udiv",
        BinaryOp::SRem => "srem",
        BinaryOp::URem => "urem",
        BinaryOp::And => "and",
        BinaryOp::Or => "or",
        BinaryOp::Xor => "xor",
        BinaryOp::Shl => "shl",
        BinaryOp::AShr => "ashr",
        BinaryOp::LShr => "lshr",
        BinaryOp::FAdd => "fadd",
        BinaryOp::FSub => "fsub",
        BinaryOp::FMul => "fmul",
        BinaryOp::FDiv => "fdiv",
        BinaryOp::FRem => "frem",
    }
}

pub(crate) const fn convert_mnemonic(op: ConvertOp) -> &'static str {
    match op {
        ConvertOp::SExt => "sext",
        ConvertOp::ZExt => "zext",
        ConvertOp::Trunc => "trunc",
        ConvertOp::SiToFp => "si_to_fp",
        ConvertOp::UiToFp => "ui_to_fp",
        ConvertOp::FpToSi => "fp_to_si",
        ConvertOp::FpToUi => "fp_to_ui",
        ConvertOp::FpExt => "fp_ext",
        ConvertOp::FpTrunc => "fp_trunc",
    }
}

pub(crate) const fn int_predicate_mnemonic(predicate: IntPredicate) -> &'static str {
    match predicate {
        IntPredicate::Eq => "eq",
        IntPredicate::Ne => "ne",
        IntPredicate::Slt => "slt",
        IntPredicate::Sle => "sle",
        IntPredicate::Sgt => "sgt",
        IntPredicate::Sge => "sge",
        IntPredicate::Ult => "ult",
        IntPredicate::Ule => "ule",
        IntPredicate::Ugt => "ugt",
        IntPredicate::Uge => "uge",
    }
}

pub(crate) const fn float_predicate_mnemonic(predicate: FloatPredicate) -> &'static str {
    match predicate {
        FloatPredicate::Eq => "eq",
        FloatPredicate::Ne => "ne",
        FloatPredicate::Lt => "lt",
        FloatPredicate::Le => "le",
        FloatPredicate::Gt => "gt",
        FloatPredicate::Ge => "ge",
    }
}

fn print_constant(f: &mut Formatter<'_>, module: &Module, constant: Constant) -> fmt::Result {
    let ty = constant.ty();
    match constant {
        Constant::Bool(value) => write!(f, "const.{ty} {value}"),
        Constant::I8(value) => write!(f, "const.{ty} {value}"),
        Constant::I16(value) => write!(f, "const.{ty} {value}"),
        Constant::I32(value) => write!(f, "const.{ty} {value}"),
        Constant::I64(value) => write!(f, "const.{ty} {value}"),
        // NaNs print as bits because their sign and payload would be lost.
        // `{:?}` is the shortest text that reads back as the same number.
        Constant::F32(value) if value.is_nan() => {
            write!(f, "const.{ty} nan:{:#010x}", value.to_bits())
        }
        Constant::F64(value) if value.is_nan() => {
            write!(f, "const.{ty} nan:{:#018x}", value.to_bits())
        }
        Constant::F32(value) => write!(f, "const.{ty} {value:?}"),
        Constant::F64(value) => write!(f, "const.{ty} {value:?}"),
        Constant::NullPtr => write!(f, "const.{ty} null"),
        Constant::NullRef(heap_type) => {
            write!(f, "const.ref {} null", HeapTypeName(module, heap_type))
        }
    }
}
