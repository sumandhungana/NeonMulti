//! Tests that the verifier accepts valid IR and pinpoints invalid IR.

use neon_nir::VerifyErrorKind as E;
use neon_nir::*;

const I32: Type = Type::I32;

fn constant(value: i32) -> InstructionKind {
    InstructionKind::Const(Constant::I32(value))
}

fn binary(op: BinaryOp, lhs: ValueId, rhs: ValueId) -> InstructionKind {
    InstructionKind::Binary { op, lhs, rhs }
}

fn jump(block: BlockId, arguments: impl IntoIterator<Item = ValueId>) -> TerminatorKind {
    TerminatorKind::Jump(JumpTarget::new(block, arguments))
}

fn branch(condition: ValueId, then_block: BlockId, else_block: BlockId) -> TerminatorKind {
    TerminatorKind::Branch {
        condition,
        then_target: JumpTarget::new(then_block, []),
        else_target: JumpTarget::new(else_block, []),
    }
}

/// A function with one block, returning nothing.
fn single_block(parameters: impl IntoIterator<Item = Type>) -> (Function, BlockId) {
    let mut function = Function::new("f", Signature::new(parameters, None));
    let block = function.add_block("entry");
    function.set_terminator(block, TerminatorKind::Return(None));
    (function, block)
}

fn errors_in(module: &Module) -> Vec<VerifyErrorKind> {
    match verify_module(module) {
        Ok(()) => Vec::new(),
        Err(errors) => errors.as_slice().iter().map(|e| e.kind.clone()).collect(),
    }
}

fn errors_of(function: Function) -> Vec<VerifyErrorKind> {
    let mut module = Module::new("test");
    module.add_function(function);
    errors_in(&module)
}

// Modules

#[test]
fn accepts_empty_module() {
    assert_eq!(errors_in(&Module::new("empty")), []);
}

#[test]
fn rejects_unsupported_versions() {
    for version in [
        NirVersion { major: 1, minor: 0 },
        NirVersion {
            major: 0,
            minor: NirVersion::CURRENT.minor + 1,
        },
    ] {
        let mut module = Module::new("m");
        module.metadata.version = version;
        assert_eq!(errors_in(&module), [E::UnsupportedVersion(version)]);
    }
}

#[test]
fn rejects_empty_and_duplicate_names() {
    let mut module = Module::new("");
    module.add_heap_type(HeapType::opaque("T"));
    module.add_heap_type(HeapType::object("T", [("a", I32), ("a", I32), ("", I32)]));
    module.add_function(Function::external("g", Signature::new([], None)));
    module.add_function(Function::external("g", Signature::new([], None)));
    assert_eq!(
        errors_in(&module),
        [
            E::EmptyName,
            E::DuplicateHeapTypeName("T".into()),
            E::DuplicateFieldName("a".into()),
            E::EmptyName,
            E::DuplicateFunctionName("g".into()),
        ]
    );
}

#[test]
fn rejects_unknown_heap_types_wherever_types_occur() {
    let unknown = HeapTypeId::from_raw(9);
    let ty = Type::Ref(unknown);
    let mut module = Module::new("m");
    module.add_heap_type(HeapType::object("O", [("f", ty)]));
    module.add_heap_type(HeapType::array("A", ty));
    module.add_function(Function::external("g", Signature::new([ty], Some(ty))));
    assert_eq!(errors_in(&module), vec![E::UnknownHeapType(unknown); 4]);
}

#[test]
fn accepts_recursive_heap_types() {
    let mut module = Module::new("m");
    let node = module.add_heap_type(HeapType::opaque("Node"));
    *module.heap_type_mut(node).unwrap() = HeapType::object("Node", [("next", Type::Ref(node))]);
    assert_eq!(errors_in(&module), []);
}

// Function structure

#[test]
fn rejects_bodies_that_contradict_the_function_kind() {
    let signature = Signature::new([], None);
    assert_eq!(
        errors_of(Function::new("f", signature.clone())),
        [E::MissingBody]
    );
    let mut external = Function::external("f", signature);
    let block = external.add_block("entry");
    external.set_terminator(block, TerminatorKind::Return(None));
    assert_eq!(errors_of(external), [E::UnexpectedBody]);
}

