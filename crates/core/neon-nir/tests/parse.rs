//! Tests of the text parser. `tests/print.rs` additionally checks that every
//! module it prints is read back unchanged.

use neon_nir::ParseErrorKind as E;
use neon_nir::*;

fn parse(text: &str) -> Module {
    parse_module(text).unwrap_or_else(|error| panic!("{error}\n\n{text}"))
}

/// Wraps instructions in a function that has a parameter of each common type.
fn body(lines: &str) -> String {
    format!(
        "module m
type $O = object {{ x: i32, next: ref $O }}
type $A = array f64
external function @void() -> void
function @f(%i: i32, %l: i64, %d: f64, %o: ref $O, %a: ref $A) -> void {{
entry:
{lines}
}}
"
    )
}

/// The error in a module, as its kind and the offending rest of the line.
fn error_in(text: &str) -> (ParseErrorKind, String) {
    let error = parse_module(text).expect_err(text);
    let line = text.lines().nth(error.line - 1).unwrap_or_default();
    (error.kind, line.chars().skip(error.column - 1).collect())
}

fn assert_error(text: &str, kind: ParseErrorKind, rest_of_line: &str) {
    assert_eq!(
        error_in(text),
        (kind, rest_of_line.to_owned()),
        "in:\n{text}"
    );
}

fn expected(expected: &'static str, found: &str) -> ParseErrorKind {
    let found = found.to_owned();
    E::Expected { expected, found }
}

const EVERYTHING: &str = r#"module "every thing"
producer "p \u{7} \" \\"
source 0 "a.src"

type $List = array ref $"odd name"
type $"odd name" = object { "a b": i32, next: ref $"odd name" }

runtime function @log(i32) -> void

function @f(%x: i32, %1: bool) -> i32 {
entry:
    %2 = call @g(%x)
    branch %1, bb1(%2), "last one"
bb1(%y: i32):
    %4 = const.ref $"odd name" null
    %5 = get_field %4, next loc(0:1:2)
    set_field %5, "a b", %y
    runtime_call @log(%y)
    return %y
"last one":
    unreachable loc(0:3:4)
}

function @g(%0: i32) -> i32 {
entry:
    return %0
}
"#;

#[test]
fn round_trips_a_module_with_forward_references() {
    let module = parse(EVERYTHING);
    verify_module(&module).unwrap();
    assert_eq!(module.to_string(), EVERYTHING);
    assert_eq!(parse(&module.to_string()), module);
}

#[test]
fn round_trips_every_operator() {
    let int = "add sub mul sdiv udiv srem urem and or xor shl ashr lshr \
               icmp.eq icmp.ne icmp.slt icmp.sle icmp.sgt icmp.sge icmp.ult icmp.ule icmp.ugt \
               icmp.uge";
    let float = "fadd fsub fmul fdiv frem fcmp.eq fcmp.ne fcmp.lt fcmp.le fcmp.gt fcmp.ge";
    let mut text = "module m\n\nfunction @f(%i: i32, %d: f64) -> void {\nentry:\n".to_owned();
    let operators = int.split_whitespace().map(|op| (op, "%i"));
    let operators = operators.chain(float.split_whitespace().map(|op| (op, "%d")));
    for (index, (op, operand)) in operators.enumerate() {
        text += &format!("    %{} = {op} {operand}, {operand}\n", index + 2);
    }
    text += "    %36 = fneg %d\n    return\n}\n";
    let module = parse(&text);
    verify_module(&module).unwrap();
    assert_eq!(module.to_string(), text);
}

#[test]
fn round_trips_conversions_and_data() {
    let text = r#"module m

data &hello = "Hello\u{a}"
data &"raw bytes" = hex "00ff"

function @f(%b: bool, %i: i32, %d: f64) -> void {
entry:
    %3 = zext i8, %b
    %4 = sext i64, %i
    %5 = trunc i16, %i
    %6 = si_to_fp f32, %4
    %7 = fp_to_si i64, %d
    %8 = fp_ext f64, %6
    %9 = fp_trunc f32, %d
    %10 = ui_to_fp f64, %3
    %11 = fp_to_ui i16, %8
    %12 = data_address &"raw bytes"
    return
}
"#;
    let module = parse(text);
    verify_module(&module).unwrap();
    assert_eq!(module.to_string(), text);
    assert_eq!(module.all_data()[0].bytes, b"Hello\n");
    assert_eq!(module.all_data()[1].bytes, [0x00, 0xff]);

    let text = "module m\ndata &x = hex \"0g\"";
    assert_error(text, E::InvalidNumber("0g".into()), "\"0g\"");
    let text = body("%x = data_address &nothing\nreturn");
    assert_error(&text, E::Undefined("&nothing".into()), "&nothing");
}

