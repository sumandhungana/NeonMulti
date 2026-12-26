//! Tests that valid Java yields valid NIR and that everything else is rejected.
//! What programs do when they run is tested in `neon-cli`.

use neon_frontend_java::JavaErrorKind::{self, Semantic, Syntax, Unsupported};
use neon_frontend_java::{JavaError, compile};

/// Compiles statements inside a method with an `int`, a `long`, a `double` and a
/// `boolean` parameter.
fn compile_body(statements: &str) -> Result<neon_nir::Module, JavaError> {
    let source = format!(
        "class T {{ static int f(int i, long l, double d, boolean b) {{ return 0; }}
         static void v() {{}}
         static void test(int i, long l, double d, boolean b) {{\n{statements}\n}} }}"
    );
    compile_file(&source)
}

fn compile_file(source: &str) -> Result<neon_nir::Module, JavaError> {
    let program = compile("T.java", source)?;
    let module = neon_hir::lower(&program).expect("HIR is valid");
    neon_nir::verify_module(&module).unwrap_or_else(|errors| panic!("{errors}\n{module}"));
    Ok(module)
}

fn assert_rejected(result: Result<neon_nir::Module, JavaError>, kind: JavaErrorKind, about: &str) {
    match result {
        Ok(module) => panic!("accepted code with {about:?}:\n{module}"),
        Err(error) => {
            assert_eq!(error.kind, kind, "{error}");
            assert!(
                error.message.contains(about),
                "{error} is not about {about:?}"
            );
        }
    }
}

#[test]
fn lowers_a_loop_to_ssa() {
    let source = "class T { static int sum(int n) {
        int total = 0;
        while (n > 0) { total += n; n--; }
        return total;
    } }";
    let program = compile("T.java", source).unwrap();
    let mut module = neon_hir::lower(&program).unwrap();
    // Locations are tested separately.
    let function = module
        .function_mut(neon_nir::FunctionId::from_raw(0))
        .unwrap();
    for index in 0..function.blocks().len() {
        let block = neon_nir::BlockId::from_raw(u32::try_from(index).unwrap());
        let block = function.block_mut(block).unwrap();
        for instruction in &mut block.instructions {
            instruction.location = None;
        }
        block.terminator.as_mut().unwrap().location = None;
    }
    assert_eq!(
        module.to_string(),
        "\
module T
source 0 \"T.java\"

function @\"T.sum(int)\"(%n: i32) -> i32 {
entry:
    %1 = const.i32 0
    jump loop(%n, %1)
loop(%n.2: i32, %total: i32):
    %4 = const.i32 0
    %5 = icmp.sgt %n.2, %4
    branch %5, body, break(%n.2, %total)
body:
    %8 = add %total, %n.2
    %9 = const.i32 1
    %10 = sub %n.2, %9
    jump continue(%10, %8)
break(%n.6: i32, %total.7: i32):
    return %total.7
continue(%n.11: i32, %total.12: i32):
    safepoint
    jump loop(%n.11, %total.12)
}
"
    );
}

#[test]
fn instructions_know_their_source_location() {
    let module = compile_body("i = 1;\n  i = i / (i - 1);").unwrap();
    let text = module.to_string();
    assert!(
        text.contains(" = sdiv ") && text.contains("loc(0:5:9)"),
        "{text}"
    );
}

#[test]
fn accepts_valid_statements() {
    for statements in [
        "int x; if (b) x = 1; else x = 2; i = x;",
        "int x; while (true) { x = 1; if (b) break; } i = x;",
        "int x; do { x = 1; if (b) continue; } while (x < i); i = x;",
        "for (;;) { if (b) return; }",
        "byte x = 'a'; char c = 98; short s = (byte) 1; float f = l;",
        "a: b: for (;;) { while (b) break a; }",
        "{ int x = 1; } { long x = 2; }",
        "i = i++ + ++i; i <<= l; b ^= i > 2; d %= i; i /= 2.5;",
        "boolean c = b == (i < l) != false;",
        "f(i, i, i, b); v(); T.v(); ((i)) = 3;",
        "int \u{e4}rger$_1 = 0x7F + 0b11 + 0_17 + 1_0; double e = .5 + 1. + 1e-3 + 1d + 2f;",
        "while (b) while (!b) if (b) while (b) continue; else break;",
        "i = b ? 1 : b ? 2 : 3; b = i < 2 ? b : !b;",
        "System.out.println(); System.out.print(\"\"); System.out.println(1 + \"a\" + (1 + 'b'));",
    ] {
        if let Err(error) = compile_body(statements) {
            panic!("{error} in: {statements}");
        }
    }
}