#[test]
fn rejects_missing_terminator() {
    let mut f = Function::new("f", Signature::new([], None));
    f.add_block("entry");
    assert_eq!(errors_of(f), [E::MissingTerminator]);
}

#[test]
fn rejects_entry_block_parameters_and_predecessors() {
    let (mut f, entry) = single_block([]);
    f.add_block_parameter(entry, I32);
    assert_eq!(errors_of(f), [E::EntryBlockHasParameters]);

    let (mut f, entry) = single_block([]);
    f.set_terminator(entry, jump(entry, []));
    assert_eq!(errors_of(f), [E::JumpToEntryBlock]);
}

#[test]
fn rejects_unknown_source_file() {
    let (mut f, entry) = single_block([]);
    let file = SourceFileId::from_raw(0);
    let location = Some(SourceLocation {
        file,
        line: 1,
        column: 1,
    });
    let kind = TerminatorKind::Return(None);
    f.set_terminator(entry, Terminator { kind, location });
    assert_eq!(errors_of(f), [E::UnknownSourceFile(file)]);
}

// SSA

#[test]
fn rejects_multiple_definitions() {
    let (mut f, entry) = single_block([]);
    let value = f.push_value(entry, constant(1), I32);
    let again = Instruction {
        result: Some(value),
        kind: constant(2),
        location: None,
    };
    f.push_instruction(entry, again);
    assert_eq!(errors_of(f), [E::MultipleDefinitions(value)]);
}

#[test]
fn rejects_unknown_and_undefined_values() {
    let (mut f, entry) = single_block([]);
    let undefined = f.add_value(I32);
    let unknown = ValueId::from_raw(99);
    f.push_value(entry, binary(BinaryOp::Add, undefined, unknown), I32);
    assert_eq!(
        errors_of(f),
        [E::UndefinedValue(undefined), E::UnknownValue(unknown)]
    );
}

#[test]
fn rejects_use_before_definition_in_the_same_block() {
    let (mut f, entry) = single_block([]);
    let later = f.add_value(I32);
    f.push_value(entry, binary(BinaryOp::Add, later, later), I32);
    f.push_instruction(
        entry,
        Instruction {
            result: Some(later),
            kind: constant(1),
            location: None,
        },
    );
    assert_eq!(errors_of(f), vec![E::UseNotDominated(later); 2]);
}

#[test]
fn rejects_instruction_using_its_own_result() {
    let (mut f, entry) = single_block([I32]);
    let parameter = f.parameters()[0];
    let own = f.add_value(I32);
    f.push_instruction(
        entry,
        Instruction {
            result: Some(own),
            kind: binary(BinaryOp::Add, parameter, own),
            location: None,
        },
    );
    assert_eq!(errors_of(f), [E::UseNotDominated(own)]);
}

/// Branches to two arms that meet in a join block.
fn diamond() -> (Function, [BlockId; 4]) {
    let mut f = Function::new("f", Signature::new([Type::Bool], Some(I32)));
    let condition = f.parameters()[0];
    let blocks = ["entry", "left", "right", "join"].map(|name| f.add_block(name));
    f.set_terminator(blocks[0], branch(condition, blocks[1], blocks[2]));
    (f, blocks)
}

#[test]
fn rejects_use_of_value_from_one_arm_after_the_join() {
    let (mut f, [_, left, right, join]) = diamond();
    let value = f.push_value(left, constant(1), I32);
    f.set_terminator(left, jump(join, []));
    f.set_terminator(right, jump(join, []));
    f.set_terminator(join, TerminatorKind::Return(Some(value)));
    assert_eq!(errors_of(f), [E::UseNotDominated(value)]);
}

#[test]
fn accepts_values_merged_through_block_parameters() {
    let (mut f, [_, left, right, join]) = diamond();
    let merged = f.add_block_parameter(join, I32);
    let one = f.push_value(left, constant(1), I32);
    let two = f.push_value(right, constant(2), I32);
    f.set_terminator(left, jump(join, [one]));
    f.set_terminator(right, jump(join, [two]));
    f.set_terminator(join, TerminatorKind::Return(Some(merged)));
    assert_eq!(errors_of(f), []);
}