#[test]
fn round_trips_constant_arrays() {
    let text = "module m\n\ntype $S = array i16\n\ndata &d = \"abcd\"\n\n\
                function @f() -> ref $S {\nentry:\n    %0 = data_array $S, &d\n    return %0\n}\n";
    let module = parse(text);
    verify_module(&module).unwrap();
    assert_eq!(module.to_string(), text);
}

#[test]
fn round_trips_type_information() {
    let text = "\
module m

type $Any = object {}
type $Named = opaque extends $Any
type $Animal = object { age: i32 } extends $Any
type $Dog = object { age: i32, name: ref $Text } extends $Animal, $Named
type $Text = array i16 extends $Any

function @f(%x: ref $Any) -> ref $Dog {
entry:
    %1 = type_of %x
    %2 = type_index $Dog
    %3 = instance_of $Named, %x
    %4 = cast $Dog, %x
    return %4
}
";
    let module = parse(text);
    verify_module(&module).unwrap();
    assert_eq!(module.to_string(), text);
    let id = HeapTypeId::from_raw;
    assert!(module.is_subtype(id(3), id(0)) && module.is_subtype(id(3), id(1)));
    assert!(!module.is_subtype(id(2), id(3)) && !module.is_subtype(id(4), id(1)));
}

#[test]
fn round_trips_globals() {
    let text = r#"module m

type $T = opaque

global !count = const.i32 -5
global !"odd name" = const.ref $T null

function @f() -> i32 {
entry:
    %0 = get_global !count
    %1 = get_global !"odd name"
    set_global !"odd name", %1
    return %0
}
"#;
    let module = parse(text);
    verify_module(&module).unwrap();
    assert_eq!(module.to_string(), text);

    let text = body("%x = get_global !nothing\nreturn");
    assert_error(&text, E::Undefined("!nothing".into()), "!nothing");
    let text = "module m\nglobal !x = 5";
    assert_error(text, expected("a constant", "`5`"), "5");
}

#[test]
fn accepts_comments_blank_lines_and_windows_line_endings() {
    let text = "; leading\r\n\r\nmodule m ; trailing\r\nfunction @f() -> void {\r\n\r\nb:\r\n\
                ; inside\r\nreturn\r\n}";
    let printed = "module m\n\nfunction @f() -> void {\nb:\n    return\n}\n";
    assert_eq!(parse(text).to_string(), printed);
}

#[test]
fn infers_types_through_blocks_written_out_of_order() {
    let text = "module m
type $O = object { x: i64 }
function @f() -> i64 {
entry:
    jump first
second:
    %sum = add %x, %x
    return %sum
first:
    %o = new_object $O
    %x = get_field %o, x
    jump second
}
";
    let module = parse(text);
    verify_module(&module).unwrap();
    let types: Vec<Type> = module.functions()[0]
        .values()
        .iter()
        .map(|v| v.ty)
        .collect();
    let object = Type::Ref(HeapTypeId::from_raw(0));
    assert_eq!(types, [Type::I64, object, Type::I64]);
}

#[test]
fn long_type_dependencies_do_not_overflow_the_stack() {
    let mut text = "module m\nfunction @f(%0: i32) -> void {\nb:\n".to_owned();
    // Written backwards, so that every type depends on a later line.
    for index in (1..50_000).rev() {
        text += &format!("%{index} = add %{}, %0\n", index - 1);
    }
    text += "return\n}\n";
    assert_eq!(parse(&text).functions()[0].values().len(), 50_000);
}

#[test]
fn values_keep_their_numbers_unless_there_are_gaps() {
    let number_of = |label: &str| {
        let module = parse(&format!(
            "module m\nfunction @f(%p: i32) -> i32 {{\nb:\n%a = const.i32 1\n\
             {label} = const.i32 2\nreturn {label}\n}}\n"
        ));
        verify_module(&module).unwrap();
        module.functions()[0].blocks()[0].instructions[1].result
    };
    assert_eq!(number_of("%1"), Some(ValueId::from_raw(1)));
    assert_eq!(number_of("%2"), Some(ValueId::from_raw(2)));
    // Taken by the parameter, and beyond the number of values.
    assert_eq!(number_of("%0"), Some(ValueId::from_raw(2)));
    assert_eq!(number_of("%4294967295"), Some(ValueId::from_raw(2)));
}

#[test]
fn leaves_semantic_errors_to_the_verifier() {
    let module = parse(&body("%x = add %i, %l\nreturn %x"));
    assert_eq!(verify_module(&module).unwrap_err().as_slice().len(), 2);
}