#[test]
fn rejects_syntax_errors() {
    for (statements, about) in [
        ("i = ;", "expected an expression"),
        ("i = 1", "expected `;`"),
        ("i + 1;", "not a statement"),
        ("1 = i;", "only variables"),
        ("(i + 1)++;", "only variables"),
        ("if (b) int x = 1;", "expected an expression"),
        ("else ;", "expected an expression"),
        ("i = 'ab';", "exactly one character"),
        ("System.out.println(\"abc);", "unterminated string"),
        ("i = 1__; ", "invalid number"),
        ("i = 08;", "invalid octal"),
        ("i = 1x;", "invalid number"),
        ("/* ", "unterminated comment"),
        ("i = \"\\q\";", "invalid escape"),
        ("#", "illegal character"),
    ] {
        assert_rejected(compile_body(statements), Syntax, about);
    }
    assert_rejected(compile_file("class T { static void f() {"), Syntax, "`}`");
    assert_rejected(compile_file("int x;"), Syntax, "expected a class");
}

#[test]
fn rejects_type_errors() {
    for (statements, about) in [
        ("i = l;", "cannot convert long to int"),
        ("i = d;", "cannot convert double to int"),
        ("byte x = 128;", "cannot convert int to byte"),
        ("byte x = i;", "cannot convert int to byte"),
        ("char c = -1;", "cannot convert int to char"),
        ("float f = 1.0;", "cannot convert double to float"),
        ("b = 1;", "cannot convert int to boolean"),
        ("i = (int) b;", "cannot convert boolean to int"),
        ("if (i) {}", "must be boolean"),
        ("while (l) {}", "must be boolean"),
        ("b = b < b;", "does not apply"),
        ("b = i == b;", "does not apply"),
        ("i = i & d;", "does not apply"),
        ("i = i << d;", "does not apply"),
        ("i = !i;", "does not apply"),
        ("i = -b;", "does not apply"),
        ("d = ~d;", "does not apply"),
        ("b++;", "numeric"),
        ("i = v();", "does not return a value"),
        ("i = System.out.println();", "does not return a value"),
        ("f(i);", "no accessible method"),
        ("f(l, l, d, b);", "no accessible method"),
        ("g();", "no method `g`"),
        ("return 1;", "cannot return a value"),
        ("i = 2147483648;", "too large"),
        ("l = 9223372036854775808L;", "too large"),
        ("i = -(2147483648);", "too large"),
        ("d = 1e400;", "too large"),
        ("d = 1e-400;", "too small"),
    ] {
        assert_rejected(compile_body(statements), Semantic, about);
    }
}

#[test]
fn rejects_misused_variables_and_jumps() {
    for (statements, about) in [
        ("x = 1;", "`x` is not defined"),
        ("{ int x = 1; } i = x;", "`x` is not defined"),
        ("for (int x = 0; b; ) {} i = x;", "`x` is not defined"),
        ("int i = 1;", "already defined"),
        ("int x = 1; { int x = 2; }", "already defined"),
        ("int x; i = x;", "might not have been assigned"),
        ("int x; x++;", "might not have been assigned"),
        ("int x; x += 1;", "might not have been assigned"),
        (
            "int x; if (b) x = 1; i = x;",
            "might not have been assigned",
        ),
        (
            "int x; while (b) { x = 1; } i = x;",
            "might not have been assigned",
        ),
        (
            "int x; while (true) { if (b) break; x = 1; } i = x;",
            "might not have been assigned",
        ),
        (
            "int x; do { if (b) continue; x = 1; } while (x > 1);",
            "might not have been assigned",
        ),
        ("final int x = 1; x = 2;", "cannot assign the final"),
        ("final int x = 1; x++;", "cannot assign the final"),
        ("var x;", "needs an initial value"),
        ("return; i = 1;", "unreachable"),
        ("while (true) {} i = 1;", "unreachable"),
        ("while (false) { i = 1; }", "unreachable"),
        ("for (;;) { break; i = 1; }", "unreachable"),
        ("do { continue; } while (true); i = 1;", "unreachable"),
        ("break;", "outside of a loop"),
        ("continue;", "outside of a loop"),
        (
            "a: while (b) {} while (b) break a;",
            "no loop with the label",
        ),
        ("a: while (b) { a: while (b) {} }", "already defined"),
    ] {
        assert_rejected(compile_body(statements), Semantic, about);
    }
    let source = "class T { static int f(boolean b) { while (b) { return 1; } } }";
    assert_rejected(
        compile_file(source),
        Semantic,
        "does not return a value on every path",
    );
}