#[test]
fn unreachable_blocks_are_exempt_from_dominance_but_not_types() {
    let (mut f, _) = single_block([]);
    let dead = f.add_block("dead");
    let other = f.add_block("other");
    let value = f.push_value(dead, constant(1), I32);
    f.set_terminator(dead, TerminatorKind::Return(None));
    f.push_value(other, binary(BinaryOp::Add, value, value), I32);
    f.push_value(other, binary(BinaryOp::FAdd, value, value), I32);
    f.set_terminator(other, TerminatorKind::Return(None));
    assert_eq!(errors_of(f), [E::InvalidOperandType { value, found: I32 }]);
}

#[test]
fn rejects_reachable_use_of_value_from_unreachable_block() {
    let mut f = Function::new("f", Signature::new([], Some(I32)));
    let entry = f.add_block("entry");
    let dead = f.add_block("dead");
    let value = f.push_value(dead, constant(1), I32);
    f.set_terminator(dead, TerminatorKind::Return(Some(value)));
    f.set_terminator(entry, TerminatorKind::Return(Some(value)));
    assert_eq!(errors_of(f), [E::UseNotDominated(value)]);
}

// Terminators

#[test]
fn rejects_jump_argument_mismatches() {
    let (mut f, entry) = single_block([I32, Type::F32]);
    let (int, float) = (f.parameters()[0], f.parameters()[1]);
    let next = f.add_block("next");
    f.add_block_parameter(next, I32);
    f.set_terminator(next, TerminatorKind::Return(None));

    let mut wrong_type = f.clone();
    wrong_type.set_terminator(entry, jump(next, [float]));
    assert_eq!(
        errors_of(wrong_type),
        [E::TypeMismatch {
            value: float,
            expected: I32,
            found: Type::F32
        }]
    );

    f.set_terminator(entry, jump(next, [int, int]));
    assert_eq!(
        errors_of(f),
        [E::ArgumentCountMismatch {
            expected: 1,
            found: 2
        }]
    );
}

#[test]
fn rejects_unknown_target_and_non_bool_condition() {
    let (mut f, entry) = single_block([I32]);
    let value = f.parameters()[0];
    let unknown = BlockId::from_raw(7);
    let next = f.add_block("next");
    f.set_terminator(next, TerminatorKind::Return(None));
    f.set_terminator(entry, branch(value, next, unknown));
    assert_eq!(
        errors_of(f),
        [
            E::TypeMismatch {
                value,
                expected: Type::Bool,
                found: I32
            },
            E::UnknownBlock(unknown)
        ]
    );
}

#[test]
fn rejects_return_that_contradicts_the_signature() {
    let (mut f, entry) = single_block([I32]);
    let value = f.parameters()[0];
    f.set_terminator(entry, TerminatorKind::Return(Some(value)));
    assert_eq!(errors_of(f), [E::ReturnMismatch { expected: None }]);

    let mut f = Function::new("f", Signature::new([I32], Some(Type::I64)));
    let entry = f.add_block("entry");
    f.set_terminator(entry, TerminatorKind::Return(None));
    let expected = Some(Type::I64);
    assert_eq!(errors_of(f.clone()), [E::ReturnMismatch { expected }]);
    f.set_terminator(entry, TerminatorKind::Return(Some(value)));
    assert_eq!(
        errors_of(f),
        [E::TypeMismatch {
            value,
            expected: Type::I64,
            found: I32
        }]
    );
}

// Instructions

