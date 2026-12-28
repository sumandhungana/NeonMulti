//! Writes verified NIR as LLVM IR text.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::checked::{Step, steps};
use crate::roots::{Collections, RootPlan};
use neon_abi::{AbiType, layout, runtime};
use neon_nir::{
    BinaryOp, BlockId, Constant, ConvertOp, DataId, FieldIndex, FloatPredicate, Function,
    FunctionId, FunctionKind, HeapTypeId, HeapTypeKind, InstructionKind, IntPredicate, JumpTarget,
    Module, TerminatorKind, Type, ValueId,
};

use crate::CodegenError;

/// Appends a formatted line. Writing to a string cannot fail.
macro_rules! line {
    ($output:expr, $($format:tt)*) => {{
        let _ = writeln!($output, $($format)*);
    }};
}

/// Managed references have an address space of their own. That does not affect the
/// machine code, but keeps them apart from other addresses.
const REFERENCE: &str = "ptr addrspace(1)";

/// Tells LLVM that a branch is hardly ever taken.
const UNLIKELY: &str = "!0";

const INTRINSICS: &str = "\
declare void @llvm.trap()
declare i32 @llvm.fptosi.sat.i32.f32(float)
declare i32 @llvm.fptosi.sat.i32.f64(double)
declare i64 @llvm.fptosi.sat.i64.f32(float)
declare i64 @llvm.fptosi.sat.i64.f64(double)
declare i16 @llvm.fptosi.sat.i16.f32(float)
declare i16 @llvm.fptosi.sat.i16.f64(double)
declare i8 @llvm.fptosi.sat.i8.f32(float)
declare i8 @llvm.fptosi.sat.i8.f64(double)
declare i32 @llvm.fptoui.sat.i32.f32(float)
declare i32 @llvm.fptoui.sat.i32.f64(double)
declare i64 @llvm.fptoui.sat.i64.f32(float)
declare i64 @llvm.fptoui.sat.i64.f64(double)
declare i16 @llvm.fptoui.sat.i16.f32(float)
declare i16 @llvm.fptoui.sat.i16.f64(double)
declare i8 @llvm.fptoui.sat.i8.f32(float)
declare i8 @llvm.fptoui.sat.i8.f64(double)
";

pub(crate) fn module(module: &Module) -> Result<String, CodegenError> {
    let mut output = String::new();
    line!(output, "source_filename = {}", quoted(&module.name));
    line!(output, "");
    for data in module.all_data() {
        line!(
            output,
            "@{} = private unnamed_addr constant [{} x i8] c{}",
            quoted(&format!("data.{}", data.name)),
            data.bytes.len(),
            quoted_bytes(&data.bytes)
        );
    }
    for global in module.globals() {
        let ty = llvm_type(global.initial.ty());
        let initial = constant(global.initial);
        line!(
            output,
            "{} = internal global {ty} {initial}",
            global_symbol(&global.name)
        );
    }
    constant_arrays(&mut output, module);
    output.push_str(INTRINSICS);
    line!(
        output,
        "declare {REFERENCE} @{}(i64, i64)",
        runtime::ALLOCATE_OBJECT.symbol
    );
    line!(
        output,
        "declare {REFERENCE} @{}(i64, i64, i64)",
        runtime::ALLOCATE_ARRAY.symbol
    );
    for function in module.functions() {
        if function.kind() != FunctionKind::Defined {
            declaration(&mut output, function)?;
        }
    }
    line!(
        output,
        "{UNLIKELY} = !{{!\"branch_weights\", i32 1, i32 2000}}"
    );
    collector_tables(&mut output, module);
    let subtypes = subtypes(module);
    let collections = Collections::new(module);
    for function in module.functions() {
        if function.kind() == FunctionKind::Defined {
            let roots = RootPlan::new(function, &collections);
            FunctionEmitter::new(module, function, &subtypes, roots)?.emit(&mut output)?;
        }
    }
    Ok(output)
}

/// Writes what the garbage collector needs to know: where the references are in objects of each
/// type and which global variables hold some. Also declares its part of the runtime.
fn collector_tables(output: &mut String, module: &Module) {
    line!(output, "@{} = external global ptr", layout::ROOT_TOP);
    line!(
        output,
        "@{} = external global [{} x ptr]",
        layout::ROOTS,
        layout::ROOT_CAPACITY
    );
    line!(output, "@{} = external global i32", layout::PAUSE_FLAG);
    line!(
        output,
        "@{} = external global [{} x [2 x {REFERENCE}]]",
        layout::UNUSED,
        layout::SIZE_CLASSES
    );
    line!(
        output,
        "declare void @{}(ptr, i64, ptr, i64, ptr)",
        runtime::START.symbol
    );
    line!(
        output,
        "declare void @{}() noreturn",
        runtime::OVERFLOW.symbol
    );
    if module.heap_types().is_empty() {
        return;
    }
    let mut types = Vec::new();
    for (index, heap_type) in module.heap_types().iter().enumerate() {
        let mut offsets = Vec::new();
        let kind = match &heap_type.kind {
            HeapTypeKind::Object(fields) => {
                let structure = structure(module, index);
                for (position, field) in fields.iter().enumerate() {
                    if matches!(field.ty, Type::Ref(_)) {
                        offsets.push(format!(
                            "i64 ptrtoint (ptr getelementptr ({structure}, ptr null, i32 0, i32 {}) to i64)",
                            position + 1
                        ));
                    }
                }
                layout::KIND_OBJECT
            }
            HeapTypeKind::Array(Type::Ref(_)) => layout::KIND_REFERENCES,
            _ => layout::KIND_VALUES,
        };
        let count = offsets.len();
        let references = if offsets.is_empty() {
            "null".to_owned()
        } else {
            line!(
                output,
                "@\"references.{index}\" = private constant [{count} x i64] [{}]",
                offsets.join(", ")
            );
            format!("@\"references.{index}\"")
        };
        types.push(format!(
            "{{ i64, i64, ptr }} {{ i64 {kind}, i64 {count}, ptr {references} }}"
        ));
    }
    line!(
        output,
        "@heap.types = private constant [{} x {{ i64, i64, ptr }}] [{}]",
        types.len(),
        types.join(", ")
    );
    let globals = reference_globals(module);
    line!(
        output,
        "@heap.globals = private constant [{} x ptr] {}",
        globals.len(),
        if globals.is_empty() {
            "zeroinitializer".to_owned()
        } else {
            format!("[{}]", globals.join(", "))
        }
    );
}