#[test]
fn reports_unsupported_features_instead_of_guessing() {
    for (statements, about) in [
        ("String s = \"a\";", "variables of type `String`"),
        (
            "java.util.List<String> s = null;",
            "variables of type `java.util.List`",
        ),
        ("int[] a = new int[3];", "arrays"),
        ("i = Math.max(1, 2);", "the method `Math.max`"),
        ("i = Integer.MAX_VALUE;", "the field `Integer.MAX_VALUE`"),
        ("System.out.printf(\"a\");", "`System.out.printf`"),
        ("System.out.println(b ? \"a\" : \"b\");", "text"),
        ("switch (i) {}", "`switch`"),
        ("try {} finally {}", "`try`"),
        ("throw null;", "`throw`"),
        ("a: { break a; }", "labels on statements"),
        ("final int x; x = 1;", "final variables without"),
        ("int x = (x = 1) + 1;", "own initial value"),
        ("i = \"\"\"\n\"\"\";", "text blocks"),
        ("i = '\\u000a';", "Unicode escapes"),
        ("for (int x : null) {}", "`for` over a collection"),
    ] {
        assert_rejected(compile_body(statements), Unsupported, about);
    }
    for (source, about) in [
        ("class T extends U {}", "inheritance"),
        ("class T { int x; }", "fields"),
        ("class T { static final int X = 1; }", "fields"),
        ("class T { void f() {} }", "instance methods"),
        ("class T { T() {} }", "constructors"),
        ("class T { class U {} }", "nested classes"),
        ("interface T {}", "interfaces"),
        ("record T() {}", "records"),
        (
            "class T { static void f(String s) {} }",
            "`String` as a parameter",
        ),
        (
            "class T { static void f(String[] s) {} }",
            "`String[]` parameters",
        ),
        ("class T { static String f() {} }", "`String` as method"),
        ("import org.example.Thing; class T {}", "imports"),
        (
            "class T { public static void main(String[] a) { System.out.println(a); } }",
            "program arguments",
        ),
    ] {
        assert_rejected(compile_file(source), Unsupported, about);
    }
}

#[test]
fn resolves_methods_across_classes() {
    let call = |call: &str| {
        compile_file(&format!(
            "class T {{ static void f(int a, long b) {{}} static void f(long a, int b) {{}}
             static void t() {{ {call} }} }}
             class U {{ private static void hidden() {{}} static void open() {{}} }}"
        ))
    };
    assert!(call("U.open(); f(1L, 2); f(1, 2L);").is_ok());
    assert_rejected(call("f(1, 2);"), Semantic, "ambiguous");
    assert_rejected(call("U.hidden();"), Semantic, "no accessible method");
    let twice = "class T { static void f(int a) {} static int f(int b) { return 1; } }";
    assert_rejected(compile_file(twice), Semantic, "already defined");
    assert_rejected(
        compile_file("class T {} class T {}"),
        Semantic,
        "already defined",
    );
}

#[test]
fn deep_nesting_is_handled_or_rejected_but_never_crashes() {
    // The stack that `compile` asks for, with some room for the test itself.
    let thread = std::thread::Builder::new().stack_size(4 << 20);
    thread.spawn(check_deep_nesting).unwrap().join().unwrap();
}

fn check_deep_nesting() {
    assert!(compile_body(&format!("i = {}1;", "1 + ".repeat(190))).is_ok());
    assert!(compile_body(&format!("i = {}1{};", "(".repeat(60), ")".repeat(60))).is_ok());
    for statements in [
        format!("i = {}1;", "1 + ".repeat(100_000)),
        format!("i = {}1{};", "(".repeat(100_000), ")".repeat(100_000)),
        format!("i = {}1;", "- ".repeat(100_000)),
        format!("i = {}1;", "b ? 1 : ".repeat(100_000)),
        format!("{};", "if (b) ".repeat(100_000)),
        "{".repeat(100_000),
    ] {
        assert_rejected(compile_body(&statements), Unsupported, "");
    }
}

#[test]
fn damaged_source_never_panics() {
    let source = "package p; import java.util.*; /* c */ public class T { static int f(final int a) \
        { int x = 0x1F, y; a: for (int i = 0; i < 9; i++) { if (i == 3) continue a; x += i / a; } \
        do { y = x--; } while (x > 1 && true || !false); return (byte) x + 'a' * -y; } \
        public static void main(String[] args) { System.out.println(\"\\u0041\" + 1.5e3f); } }";
    assert!(compile_file(source).is_ok());
    for index in 0..source.len() {
        let (before, after) = source.split_at(index);
        let _ = compile_file(before);
        let _ = compile_file(&format!("{before}{}", &after[1..]));
        for inserted in ["(", "}", "\"", "'", "0", ".", "=", "\\", "x "] {
            let _ = compile_file(&format!("{before}{inserted}{after}"));
        }
    }
}