#[test]
fn checks_operand_types_of_arithmetic_and_comparisons() {
    let (f, entry) = single_block([I32, Type::I64, Type::F64, Type::Bool, Type::Ptr]);
    let p = f.parameters().to_vec();
    let check = |kind, ty| {
        let mut f = f.clone();
        f.push_value(entry, kind, ty);
        errors_of(f)
    };
    let icmp = |predicate, lhs, rhs| InstructionKind::ICmp {
        predicate,
        lhs,
        rhs,
    };
    let fcmp = |lhs, rhs| InstructionKind::FCmp {
        predicate: FloatPredicate::Lt,
        lhs,
        rhs,
    };
    let invalid = |value, found| vec![E::InvalidOperandType { value, found }];

    assert_eq!(check(binary(BinaryOp::Shl, p[0], p[0]), I32), []);
    assert_eq!(check(binary(BinaryOp::Xor, p[3], p[3]), Type::Bool), []);
    assert_eq!(check(InstructionKind::FNeg(p[2]), Type::F64), []);
    assert_eq!(check(icmp(IntPredicate::Eq, p[4], p[4]), Type::Bool), []);
    assert_eq!(check(fcmp(p[2], p[2]), Type::Bool), []);

    assert_eq!(
        check(binary(BinaryOp::Add, p[0], p[1]), I32),
        [E::TypeMismatch {
            value: p[1],
            expected: I32,
            found: Type::I64
        }]
    );
    assert_eq!(
        check(binary(BinaryOp::Add, p[3], p[3]), Type::Bool),
        invalid(p[3], Type::Bool)
    );
    assert_eq!(check(InstructionKind::FNeg(p[0]), I32), invalid(p[0], I32));
    assert_eq!(
        check(icmp(IntPredicate::Ult, p[4], p[4]), Type::Bool),
        invalid(p[4], Type::Ptr)
    );
    assert_eq!(
        check(icmp(IntPredicate::Eq, p[2], p[2]), Type::Bool),
        invalid(p[2], Type::F64)
    );
    assert_eq!(check(fcmp(p[0], p[0]), Type::Bool), invalid(p[0], I32));
}

#[test]
fn rejects_conversions_between_unsuitable_types() {
    use ConvertOp::*;
    for (op, from, to) in [
        (SExt, Type::I32, Type::I32),
        (SExt, Type::Bool, Type::I32),
        (ZExt, Type::I64, Type::I32),
        (Trunc, Type::I8, Type::I16),
        (Trunc, Type::I8, Type::Bool),
        (SiToFp, Type::Ptr, Type::F64),
        (UiToFp, Type::Bool, Type::F64),
        (FpToSi, Type::F64, Type::Ptr),
        (FpToUi, Type::I64, Type::I64),
        (FpExt, Type::F64, Type::F32),
        (FpTrunc, Type::F32, Type::F64),
    ] {
        let (mut f, entry) = single_block([from]);
        let operand = f.parameters()[0];
        f.push_value(
            entry,
            InstructionKind::Convert {
                op,
                ty: to,
                operand,
            },
            to,
        );
        assert_eq!(errors_of(f), [E::InvalidConversion { from, to }]);
    }
}

#[test]
fn rejects_unknown_and_duplicate_data() {
    let mut module = Module::new("m");
    module.add_data("d", *b"x");
    module.add_data("d", *b"y");
    let unknown = DataId::from_raw(2);
    let (mut f, entry) = single_block([]);
    f.push_value(entry, InstructionKind::DataAddress(unknown), Type::Ptr);
    module.add_function(f);
    assert_eq!(
        errors_in(&module),
        [E::DuplicateDataName("d".into()), E::UnknownData(unknown)]
    );
}

#[test]
fn rejects_misused_globals() {
    let mut module = Module::new("m");
    let global = module.add_global("g", Constant::I64(0));
    module.add_global("g", Constant::I64(1));
    let unknown = GlobalId::from_raw(2);
    let (mut f, entry) = single_block([I32]);
    let value = f.parameters()[0];
    f.push_value(entry, InstructionKind::GetGlobal(global), I32);
    f.push_effect(entry, InstructionKind::SetGlobal { global, value });
    f.push_value(entry, InstructionKind::GetGlobal(unknown), I32);
    module.add_function(f);
    assert_eq!(
        errors_in(&module),
        [
            E::DuplicateGlobalName("g".into()),
            E::ResultMismatch {
                expected: Some(Type::I64),
                found: Some(I32)
            },
            E::TypeMismatch {
                value,
                expected: Type::I64,
                found: I32
            },
            E::UnknownGlobal(unknown),
        ]
    );
}

