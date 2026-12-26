//! Tests of the textual form. Every module here except those that are
//! deliberately malformed must also pass the verifier and survive a round trip
//! through the parser.

use neon_nir::*;

fn assert_prints(module: &Module, expected: &str) {
    if let Err(errors) = verify_module(module) {
        panic!("module does not verify:\n{errors}\n\n{module}");
    }
    assert_eq!(module.to_string(), expected);
    match parse_module(expected) {
        Ok(parsed) => assert_eq!(parsed.to_string(), expected),
        Err(error) => panic!("printed module does not parse: {error}"),
    }
}

#[test]
fn hello_module() {
    let mut main = Function::new("main", Signature::new([], Some(Type::I32)));
    let entry = main.add_block("entry");
    let zero = InstructionKind::Const(Constant::I32(0));
    let result = main.push_value(entry, zero, Type::I32);
    main.set_value_name(result, "result");
    main.set_terminator(entry, TerminatorKind::Return(Some(result)));
    let mut module = Module::new("hello");
    module.add_function(main);

    assert_prints(
        &module,
        "\
module hello

function @main() -> i32 {
entry:
    %result = const.i32 0
    return %result
}
",
    );
}

#[test]
fn loop_with_block_parameters() {
    // Sums the integers from `n` down to 1.
    let mut sum = Function::new("sum", Signature::new([Type::I32], Some(Type::I32)));
    let n = sum.parameters()[0];
    sum.set_value_name(n, "n");
    let entry = sum.add_block("entry");
    let header = sum.add_block("header");
    let body = sum.add_block("body");
    let exit = sum.add_block("exit");
    let i = sum.add_block_parameter(header, Type::I32);
    sum.set_value_name(i, "i");
    let total = sum.add_block_parameter(header, Type::I32);
    sum.set_value_name(total, "total");

    let zero = sum.push_value(entry, InstructionKind::Const(Constant::I32(0)), Type::I32);
    let one = sum.push_value(entry, InstructionKind::Const(Constant::I32(1)), Type::I32);
    sum.set_terminator(
        entry,
        TerminatorKind::Jump(JumpTarget::new(header, [n, zero])),
    );

    let more = InstructionKind::ICmp {
        predicate: IntPredicate::Sgt,
        lhs: i,
        rhs: zero,
    };
    let more = sum.push_value(header, more, Type::Bool);
    sum.set_terminator(
        header,
        TerminatorKind::Branch {
            condition: more,
            then_target: JumpTarget::new(body, []),
            else_target: JumpTarget::new(exit, []),
        },
    );

    let binary = |op, lhs, rhs| InstructionKind::Binary { op, lhs, rhs };
    let next_total = sum.push_value(body, binary(BinaryOp::Add, total, i), Type::I32);
    let next_i = sum.push_value(body, binary(BinaryOp::Sub, i, one), Type::I32);
    sum.push_effect(body, InstructionKind::Safepoint);
    let again = JumpTarget::new(header, [next_i, next_total]);
    sum.set_terminator(body, TerminatorKind::Jump(again));
    sum.set_terminator(exit, TerminatorKind::Return(Some(total)));

    let mut module = Module::new("loops");
    module.add_function(sum);
    assert_prints(
        &module,
        "\
module loops

function @sum(%n: i32) -> i32 {
entry:
    %3 = const.i32 0
    %4 = const.i32 1
    jump header(%n, %3)
header(%i: i32, %total: i32):
    %5 = icmp.sgt %i, %3
    branch %5, body, exit
body:
    %6 = add %total, %i
    %7 = sub %i, %4
    safepoint
    jump header(%7, %6)
exit:
    return %total
}
",
    );
}

#[test]
fn heap_types_calls_and_memory() {
    let mut module = Module::new("heap");
    let point = module.add_heap_type(HeapType::object("Point", [("x", Type::I32)]));
    let points = module.add_heap_type(HeapType::array("Points", Type::Ref(point)));
    module.add_heap_type(HeapType::opaque("Handle"));
    module.add_heap_type(HeapType::object("Empty", []));
    let log = module.add_function(Function::runtime("log", Signature::new([Type::I32], None)));
    let abs = Signature::new([Type::I32], Some(Type::I32));
    let abs = module.add_function(Function::external("abs", abs));

    let mut f = Function::new("f", Signature::new([Type::I32, Type::I64], None));
    let (a, n) = (f.parameters()[0], f.parameters()[1]);
    let b = f.add_block("entry");
    let x = FieldIndex::from_raw(0);
    let array = InstructionKind::NewArray {
        heap_type: points,
        length: n,
    };
    let array = f.push_value(b, array, Type::Ref(points));
    f.push_value(b, InstructionKind::ArrayLength(array), Type::I64);
    let object = f.push_value(b, InstructionKind::NewObject(point), Type::Ref(point));
    f.push_effect(
        b,
        InstructionKind::SetField {
            object,
            field: x,
            value: a,
        },
    );
    f.push_effect(
        b,
        InstructionKind::ArraySet {
            array,
            index: n,
            value: object,
        },
    );
    let element = InstructionKind::ArrayGet { array, index: n };
    let element = f.push_value(b, element, Type::Ref(point));
    let field = InstructionKind::GetField {
        object: element,
        field: x,
    };
    let field = f.push_value(b, field, Type::I32);
    let slot = f.push_value(b, InstructionKind::StackAlloc(Type::I32), Type::Ptr);
    f.push_effect(
        b,
        InstructionKind::Store {
            address: slot,
            value: field,
        },
    );
    let load = InstructionKind::Load {
        ty: Type::I32,
        address: slot,
    };
    let load = f.push_value(b, load, Type::I32);
    let call = InstructionKind::Call {
        callee: abs,
        arguments: vec![load],
    };
    let call = f.push_value(b, call, Type::I32);
    f.push_effect(
        b,
        InstructionKind::RuntimeCall {
            callee: log,
            arguments: vec![call],
        },
    );
    f.set_terminator(b, TerminatorKind::Return(None));
    module.add_function(f);

    assert_prints(
        &module,
        "\
module heap

type $Point = object { x: i32 }
type $Points = array ref $Point
type $Handle = opaque
type $Empty = object {}

runtime function @log(i32) -> void

external function @abs(i32) -> i32

function @f(%0: i32, %1: i64) -> void {
entry:
    %2 = new_array $Points, %1
    %3 = array_length %2
    %4 = new_object $Point
    set_field %4, x, %0
    array_set %2, %1, %4
    %5 = array_get %2, %1
    %6 = get_field %5, x
    %7 = stack_alloc i32
    store %7, %6
    %8 = load i32, %7
    %9 = call @abs(%8)
    runtime_call @log(%9)
    return
}
",
    );
}