#[test]
fn reports_lexical_errors() {
    assert_error("module m\n  !", E::UnexpectedCharacter('!'), "!");
    assert_error("module m\n  ?", E::UnexpectedCharacter('?'), "?");
    assert_error("module \"m\n", E::UnterminatedString, "\"m");
    assert_error(r#"module "a\n""#, E::InvalidEscape, r#"\n""#);
    assert_error(r#"module "a\u{d800}""#, E::InvalidEscape, r#"\u{d800}""#);
    assert_error(&body("return %"), E::UnexpectedCharacter('%'), "%");
}

#[test]
fn reports_module_level_errors() {
    assert_error("", expected("`module`", "end of input"), "");
    assert_error(
        "module m\nhello",
        expected("a type, data, global or function declaration", "`hello`"),
        "hello",
    );
    let version = NirVersion { major: 9, minor: 0 };
    let text = "module m\nnir_version 9.0";
    assert_error(text, E::UnsupportedVersion(version), "9.0");
    assert_error(
        "module m\ntype $T = array i33",
        E::UnknownType("i33".into()),
        "i33",
    );
    assert_error(
        "module m\ntype $T = array ref $U",
        E::Undefined("$U".into()),
        "$U",
    );
    let text = "module m\ntype $T = opaque\ntype $T = opaque";
    assert_error(text, E::Duplicate("$T".into()), "$T = opaque");
    let text = "module m\ntype $T = object { x: i8, x: i8 }";
    assert_error(text, E::Duplicate("x".into()), "x: i8 }");
    // A missing brace must not swallow the next function.
    let text = "module m\nfunction @f() -> void {\nb:\nreturn\nfunction @g() -> void {\n}";
    let rest = "function @g() -> void {";
    assert_error(text, expected("`}`", "`function`"), rest);
}

#[test]
fn reports_body_errors() {
    for (lines, kind, rest) in [
        ("return %x", E::Undefined("%x".into()), "%x"),
        ("jump b", E::Undefined("b".into()), "b"),
        ("call @g()", E::Undefined("@g".into()), "@g()"),
        (
            "%i = const.i32 1",
            E::Duplicate("%i".into()),
            "%i = const.i32 1",
        ),
        ("return\nentry:", E::Duplicate("entry".into()), "entry:"),
        ("frob %i", E::UnknownInstruction("frob".into()), "frob %i"),
        (
            "%x = const.i9 1",
            E::UnknownInstruction("const.i9".into()),
            "const.i9 1",
        ),
        ("%x = safepoint", E::NoResult, "safepoint"),
        ("%x = call @void()", E::NoResult, "call @void()"),
        (
            "%x = add %x, %i\nreturn",
            E::CyclicType("%x".into()),
            "%x = add %x, %i",
        ),
        (
            "%x = get_field %o, y\nreturn",
            E::UnknownField("y".into()),
            "%x = get_field %o, y",
        ),
        (
            "set_field %o, y, %i\nreturn",
            E::UnknownField("y".into()),
            "y, %i",
        ),
        ("set_field %a, x, %i\nreturn", E::NotAnObject, "x, %i"),
        (
            "%x = array_get %o, %l\nreturn",
            E::NotAnArray,
            "%x = array_get %o, %l",
        ),
        ("safepoint", E::MissingTerminator, "}"),
        (
            "return\nsafepoint",
            expected("a block label or `}`", "`safepoint`"),
            "safepoint",
        ),
        ("return %i %i", expected("end of line", "`%i`"), "%i"),
        ("store %i\nreturn", expected("`,`", "end of line"), ""),
    ] {
        assert_error(&body(lines), kind, rest);
    }
}

#[test]
fn rejects_numbers_their_type_cannot_hold() {
    for (ty, number) in [
        ("i8", "128"),
        ("i32", "1.0"),
        ("i64", "0x10"),
        ("f32", "1e39"),
        ("f64", "infinity"),
        ("f64", "-nan"),
    ] {
        let text = body(&format!("%x = const.{ty} {number}\nreturn"));
        assert_error(&text, E::InvalidNumber(number.into()), number);
    }
    // Not the bits of a NaN, and too wide.
    for bits in ["0x3f800000", "0x7ff8000000000000"] {
        let text = body(&format!("%x = const.f32 nan:{bits}\nreturn"));
        assert_error(&text, E::InvalidNumber(bits.into()), bits);
    }
}

#[test]
fn errors_display_their_position() {
    let error = parse_module("module m\n\n  oops").unwrap_err();
    assert_eq!(
        error.to_string(),
        "3:3: expected a type, data, global or function declaration, found `oops`"
    );
}

#[test]
fn damaged_text_never_panics() {
    let characters: Vec<char> = EVERYTHING.chars().collect();
    let check = |text: String| {
        if let Ok(module) = parse_module(&text) {
            let _ = verify_module(&module);
            let _ = module.to_string();
        }
    };
    for index in 0..characters.len() {
        let (before, after) = characters.split_at(index);
        check(before.iter().collect());
        check(before.iter().chain(&after[1..]).collect());
        for inserted in ['%', '"', '(', ':', '=', '}', '\n', '0'] {
            check(before.iter().chain([&inserted]).chain(after).collect());
        }
    }
}