/// The addresses of all global variables that hold references.
fn reference_globals(module: &Module) -> Vec<String> {
    let globals = module.globals().iter();
    globals
        .filter(|global| matches!(global.initial.ty(), Type::Ref(_)))
        .map(|global| format!("ptr {}", global_symbol(&global.name)))
        .collect()
}

/// The LLVM type of an object with its header.
fn structure(module: &Module, heap_type: usize) -> String {
    let mut parts = vec!["i64"];
    if let Some(HeapTypeKind::Object(fields)) =
        module.heap_types().get(heap_type).map(|ty| &ty.kind)
    {
        parts.extend(fields.iter().map(|field| llvm_type(field.ty)));
    }
    format!("{{ {} }}", parts.join(", "))
}

/// The size of an object with its header, laid out like [`structure`].
fn object_size(module: &Module, heap_type: HeapTypeId) -> u64 {
    let mut size = layout::HEADER;
    if let Some(HeapTypeKind::Object(fields)) = module.heap_type(heap_type).map(|ty| &ty.kind) {
        for field in fields {
            let field = match field.ty {
                Type::Bool | Type::I8 => 1,
                Type::I16 => 2,
                Type::I32 | Type::F32 => 4,
                Type::I64 | Type::F64 | Type::Ptr | Type::Ref(_) => 8,
            };
            // Every type is aligned to its size.
            size = size.next_multiple_of(field) + field;
        }
    }
    size.next_multiple_of(layout::HEADER)
}

fn declaration(output: &mut String, function: &Function) -> Result<(), CodegenError> {
    let signature = function.signature();
    let parameters: Option<Vec<AbiType>> = signature
        .parameters
        .iter()
        .map(|&ty| abi_type(ty))
        .collect();
    let result = signature.result.map(abi_type);
    let (Some(parameters), None | Some(Some(_))) = (parameters, result) else {
        return Err(CodegenError::Unsupported {
            function: function.name.clone(),
            feature: "bool, i8 and i16 in native function signatures are",
        });
    };
    if function.kind() == FunctionKind::Runtime {
        let matches = runtime::find(&function.name).is_some_and(|known| {
            known.parameters == parameters && known.result == result.flatten()
        });
        if !matches {
            return Err(CodegenError::InvalidRuntimeFunction(function.name.clone()));
        }
    } else if function.name.starts_with("llvm.") || function.name == "main" {
        return Err(CodegenError::Unsupported {
            function: function.name.clone(),
            feature: "external functions with reserved names are",
        });
    }
    let types: Vec<&str> = signature
        .parameters
        .iter()
        .map(|&ty| llvm_type(ty))
        .collect();
    line!(
        output,
        "declare {} {}({})",
        signature.result.map_or("void", llvm_type),
        symbol(function),
        types.join(", ")
    );
    Ok(())
}

/// Returns the type for the native ABI, if values of this type can cross it.
const fn abi_type(ty: Type) -> Option<AbiType> {
    match ty {
        Type::I32 => Some(AbiType::I32),
        Type::I64 => Some(AbiType::I64),
        Type::F32 => Some(AbiType::F32),
        Type::F64 => Some(AbiType::F64),
        Type::Ptr => Some(AbiType::Ptr),
        Type::Ref(_) => Some(AbiType::Ref),
        Type::Bool | Type::I8 | Type::I16 => None,
    }
}

const fn llvm_type(ty: Type) -> &'static str {
    match ty {
        Type::Bool => "i1",
        Type::I8 => "i8",
        Type::I16 => "i16",
        Type::I32 => "i32",
        Type::I64 => "i64",
        Type::F32 => "float",
        Type::F64 => "double",
        Type::Ptr => "ptr",
        Type::Ref(_) => REFERENCE,
    }
}

/// Returns the LLVM name of a function. Definitions get a prefix so that they
/// cannot collide with intrinsics or symbols of the C library.
fn symbol(function: &Function) -> String {
    if function.kind() == FunctionKind::Defined && function.name != "main" {
        format!("@{}", quoted(&format!("neon.{}", function.name)))
    } else {
        format!("@{}", quoted(&function.name))
    }
}