#[test]
fn checks_constant_arrays() {
    let mut module = Module::new("m");
    let shorts = module.add_heap_type(HeapType::array("S", Type::I16));
    let bools = module.add_heap_type(HeapType::array("B", Type::Bool));
    let opaque = module.add_heap_type(HeapType::opaque("O"));
    let even = module.add_data("even", *b"abcd");
    let odd = module.add_data("odd", *b"abc");
    let (mut f, entry) = single_block([]);
    for (heap_type, data) in [(shorts, even), (shorts, odd), (bools, even), (opaque, even)] {
        let kind = InstructionKind::DataArray { heap_type, data };
        f.push_value(entry, kind, Type::Ref(heap_type));
    }
    module.add_function(f);
    assert_eq!(
        errors_in(&module),
        [
            E::InvalidArrayData(odd),
            E::InvalidArrayData(even),
            E::NotAnArrayType(opaque)
        ]
    );
}

#[test]
fn arrays_only_extend_arrays_with_the_same_elements() {
    let mut module = Module::new("m");
    let id = HeapTypeId::from_raw;
    module.add_heap_type(HeapType::array("A", I32));
    module.add_heap_type(HeapType::array("B", I32).extends([id(0)]));
    module.add_heap_type(HeapType::array("C", Type::I64).extends([id(0)]));
    module.add_heap_type(HeapType::opaque("D").extends([id(0)]));
    assert_eq!(
        errors_in(&module),
        [E::InvalidSupertype(id(0)), E::InvalidSupertype(id(0))]
    );
}

#[test]
fn rejects_invalid_supertypes() {
    let mut module = Module::new("m");
    let id = HeapTypeId::from_raw;
    module.add_heap_type(HeapType::object("A", [("x", I32)]).extends([id(1)]));
    module.add_heap_type(HeapType::object("B", [("x", I32)]).extends([id(0)]));
    module.add_heap_type(HeapType::object("C", [("y", I32)]).extends([id(3)]));
    module.add_heap_type(HeapType::object("D", [("x", I32)]).extends([id(9)]));
    module.add_heap_type(HeapType::array("E", I32).extends([id(3)]));
    assert_eq!(
        errors_in(&module),
        [
            E::InvalidSupertype(id(1)),
            E::InvalidSupertype(id(0)),
            E::InvalidSupertype(id(3)),
            E::UnknownHeapType(id(9)),
            E::InvalidSupertype(id(3)),
        ]
    );
}

#[test]
fn rejects_wrong_missing_and_superfluous_results() {
    let (mut f, entry) = single_block([]);
    f.push_value(entry, constant(0), Type::I64);
    f.push_effect(entry, constant(0));
    f.push_value(entry, InstructionKind::Safepoint, I32);
    assert_eq!(
        errors_of(f),
        [
            E::ResultMismatch {
                expected: Some(I32),
                found: Some(Type::I64)
            },
            E::ResultMismatch {
                expected: Some(I32),
                found: None
            },
            E::ResultMismatch {
                expected: None,
                found: Some(I32)
            },
        ]
    );
}

#[test]
fn checks_calls() {
    let mut module = Module::new("m");
    let signature = Signature::new([I32], None);
    let external = module.add_function(Function::external("ext", signature.clone()));
    let runtime = module.add_function(Function::runtime("rt", signature));
    let unknown = FunctionId::from_raw(50);

    let (mut f, entry) = single_block([I32]);
    let arguments = vec![f.parameters()[0]];
    for callee in [external, runtime, unknown] {
        let arguments = arguments.clone();
        f.push_effect(entry, InstructionKind::Call { callee, arguments });
    }
    for callee in [external, runtime] {
        let arguments = arguments.clone();
        f.push_effect(entry, InstructionKind::RuntimeCall { callee, arguments });
    }
    let arguments = Vec::new();
    let callee = external;
    f.push_effect(entry, InstructionKind::Call { callee, arguments });
    module.add_function(f);

    assert_eq!(
        errors_in(&module),
        [
            E::WrongCallKind(runtime),
            E::UnknownFunction(unknown),
            E::WrongCallKind(external),
            E::ArgumentCountMismatch {
                expected: 1,
                found: 0
            },
        ]
    );
}

#[test]
fn accepts_recursion() {
    let mut module = Module::new("m");
    let callee = module.add_function(Function::new("f", Signature::new([], None)));
    let f = module.function_mut(callee).unwrap();
    let entry = f.add_block("entry");
    let arguments = Vec::new();
    f.push_effect(entry, InstructionKind::Call { callee, arguments });
    f.set_terminator(entry, TerminatorKind::Return(None));
    assert_eq!(errors_in(&module), []);
}