#[test]
fn constants_are_lossless() {
    let mut module = Module::new("constants");
    let handle = module.add_heap_type(HeapType::opaque("Handle"));
    let mut f = Function::new("f", Signature::new([], None));
    let b = f.add_block("entry");
    for constant in [
        Constant::Bool(true),
        Constant::I8(i8::MIN),
        Constant::I16(-1),
        Constant::I64(i64::MAX),
        Constant::F32(0.1),
        Constant::F64(-0.0),
        Constant::F64(f64::NEG_INFINITY),
        Constant::F32(f32::from_bits(0xffc0_0001)),
        Constant::F64(f64::from_bits(0x7ff8_0000_0000_0000)),
        Constant::NullPtr,
        Constant::NullRef(handle),
    ] {
        f.push_value(b, InstructionKind::Const(constant), constant.ty());
    }
    f.set_terminator(b, TerminatorKind::Unreachable);
    module.add_function(f);
    assert_prints(
        &module,
        "\
module constants

type $Handle = opaque

function @f() -> void {
entry:
    %0 = const.bool true
    %1 = const.i8 -128
    %2 = const.i16 -1
    %3 = const.i64 9223372036854775807
    %4 = const.f32 0.1
    %5 = const.f64 -0.0
    %6 = const.f64 -inf
    %7 = const.f32 nan:0xffc00001
    %8 = const.f64 nan:0x7ff8000000000000
    %9 = const.ptr null
    %10 = const.ref $Handle null
    unreachable
}
",
    );
}

#[test]
fn metadata_and_locations() {
    let mut module = Module::new("meta");
    module.metadata.producer = Some("test \"frontend\"".to_owned());
    let file = module.metadata.add_source_file("dir\\main.src");
    let location = Some(SourceLocation {
        file,
        line: 3,
        column: 5,
    });
    let mut f = Function::new("f", Signature::new([], None));
    let b = f.add_block("entry");
    f.push_instruction(
        b,
        Instruction {
            result: None,
            kind: InstructionKind::Safepoint,
            location,
        },
    );
    f.set_terminator(
        b,
        Terminator {
            kind: TerminatorKind::Return(None),
            location,
        },
    );
    module.add_function(f);
    assert_prints(
        &module,
        r#"module meta
producer "test \"frontend\""
source 0 "dir\\main.src"

function @f() -> void {
entry:
    safepoint loc(0:3:5)
    return loc(0:3:5)
}
"#,
    );
}

#[test]
fn ambiguous_names_are_disambiguated_and_odd_names_quoted() {
    let mut f = Function::new("operator +", Signature::new([Type::I32; 5], None));
    let parameters = f.parameters().to_vec();
    // `%3` must stay distinct from the unnamed value with index 3.
    for (parameter, name) in parameters.iter().zip(["x", "x", "3"]) {
        f.set_value_name(*parameter, name);
    }
    f.set_value_name(parameters[4], "x.1");
    let first = f.add_block("b");
    let second = f.add_block("b");
    f.set_terminator(first, TerminatorKind::Jump(JumpTarget::new(second, [])));
    f.set_terminator(second, TerminatorKind::Return(None));
    let mut module = Module::new("names");
    module.add_function(f);
    assert_prints(
        &module,
        r#"module names

function @"operator +"(%x: i32, %x.1: i32, %"3": i32, %3: i32, %x.1.4: i32) -> void {
b:
    jump b.1
b.1:
    return
}
"#,
    );
}

#[test]
fn malformed_modules_still_print() {
    let mut module = Module::new("bad");
    module.metadata.version = NirVersion { major: 9, minor: 0 };
    let mut f = Function::new("f", Signature::new([Type::I32], None));
    let parameter = f.parameters()[0];
    let b = f.add_block("entry");
    f.push_effect(b, InstructionKind::NewObject(HeapTypeId::from_raw(4)));
    f.push_effect(
        b,
        InstructionKind::Call {
            callee: FunctionId::from_raw(5),
            arguments: vec![ValueId::from_raw(6)],
        },
    );
    f.push_effect(
        b,
        InstructionKind::GetField {
            object: parameter,
            field: FieldIndex::from_raw(7),
        },
    );
    let other = f.add_block("other");
    let nowhere = JumpTarget::new(BlockId::from_raw(8), []);
    f.set_terminator(other, TerminatorKind::Jump(nowhere));
    module.add_function(f);

    assert!(verify_module(&module).is_err());
    assert_eq!(
        module.to_string(),
        "\
module bad
nir_version 9.0

function @f(%0: i32) -> void {
entry:
    new_object <unknown $4>
    call <unknown @5>(<unknown %6>)
    get_field %0, <unknown #7>
    <missing terminator>
other:
    jump <unknown bb8>
}
"
    );
}