/// Writes the arrays that `data_array` instructions refer to, laid out like those on
/// the heap.
fn constant_arrays(output: &mut String, module: &Module) {
    let mut written = HashSet::new();
    let instructions = module
        .functions()
        .iter()
        .flat_map(Function::blocks)
        .flat_map(|block| &block.instructions);
    for instruction in instructions {
        let InstructionKind::DataArray { heap_type, data } = instruction.kind else {
            continue;
        };
        if !written.insert((heap_type, data)) {
            continue;
        }
        let (Some(name), Some(bytes), Some(HeapTypeKind::Array(element))) = (
            array_name(module, heap_type, data),
            module.data(data).map(|data| &data.bytes),
            module.heap_type(heap_type).map(|ty| &ty.kind),
        ) else {
            continue;
        };
        // Elements are written as integers, since only their bits matter.
        let size = element.number_size().unwrap_or(1);
        let bits = size * 8;
        let elements: Vec<String> = bytes
            .chunks(size)
            .map(|bytes| {
                let value = bytes
                    .iter()
                    .rev()
                    .fold(0_u64, |value, &byte| value << 8 | u64::from(byte));
                format!("i{bits} {value}")
            })
            .collect();
        let count = elements.len();
        let elements = if elements.is_empty() {
            "zeroinitializer".to_owned()
        } else {
            format!("[{}]", elements.join(", "))
        };
        // Not `unnamed_addr`, because programs can compare references.
        line!(
            output,
            "{name} = private constant {{ i64, i64, [{count} x i{bits}] }} \
             {{ i64 {}, i64 {count}, [{count} x i{bits}] {elements} }}, align 8",
            u64::from(heap_type.as_u32()) | layout::HEADER_CONSTANT
        );
    }
}

fn array_name(module: &Module, heap_type: HeapTypeId, data: DataId) -> Option<String> {
    let heap_type = &module.heap_type(heap_type)?.name;
    let data = &module.data(data)?.name;
    // The length keeps names with dots in them apart.
    let name = format!("array.{}.{heap_type}.{data}", heap_type.len());
    Some(format!("@{}", quoted(&name)))
}

/// Writes a constant array where it is used.
fn array_symbol(module: &Module, heap_type: HeapTypeId, data: DataId) -> Option<String> {
    let name = array_name(module, heap_type, data)?;
    Some(format!("addrspacecast (ptr {name} to {REFERENCE})"))
}

fn global_symbol(name: &str) -> String {
    format!("@{}", quoted(&format!("global.{name}")))
}

fn quoted(text: &str) -> String {
    quoted_bytes(text.as_bytes())
}

fn quoted_bytes(bytes: &[u8]) -> String {
    let mut text = "\"".to_owned();
    for &byte in bytes {
        match byte {
            b'"' | b'\\' | 0..=0x1f | 0x7f..=0xff => {
                let _ = write!(text, "\\{byte:02X}");
            }
            _ => text.push(char::from(byte)),
        }
    }
    text.push('"');
    text
}

fn constant(constant: Constant) -> String {
    match constant {
        Constant::Bool(value) => value.to_string(),
        Constant::I8(value) => value.to_string(),
        Constant::I16(value) => value.to_string(),
        Constant::I32(value) => value.to_string(),
        Constant::I64(value) => value.to_string(),
        // LLVM writes a `float` as the bits of the equal `double`. The payload of
        // a NaN is widened by hand, since converting it could change it.
        Constant::F32(value) if value.is_nan() => {
            let bits = u64::from(value.to_bits());
            let widened = (bits >> 31) << 63 | 0x7ff << 52 | (bits & 0x7f_ffff) << 29;
            format!("0x{widened:016X}")
        }
        Constant::F32(value) => format!("0x{:016X}", f64::from(value).to_bits()),
        Constant::F64(value) => format!("0x{:016X}", value.to_bits()),
        Constant::NullPtr | Constant::NullRef(_) => "null".to_owned(),
    }
}

/// A jump into a block, as its phis see it.
struct Edge {
    /// The LLVM block that the jump comes from.
    predecessor: String,
    arguments: Vec<String>,
}

/// Lists the subtypes of each type, including itself. The module contains all types there are.
/// Related types often follow each other, so these are ranges: the first index and the count.
fn subtypes(module: &Module) -> Vec<Vec<(u32, u32)>> {
    let mut subtypes: Vec<Vec<(u32, u32)>> = vec![Vec::new(); module.heap_types().len()];
    for (index, _) in (0_u32..).zip(module.heap_types()) {
        let mut found = vec![HeapTypeId::from_raw(index)];
        let mut position = 0;
        while let Some(&current) = found.get(position) {
            position += 1;
            for &supertype in module
                .heap_type(current)
                .iter()
                .flat_map(|ty| &ty.supertypes)
            {
                if !found.contains(&supertype) {
                    found.push(supertype);
                }
            }
            let ranges = &mut subtypes[current.as_u32() as usize];
            match ranges.last_mut() {
                Some((first, count)) if *first + *count == index => *count += 1,
                _ => ranges.push((index, 1)),
            }
        }
    }
    subtypes
}

struct FunctionEmitter<'a> {
    module: &'a Module,
    function: &'a Function,
    /// See [`subtypes`].
    subtypes: &'a [Vec<(u32, u32)>],
    /// Which references to keep on the stack for them.
    roots: RootPlan,
    /// How each value is written where it is used.
    operands: Vec<String>,
    /// The instructions of each NIR block, without its label and phis.
    bodies: Vec<String>,
    /// The jumps into each NIR block.
    edges: Vec<Vec<Edge>>,
    /// Stack allocations, made once on entry so that loops do not repeat them.
    allocations: String,
    /// The instructions of the current NIR block.
    code: String,
    /// The LLVM block being written; differs from the NIR block after a check.
    label: String,
    next_temporary: usize,
    has_trap: bool,
    /// Whether each value is a reference that is certainly not null here.
    is_object: Vec<bool>,
    /// The values for which that was found out, in this order.
    found: Vec<ValueId>,
}