#[test]
fn keeps_managed_references_out_of_native_memory() {
    let mut module = Module::new("m");
    let handle = module.add_heap_type(HeapType::opaque("Handle"));
    let ty = Type::Ref(handle);
    let (mut f, entry) = single_block([ty, Type::Ptr]);
    let (reference, address) = (f.parameters()[0], f.parameters()[1]);
    f.push_value(entry, InstructionKind::StackAlloc(ty), Type::Ptr);
    f.push_value(entry, InstructionKind::Load { ty, address }, ty);
    let value = reference;
    f.push_effect(entry, InstructionKind::Store { address, value });
    // A reference is not an address either.
    let address = reference;
    f.push_value(entry, InstructionKind::Load { ty: I32, address }, I32);
    module.add_function(f);

    let managed = E::ManagedReferenceInNativeMemory(handle);
    assert_eq!(
        errors_in(&module),
        [
            managed.clone(),
            managed.clone(),
            managed,
            E::TypeMismatch {
                value: reference,
                expected: Type::Ptr,
                found: ty
            },
        ]
    );
}

#[test]
fn checks_object_and_array_operations() {
    let mut module = Module::new("m");
    let object_type = module.add_heap_type(HeapType::object("O", [("x", I32)]));
    let array_type = module.add_heap_type(HeapType::array("A", Type::F64));
    let (mut f, entry) = single_block([Type::Ref(object_type), Type::Ref(array_type), I32]);
    let (object, array, int) = (f.parameters()[0], f.parameters()[1], f.parameters()[2]);
    let first = FieldIndex::from_raw(0);
    let second = FieldIndex::from_raw(1);

    let get = |object, field| InstructionKind::GetField { object, field };
    f.push_value(entry, get(object, first), I32);
    f.push_value(entry, get(object, second), I32);
    f.push_value(entry, get(array, first), I32);
    f.push_value(entry, get(int, first), I32);
    f.push_value(entry, InstructionKind::ArrayLength(object), Type::I64);
    f.push_effect(
        entry,
        InstructionKind::ArraySet {
            array,
            index: int,
            value: int,
        },
    );
    f.push_effect(
        entry,
        InstructionKind::SetField {
            object,
            field: first,
            value: array,
        },
    );
    let new_object = InstructionKind::NewObject(array_type);
    f.push_value(entry, new_object, Type::Ref(array_type));
    let new_array = InstructionKind::NewArray {
        heap_type: object_type,
        length: int,
    };
    f.push_value(entry, new_array, Type::Ref(object_type));
    module.add_function(f);

    let mismatch = |value, expected, found| E::TypeMismatch {
        value,
        expected,
        found,
    };
    assert_eq!(
        errors_in(&module),
        [
            E::UnknownField {
                heap_type: object_type,
                field: second
            },
            E::NotAnObjectType(array_type),
            E::InvalidOperandType {
                value: int,
                found: I32
            },
            E::NotAnArrayType(object_type),
            mismatch(int, Type::I64, I32),
            mismatch(int, Type::F64, I32),
            mismatch(array, I32, Type::Ref(array_type)),
            E::NotAnObjectType(array_type),
            mismatch(int, Type::I64, I32),
            E::NotAnArrayType(object_type),
        ]
    );
}

// Reporting

#[test]
fn errors_say_where_they_occurred() {
    let (mut f, entry) = single_block([]);
    f.push_value(entry, constant(0), I32);
    f.push_value(entry, constant(0), Type::I64);
    let mut module = Module::new("m");
    module.add_function(f);
    let errors = verify_module(&module).unwrap_err();
    let [error] = errors.as_slice() else {
        panic!("expected one error, found:\n{errors}");
    };
    assert_eq!(error.function.as_deref(), Some("f"));
    assert_eq!(error.block, Some(entry));
    assert_eq!(error.instruction, Some(1));
    assert_eq!(
        errors.to_string(),
        "function `f`, bb0, instruction 1: \
         instruction produces i32, but its result is declared as i64"
    );
}