impl<'a> FunctionEmitter<'a> {
    fn new(
        module: &'a Module,
        function: &'a Function,
        subtypes: &'a [Vec<(u32, u32)>],
        roots: RootPlan,
    ) -> Result<Self, CodegenError> {
        let signature = function.signature();
        if function.name == "main"
            && (!signature.parameters.is_empty() || signature.result != Some(Type::I32))
        {
            return Err(CodegenError::InvalidMain);
        }
        let mut operands: Vec<String> = (0..function.values().len())
            .map(|index| format!("%v{index}"))
            .collect();
        // Blocks may be listed before the ones that define the constants they use.
        for instruction in function
            .blocks()
            .iter()
            .flat_map(|block| &block.instructions)
        {
            let text = match instruction.kind {
                InstructionKind::Const(value) => constant(value),
                InstructionKind::DataAddress(data) => module
                    .data(data)
                    .map(|data| format!("@{}", quoted(&format!("data.{}", data.name))))
                    .unwrap_or_default(),
                InstructionKind::DataArray { heap_type, data } => {
                    array_symbol(module, heap_type, data).unwrap_or_default()
                }
                InstructionKind::TypeIndex(heap_type) => heap_type.as_u32().to_string(),
                _ => continue,
            };
            if let Some(result) = instruction.result {
                operands[result.as_u32() as usize] = text;
            }
        }
        Ok(Self {
            module,
            function,
            subtypes,
            roots,
            operands,
            bodies: vec![String::new(); function.blocks().len()],
            edges: function.blocks().iter().map(|_| Vec::new()).collect(),
            allocations: String::new(),
            code: String::new(),
            label: String::new(),
            next_temporary: 0,
            has_trap: false,
            is_object: vec![false; function.values().len()],
            found: Vec::new(),
        })
    }

    fn emit(mut self, output: &mut String) -> Result<(), CodegenError> {
        let function = self.function;
        let mut known = Vec::new();
        for step in steps(function) {
            let index = match step {
                Step::Enter(index, checked) => {
                    known.push(self.found.len());
                    if let Some(value) = checked {
                        self.found_object(value);
                    }
                    index
                }
                Step::Leave => {
                    for value in self.found.split_off(known.pop().unwrap_or(0)) {
                        self.is_object[value.as_u32() as usize] = false;
                    }
                    continue;
                }
            };
            let block = &function.blocks()[index];
            self.label = format!("bb{index}");
            for (position, instruction) in block.instructions.iter().enumerate() {
                for slot in self.roots.outdated(index, position) {
                    line!(self.code, "  store {REFERENCE} null, ptr %root{slot}");
                }
                self.instruction(&instruction.kind, instruction.result);
                if let Some(result) = instruction.result {
                    if matches!(
                        instruction.kind,
                        InstructionKind::NewObject(_)
                            | InstructionKind::NewArray { .. }
                            | InstructionKind::DataArray { .. }
                    ) {
                        self.found_object(result);
                    }
                    let store = self.keep(result);
                    self.code.push_str(&store);
                }
            }
            if let Some(terminator) = &block.terminator {
                self.terminator(&terminator.kind);
            }
            self.bodies[index] = std::mem::take(&mut self.code);
        }

        let linkage = if function.name == "main" {
            ""
        } else {
            "internal "
        };
        let result = function.signature().result.map_or("void", llvm_type);
        let parameters: Vec<String> = function
            .parameters()
            .iter()
            .map(|&parameter| self.typed(parameter))
            .collect();
        line!(
            output,
            "\ndefine {linkage}{result} {}({}) {{",
            symbol(function),
            parameters.join(", ")
        );
        line!(output, "entry:");
        output.push_str(&self.allocations);
        output.push_str(&self.prologue());
        for (index, block) in function.blocks().iter().enumerate() {
            line!(output, "bb{index}:");
            // A block without predecessors has no phis; nothing it computes from
            // its parameters is ever observed.
            for (position, &parameter) in block.parameters.iter().enumerate() {
                let incoming: Vec<String> = self.edges[index]
                    .iter()
                    .map(|edge| format!("[ {}, %{} ]", edge.arguments[position], edge.predecessor))
                    .collect();
                let name = self.operand(parameter);
                let ty = self.type_of(parameter);
                if incoming.is_empty() {
                    line!(output, "  {name} = freeze {ty} poison");
                } else {
                    line!(output, "  {name} = phi {ty} {}", incoming.join(", "));
                }
            }
            for &parameter in &block.parameters {
                output.push_str(&self.keep(parameter));
            }
            output.push_str(&self.bodies[index]);
        }
        if self.has_trap {
            line!(output, "trap:\n  call void @llvm.trap()\n  unreachable");
        }
        line!(output, "}}");
        Ok(())
    }

    /// Starts the program if this is `main`, and makes room for the references to keep.
    fn prologue(&self) -> String {
        let mut code = String::new();
        if self.function.name == "main" && !self.module.heap_types().is_empty() {
            let mut functions = self.module.functions().iter();
            let is_entry = |function: &&Function| {
                function.name == runtime::THREAD_ENTRY && function.kind() == FunctionKind::Defined
            };
            let entry = functions.find(is_entry);
            let entry = entry.map_or_else(|| "null".to_owned(), symbol);
            line!(
                code,
                "  call void @{}(ptr @heap.types, i64 {}, ptr @heap.globals, i64 {}, ptr {entry})",
                runtime::START.symbol,
                self.module.heap_types().len(),
                reference_globals(self.module).len()
            );
        }
        let count = self.roots.slot_count();
        if count == 0 {
            line!(code, "  br label %bb0");
            return code;
        }
        let size = size_of::<u64>();
        line!(code, "  %roots = load ptr, ptr @{}", layout::ROOT_TOP);
        line!(
            code,
            "  %roots.end = getelementptr inbounds i8, ptr %roots, i64 {}",
            count * size
        );
        line!(
            code,
            "  %roots.full = icmp ugt ptr %roots.end, getelementptr inbounds (i8, ptr @{}, i64 {})",
            layout::ROOTS,
            (layout::ROOT_CAPACITY - layout::ROOT_RESERVE) * size
        );
        line!(
            code,
            "  br i1 %roots.full, label %overflow, label %enter, !prof {UNLIKELY}\n\
             overflow:\n  call void @{}()\n  unreachable\nenter:",
            runtime::OVERFLOW.symbol
        );
        let parameters = self.function.parameters();
        for slot in 0..count {
            line!(
                code,
                "  %root{slot} = getelementptr inbounds i8, ptr %roots, i64 {}",
                slot * size
            );
            let is_kept = |&&parameter: &&ValueId| self.roots.slot(parameter) == Some(slot);
            // What a slot held before belongs to another function that has returned.
            if !parameters.iter().any(|parameter| is_kept(&parameter)) {
                line!(code, "  store {REFERENCE} null, ptr %root{slot}");
            }
        }
        for &parameter in parameters {
            code.push_str(&self.keep(parameter));
        }
        line!(code, "  store ptr %roots.end, ptr @{}", layout::ROOT_TOP);
        line!(code, "  br label %bb0");
        code
    }

    /// Stores a reference that is needed after a call that can collect garbage.
    fn keep(&self, value: ValueId) -> String {
        self.roots.slot(value).map_or_else(String::new, |slot| {
            format!("  store {}, ptr %root{slot}\n", self.typed(value))
        })
    }

    /// Gives up the room for references before returning.
    fn forget_roots(&mut self) {
        if self.roots.slot_count() > 0 {
            line!(self.code, "  store ptr %roots, ptr @{}", layout::ROOT_TOP);
        }
    }

    fn operand(&self, value: ValueId) -> String {
        self.operands[value.as_u32() as usize].clone()
    }

    fn nir_type(&self, value: ValueId) -> Type {
        self.function
            .value(value)
            .map_or(Type::Ptr, |value| value.ty)
    }

    fn type_of(&self, value: ValueId) -> &'static str {
        llvm_type(self.nir_type(value))
    }

    /// Writes a value with its type, as in `i32 %v1`.
    fn typed(&self, value: ValueId) -> String {
        format!("{} {}", self.type_of(value), self.operand(value))
    }

    fn temporary(&mut self) -> String {
        self.next_temporary += 1;
        format!("%t{}", self.next_temporary)
    }

    /// Emits `right_hand_side` and returns the name of its result.
    fn compute(&mut self, right_hand_side: &str) -> String {
        let name = self.temporary();
        line!(self.code, "  {name} = {right_hand_side}");
        name
    }

    /// Traps if `condition` is true and continues in a new block otherwise.
    /// Remembers that a reference is not null.
    fn found_object(&mut self, value: ValueId) {
        if !std::mem::replace(&mut self.is_object[value.as_u32() as usize], true) {
            self.found.push(value);
        }
    }

    /// Traps if a reference is null, unless that is known not to be the case.
    fn check_object(&mut self, value: ValueId) {
        if !self.is_object[value.as_u32() as usize] {
            let object = self.operand(value);
            let is_null = self.compute(&format!("icmp eq {REFERENCE} {object}, null"));
            self.trap_if(&is_null);
            self.found_object(value);
        }
    }

    fn trap_if(&mut self, condition: &str) {
        self.has_trap = true;
        self.next_temporary += 1;
        self.label = format!("ok{}", self.next_temporary);
        line!(
            self.code,
            "  br i1 {condition}, label %trap, label %{0}\n{0}:",
            self.label
        );
    }

    fn instruction(&mut self, kind: &InstructionKind, result: Option<ValueId>) {
        let name = result.map_or_else(String::new, |result| self.operand(result));
        match *kind {
            // Written directly where they are used.
            InstructionKind::Const(_) | InstructionKind::DataAddress(_) => {}
            // There is only one thread, so the collector never has to stop another.
            InstructionKind::Safepoint => {}
            InstructionKind::Binary { op, lhs, rhs } => self.binary(&name, op, lhs, rhs),
            InstructionKind::Convert { op, ty, operand } => {
                self.convert(&name, op, llvm_type(ty), operand);
            }
            InstructionKind::GetGlobal(global) => {
                if let Some(global) = self.module.global(global) {
                    let ty = llvm_type(global.initial.ty());
                    let global = global_symbol(&global.name);
                    line!(self.code, "  {name} = load {ty}, ptr {global}");
                }
            }
            InstructionKind::SetGlobal { global, value } => {
                if let Some(global) = self.module.global(global) {
                    let (value, global) = (self.typed(value), global_symbol(&global.name));
                    line!(self.code, "  store {value}, ptr {global}");
                }
            }
            InstructionKind::FNeg(operand) => {
                line!(self.code, "  {name} = fneg {}", self.typed(operand));
            }
            InstructionKind::ICmp {
                predicate,
                lhs,
                rhs,
            } => {
                let (lhs, rhs) = (self.typed(lhs), self.operand(rhs));
                let predicate = int_predicate(predicate);
                line!(self.code, "  {name} = icmp {predicate} {lhs}, {rhs}");
            }
            InstructionKind::FCmp {
                predicate,
                lhs,
                rhs,
            } => {
                let (lhs, rhs) = (self.typed(lhs), self.operand(rhs));
                let predicate = float_predicate(predicate);
                line!(self.code, "  {name} = fcmp {predicate} {lhs}, {rhs}");
            }
            InstructionKind::Call {
                callee,
                ref arguments,
            }
            | InstructionKind::RuntimeCall {
                callee,
                ref arguments,
            } => self.call(&name, callee, arguments),
            InstructionKind::StackAlloc(ty) => {
                line!(self.allocations, "  {name} = alloca {}", llvm_type(ty));
            }
            InstructionKind::Load { ty, address } => {
                let (ty, address) = (llvm_type(ty), self.operand(address));
                line!(self.code, "  {name} = load {ty}, ptr {address}");
            }
            InstructionKind::Store { address, value } => {
                let (value, address) = (self.typed(value), self.operand(address));
                line!(self.code, "  store {value}, ptr {address}");
            }
            InstructionKind::NewArray { heap_type, length } => {
                let length = self.operand(length);
                let is_negative = self.compute(&format!("icmp slt i64 {length}, 0"));
                self.trap_if(&is_negative);
                let element = self.element_type(heap_type);
                // The size of an element is the distance between two.
                line!(
                    self.code,
                    "  {name} = call {REFERENCE} @{}(i64 {length}, i64 ptrtoint \
                     (ptr getelementptr ({element}, ptr null, i64 1) to i64), i64 {})",
                    runtime::ALLOCATE_ARRAY.symbol,
                    heap_type.as_u32()
                );
            }
            InstructionKind::DataArray { .. } | InstructionKind::TypeIndex(_) => {}
            InstructionKind::TypeOf(value) => {
                self.check_object(value);
                let value = self.operand(value);
                line!(self.code, "  {name} = load i32, {REFERENCE} {value}");
            }
            InstructionKind::InstanceOf { heap_type, value } => {
                let result = self.type_test(heap_type, value, false);
                line!(self.code, "  {name} = or i1 {result}, false");
            }
            InstructionKind::Cast { heap_type, value } => {
                let is_valid = self.type_test(heap_type, value, true);
                if is_valid != "true" {
                    let is_invalid = self.compute(&format!("xor i1 {is_valid}, true"));
                    self.trap_if(&is_invalid);
                }
                if self.is_object[value.as_u32() as usize]
                    && let Some(result) = result
                {
                    self.found_object(result);
                }
                let value = self.operand(value);
                line!(
                    self.code,
                    "  {name} = getelementptr i8, {REFERENCE} {value}, i64 0"
                );
            }
            InstructionKind::ArrayLength(array) => {
                let length = self.array_length(array);
                line!(self.code, "  {name} = add i64 {length}, 0");
            }
            InstructionKind::ArrayGet { array, index } => {
                let (element, address) = self.element(array, index);
                line!(
                    self.code,
                    "  {name} = load {element}, {REFERENCE} {address}"
                );
            }
            InstructionKind::ArraySet {
                array,
                index,
                value,
            } => {
                let (_, address) = self.element(array, index);
                let value = self.typed(value);
                line!(self.code, "  store {value}, {REFERENCE} {address}");
            }
            InstructionKind::NewObject(heap_type) => self.new_object(&name, heap_type),
            InstructionKind::GetField { object, field } => {
                let ty = result.map_or("i8", |result| self.type_of(result));
                let address = self.field(object, field);
                line!(self.code, "  {name} = load {ty}, {REFERENCE} {address}");
            }
            InstructionKind::SetField {
                object,
                field,
                value,
            } => {
                let address = self.field(object, field);
                let value = self.typed(value);
                line!(self.code, "  store {value}, {REFERENCE} {address}");
            }
        }
    }

    /// Creates an object where the runtime prepared memory, or else calls it.
    fn new_object(&mut self, name: &str, heap_type: HeapTypeId) {
        let size = object_size(self.module, heap_type);
        let header = heap_type.as_u32();
        let allocate = runtime::ALLOCATE_OBJECT.symbol;
        let Some((class, class_size)) = layout::size_class(size) else {
            line!(
                self.code,
                "  {name} = call {REFERENCE} @{allocate}(i64 {size}, i64 {header})"
            );
            return;
        };
        let unused = |part: usize| {
            let offset = class * 16 + part * 8;
            format!(
                "getelementptr inbounds (i8, ptr @{}, i64 {offset})",
                layout::UNUSED
            )
        };
        let next = self.compute(&format!("load {REFERENCE}, ptr {}", unused(0)));
        let end = self.compute(&format!("load {REFERENCE}, ptr {}", unused(1)));
        let is_full = self.compute(&format!("icmp eq {REFERENCE} {next}, {end}"));
        self.next_temporary += 1;
        let number = self.next_temporary;
        line!(
            self.code,
            "  br i1 {is_full}, label %call{number}, label %place{number}, !prof {UNLIKELY}\n\
             place{number}:"
        );
        let following = self.compute(&format!(
            "getelementptr inbounds i8, {REFERENCE} {next}, i64 {class_size}"
        ));
        line!(
            self.code,
            "  store {REFERENCE} {following}, ptr {}",
            unused(0)
        );
        line!(self.code, "  store i64 {header}, {REFERENCE} {next}");
        line!(self.code, "  br label %new{number}\ncall{number}:");
        let called = self.compute(&format!(
            "call {REFERENCE} @{allocate}(i64 {size}, i64 {header})"
        ));
        self.label = format!("new{number}");
        line!(self.code, "  br label %{0}\n{0}:", self.label);
        line!(
            self.code,
            "  {name} = phi {REFERENCE} [ {next}, %place{number} ], [ {called}, %call{number} ]"
        );
    }

    /// Tests whether an object is of a type or one of its subtypes. The result for a
    /// null reference is given.
    fn type_test(&mut self, heap_type: HeapTypeId, value: ValueId, if_null: bool) -> String {
        let module = self.module;
        let is_known = matches!(self.nir_type(value), Type::Ref(from)
            if module.is_subtype(from, heap_type));
        if is_known && if_null {
            return "true".to_owned();
        }
        let is_object = self.is_object[value.as_u32() as usize];
        let value = self.operand(value);
        if is_known {
            return self.compute(&format!("icmp ne {REFERENCE} {value}, null"));
        }
        if is_object {
            return self.object_test(heap_type, &value);
        }
        let before = self.label.clone();
        let is_null = self.compute(&format!("icmp eq {REFERENCE} {value}, null"));
        self.next_temporary += 1;
        let number = self.next_temporary;
        line!(
            self.code,
            "  br i1 {is_null}, label %tested{number}, label %test{number}\ntest{number}:"
        );
        let matches = self.object_test(heap_type, &value);
        self.label = format!("tested{number}");
        line!(self.code, "  br label %{0}\n{0}:", self.label);
        self.compute(&format!(
            "phi i1 [ {if_null}, %{before} ], [ {matches}, %test{number} ]"
        ))
    }

    /// Like `type_test`, for a reference that is not null.
    fn object_test(&mut self, heap_type: HeapTypeId, value: &str) -> String {
        let index = self.compute(&format!("load i32, {REFERENCE} {value}"));
        let mut matches: Option<String> = None;
        let subtypes = self.subtypes;
        for &(first, count) in &subtypes[heap_type.as_u32() as usize] {
            let is_match = if count == 1 {
                self.compute(&format!("icmp eq i32 {index}, {first}"))
            } else {
                let offset = self.compute(&format!("sub i32 {index}, {first}"));
                self.compute(&format!("icmp ult i32 {offset}, {count}"))
            };
            matches = Some(match matches {
                Some(others) => self.compute(&format!("or i1 {others}, {is_match}")),
                None => is_match,
            });
        }
        matches.unwrap_or_else(|| "false".to_owned())
    }

    /// Computes the address of a field, trapping if the object is null.
    fn field(&mut self, object: ValueId, field: FieldIndex) -> String {
        let structure = match self.nir_type(object) {
            Type::Ref(heap_type) => structure(self.module, heap_type.as_u32() as usize),
            _ => "{ i64 }".to_owned(),
        };
        self.check_object(object);
        let object = self.operand(object);
        // The header comes first.
        let position = u64::from(field.as_u32()) + 1;
        self.compute(&format!(
            "getelementptr inbounds {structure}, {REFERENCE} {object}, i32 0, i32 {position}"
        ))
    }

    /// The LLVM type of an array type's elements.
    fn element_type(&self, heap_type: HeapTypeId) -> &'static str {
        match self.module.heap_type(heap_type).map(|ty| &ty.kind) {
            Some(HeapTypeKind::Array(element)) => llvm_type(*element),
            _ => "i8",
        }
    }

    /// Reads the length of an array, trapping if the reference is null.
    fn array_length(&mut self, array: ValueId) -> String {
        self.check_object(array);
        let array = self.operand(array);
        let offset = layout::ARRAY_LENGTH;
        let address = self.compute(&format!(
            "getelementptr inbounds i8, {REFERENCE} {array}, i64 {offset}"
        ));
        self.compute(&format!("load i64, {REFERENCE} {address}"))
    }

    /// Computes the address of an array element, trapping if there is none, and
    /// returns it with the element's type.
    fn element(&mut self, array: ValueId, index: ValueId) -> (&'static str, String) {
        let element = match self.nir_type(array) {
            Type::Ref(heap_type) => self.element_type(heap_type),
            _ => "i8",
        };
        let length = self.array_length(array);
        let (array, index) = (self.operand(array), self.operand(index));
        // As unsigned numbers, negative indices are too large as well.
        let is_outside = self.compute(&format!("icmp uge i64 {index}, {length}"));
        self.trap_if(&is_outside);
        let offset = layout::ARRAY_ELEMENTS;
        let elements = self.compute(&format!(
            "getelementptr inbounds i8, {REFERENCE} {array}, i64 {offset}"
        ));
        let address = self.compute(&format!(
            "getelementptr inbounds {element}, {REFERENCE} {elements}, i64 {index}"
        ));
        (element, address)
    }

    fn call(&mut self, name: &str, callee: FunctionId, arguments: &[ValueId]) {
        let Some(callee) = self.module.function(callee) else {
            return;
        };
        if callee.name == runtime::PAUSE_REQUESTED.symbol {
            // Loops do this each time, so it has to be fast. Another thread changes the
            // variable, which LLVM must not overlook.
            let flag = layout::PAUSE_FLAG;
            line!(
                self.code,
                "  {name} = load atomic i32, ptr @{flag} monotonic, align 4"
            );
            return;
        }
        let result = callee.signature().result.map_or("void", llvm_type);
        let arguments: Vec<String> = arguments.iter().map(|&value| self.typed(value)).collect();
        let assignment = if name.is_empty() {
            String::new()
        } else {
            format!("{name} = ")
        };
        let (callee, arguments) = (symbol(callee), arguments.join(", "));
        line!(
            self.code,
            "  {assignment}call {result} {callee}({arguments})"
        );
    }

    fn binary(&mut self, name: &str, op: BinaryOp, lhs: ValueId, rhs: ValueId) {
        let nir_type = self.nir_type(lhs);
        let ty = llvm_type(nir_type);
        let lhs = self.operand(lhs);
        let mut rhs = self.operand(rhs);
        if matches!(
            op,
            BinaryOp::SDiv | BinaryOp::UDiv | BinaryOp::SRem | BinaryOp::URem
        ) {
            let is_zero = self.compute(&format!("icmp eq {ty} {rhs}, 0"));
            self.trap_if(&is_zero);
        }
        if matches!(op, BinaryOp::SDiv | BinaryOp::SRem) {
            // MIN / -1 is undefined in LLVM. Dividing by 1 instead gives the right
            // remainder, and the quotient up to its sign.
            let is_minus_one = self.compute(&format!("icmp eq {ty} {rhs}, -1"));
            rhs = self.compute(&format!("select i1 {is_minus_one}, {ty} 1, {ty} {rhs}"));
            if op == BinaryOp::SDiv {
                let quotient = self.compute(&format!("sdiv {ty} {lhs}, {rhs}"));
                let negated = self.compute(&format!("sub {ty} 0, {lhs}"));
                line!(
                    self.code,
                    "  {name} = select i1 {is_minus_one}, {ty} {negated}, {ty} {quotient}"
                );
                return;
            }
        }
        if matches!(op, BinaryOp::Shl | BinaryOp::AShr | BinaryOp::LShr) {
            let mask = nir_type.integer_bits().unwrap_or(1) - 1;
            rhs = self.compute(&format!("and {ty} {rhs}, {mask}"));
        }
        let mnemonic = match op {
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
        };
        line!(self.code, "  {name} = {mnemonic} {ty} {lhs}, {rhs}");
    }

    fn convert(&mut self, name: &str, op: ConvertOp, ty: &str, operand: ValueId) {
        let mnemonic = match op {
            ConvertOp::SExt => "sext",
            ConvertOp::ZExt => "zext",
            ConvertOp::Trunc => "trunc",
            ConvertOp::SiToFp => "sitofp",
            ConvertOp::UiToFp => "uitofp",
            ConvertOp::FpExt => "fpext",
            ConvertOp::FpTrunc => "fptrunc",
            // The plain instructions are undefined for values out of range.
            ConvertOp::FpToSi | ConvertOp::FpToUi => {
                let mnemonic = match op {
                    ConvertOp::FpToUi => "fptoui",
                    _ => "fptosi",
                };
                let from = match self.nir_type(operand) {
                    Type::F32 => "f32",
                    _ => "f64",
                };
                let operand = self.typed(operand);
                line!(
                    self.code,
                    "  {name} = call {ty} @llvm.{mnemonic}.sat.{ty}.{from}({operand})"
                );
                return;
            }
        };
        line!(
            self.code,
            "  {name} = {mnemonic} {} to {ty}",
            self.typed(operand)
        );
    }

    fn terminator(&mut self, kind: &TerminatorKind) {
        match kind {
            TerminatorKind::Return(None) => {
                self.forget_roots();
                line!(self.code, "  ret void");
            }
            TerminatorKind::Return(Some(value)) => {
                self.forget_roots();
                line!(self.code, "  ret {}", self.typed(*value));
            }
            TerminatorKind::Jump(target) => {
                self.edge(self.label.clone(), target);
                line!(self.code, "  br label %{}", label(target.block));
            }
            TerminatorKind::Branch {
                condition,
                then_target,
                else_target,
            } => {
                let condition = self.typed(*condition);
                let else_label = if then_target.block == else_target.block {
                    // Phis cannot tell two edges from the same block apart.
                    format!("{}.else", self.label)
                } else {
                    label(else_target.block)
                };
                let then_label = label(then_target.block);
                self.edge(self.label.clone(), then_target);
                line!(
                    self.code,
                    "  br {condition}, label %{then_label}, label %{else_label}"
                );
                if then_target.block == else_target.block {
                    line!(self.code, "{else_label}:\n  br label %{then_label}");
                    self.edge(else_label, else_target);
                } else {
                    self.edge(self.label.clone(), else_target);
                }
            }
            TerminatorKind::Unreachable => line!(self.code, "  unreachable"),
        }
    }

    /// Records a jump for the phis of its target.
    fn edge(&mut self, predecessor: String, target: &JumpTarget) {
        let arguments = target
            .arguments
            .iter()
            .map(|&argument| self.operand(argument))
            .collect();
        self.edges[target.block.as_u32() as usize].push(Edge {
            predecessor,
            arguments,
        });
    }
}

fn label(block: BlockId) -> String {
    format!("bb{}", block.as_u32())
}

const fn int_predicate(predicate: IntPredicate) -> &'static str {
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

/// Only `ne` is true for NaN, so only it uses the unordered form.
const fn float_predicate(predicate: FloatPredicate) -> &'static str {
    match predicate {
        FloatPredicate::Eq => "oeq",
        FloatPredicate::Ne => "une",
        FloatPredicate::Lt => "olt",
        FloatPredicate::Le => "ole",
        FloatPredicate::Gt => "ogt",
        FloatPredicate::Ge => "oge",
    }
}
