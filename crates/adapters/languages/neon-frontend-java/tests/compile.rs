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
        ("i = !i;", "must be boolean"),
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
        ("break;", "outside of a loop or switch"),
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
fn accepts_switches() {
    for statements in [
        "switch (i) {} switch (i) { default: }",
        "switch (i) { case 1: case 2: v(); case 3: v(); break; default: }",
        "switch (i) { case 1, 2 -> v(); case 3 -> { v(); } default -> i++; }",
        "int x; switch (i) { case 1: x = 1; break; default: x = 2; } i = x;",
        "int x = switch (i) { case 1 -> 5; default -> { int y = 2; yield y; } };",
        "i = switch (i) { case 1: yield 5; case 2: v(); default: yield (6); };",
        "byte x = switch (i) { case 1 -> 5; default -> 'a'; };",
        "switch (i) { case 1: int x = 1; break; case 2: x = 2; if (b) x = 3; i = x; }",
        "final int k = 3; switch (i) { case k + 1: case (k): }",
        "final int k = 3; switch (i) { case k -> v(); case (k + 1) -> v(); }",
        "while (b) { switch (i) { case 1: continue; case 2: break; } }",
        "int yield = 1; yield = 2; yield++; i = yield;",
        "char c = 'a'; switch (c) { case 'a': case 98: }",
    ] {
        if let Err(error) = compile_body(statements) {
            panic!("{error} in: {statements}");
        }
    }
}

#[test]
fn rejects_invalid_switches() {
    for (statements, about) in [
        ("switch (l) {}", "cannot switch on a value of type long"),
        ("switch (b) {}", "cannot switch on a value of type boolean"),
        (
            "switch (i) { case 1: case 1: }",
            "already a case for this value",
        ),
        ("switch (i) { default: default: }", "already a `default`"),
        ("switch (i) { case i: }", "must be constant"),
        (
            "byte x = 1; switch (x) { case 200: }",
            "cannot convert int to byte",
        ),
        ("switch (i) { case 1: break; v(); }", "unreachable"),
        (
            "switch (i) { case 1: int x = 1; break; case 2: i = x; }",
            "might not have been",
        ),
        (
            "int x; switch (i) { case 1: x = 1; } i = x;",
            "might not have been",
        ),
        (
            "int x; switch (i) { default: x = 1; case 1: i = x; }",
            "might not have been",
        ),
        ("switch (i) { default: return; } i = 1;", "unreachable"),
        ("i = switch (i) { case 1 -> 1; };", "needs a `default`"),
        ("i = switch (i) { default -> { } };", "without a result"),
        ("i = switch (i) { default: v(); };", "without a result"),
        (
            "i = switch (i) { default -> { return; } };",
            "cannot jump out",
        ),
        (
            "while (b) { i = switch (i) { default -> { break; } }; }",
            "cannot jump out",
        ),
        (
            "i = switch (i) { default -> true; };",
            "cannot convert boolean to int",
        ),
        (
            "i = switch (i) { default -> 1L; };",
            "cannot convert long to int",
        ),
        ("yield 1;", "outside of a switch expression"),
        ("switch (i) { case 1: continue; }", "outside of a loop"),
    ] {
        assert_rejected(compile_body(statements), Semantic, about);
    }
    for (statements, about) in [
        (
            "switch (i) { case 1: v(); case 2 -> v(); }",
            "cannot be mixed",
        ),
        ("switch (i) { v(); }", "expected `case`"),
        ("switch (i) { case 1 -> i; }", "not a statement"),
        ("switch (i) { case 1 v(); }", "expected `:`"),
    ] {
        assert_rejected(compile_body(statements), Syntax, about);
    }
}

#[test]
fn checks_static_fields() {
    let check = |fields: &str, body: &str| {
        compile_file(&format!(
            "class T {{ {fields} static void t() {{ {body} }} }}
             class U {{ private static int hidden; static int open; static final byte SMALL = 5; }}"
        ))
    };
    assert!(
        check(
            "static int a, b = 2;",
            "a = b; T.a += U.open++; int b = 1; b = 2;"
        )
        .is_ok()
    );
    assert!(
        check(
            "static final int A = T.B + 1, B = 2;",
            "byte x = A; byte y = U.SMALL;"
        )
        .is_ok()
    );
    for (fields, body, about) in [
        (
            "static int a; static long a;",
            "",
            "field `a` is already defined",
        ),
        (
            "static final int A = 1;",
            "A = 2;",
            "cannot assign the final",
        ),
        (
            "static final int A = 1;",
            "T.A++;",
            "cannot assign the final",
        ),
        ("", "U.hidden = 1;", "is private"),
        ("", "U.missing = 1;", "has no field `missing`"),
        ("static int a = b, b = 1;", "", "before it is initialized"),
        ("static int a = a + 1;", "", "before it is initialized"),
        ("static int a = 1L;", "", "cannot convert long to int"),
        ("static int a = true;", "", "cannot convert boolean to int"),
    ] {
        assert_rejected(check(fields, body), Semantic, about);
    }
}

#[test]
fn compiles_only_the_library_methods_that_are_used() {
    let text = compile_body("i = Math.abs(i);").unwrap().to_string();
    assert!(
        text.contains("source 1 \"<neon>/java/lang.java\""),
        "{text}"
    );
    assert_eq!(text.matches("function @\"Math.").count(), 1, "{text}");
    let text = compile_body("d = Math.PI;").unwrap().to_string();
    assert!(
        !text.contains("lang.java") && !text.contains("global"),
        "{text}"
    );
    // Classes of the program take precedence.
    let source = "class Math { static int abs(boolean b) { return 1; } }
                  class T { static int f() { return Math.abs(true); } }";
    assert!(compile_file(source).is_ok());
}

#[test]
fn library_compiles_completely() {
    let calls = "i = Math.max(i, 1) + Math.min(i, 1) + Math.abs(i) + Math.floorDiv(i, 2)
            + Math.floorMod(i, 2) + Math.floorMod(l, 2) + Math.round(1f) + Integer.max(1, 2)
            + Integer.min(1, 2) + Integer.sum(1, 2);
        l = Math.max(l, 1) + Math.min(l, 1) + Math.abs(l) + Math.floorDiv(l, l) + Math.floorDiv(l, i)
            + Math.floorMod(l, l) + Math.round(d) + Long.max(1, 2) + Long.min(1, 2) + Long.sum(1, 2);
        float f = Math.max(1f, 2f) + Math.min(1f, 2f) + Math.abs(1f) + Math.signum(1f);
        d = Math.max(d, d) + Math.min(d, d) + Math.abs(d) + Math.signum(d) + Math.toRadians(d)
            + Math.toDegrees(d) + Math.sqrt(d) + Math.floor(d) + Math.ceil(d) + Math.rint(d)
            + Math.sin(d) + Math.cos(d) + Math.tan(d) + Math.asin(d) + Math.acos(d) + Math.atan(d)
            + Math.exp(d) + Math.log(d) + Math.log10(d) + Math.cbrt(d) + Math.atan2(d, d)
            + Math.pow(d, d);
        b = Double.isNaN(d) | Double.isInfinite(d) | Double.isFinite(d) | Float.isNaN(f)
            | Float.isInfinite(f) | Float.isFinite(f);";
    if let Err(error) = compile_body(calls) {
        panic!("{error}");
    }
}

#[test]
fn accepts_text_and_arrays() {
    for statements in [
        "String s = \"a\", t = null; s += t + 1 + 'c' + d; s = b ? s : null; b = s == t || s != null;",
        "String s = \"\" + i; s.length(); i = s.trim().length() + \"abc\".charAt(1); s = (String) s;",
        "int[] a = {}, c[] = {a, {1, 2}, null}, e = new int[i]; a[i]++; c[1][0] += a[0]; i = c[0].length;",
        "int a[] = new int[] {1, 2, }; for (int x : a) i += x; for (final var x : new long[2][3]) l = x[0];",
        "String[][] s = new String[2][]; s[0] = new String[] {\"a\"}; s[0][0] += 1; i = s[0][0].length();",
        "byte[] a = {1, 'a'}; a[0] = 5; a['a'] = (byte) 200; char[] c = \"x\".toCharArray();",
        "String s = switch (\"a\") { case \"a\", \"b\" + 1 -> null; default -> \"c\"; };",
        "final String k = \"a\"; switch (k + 1) { case k: case k + 2: }",
        "System.out.println(new char[] {'a'}); System.out.print(b ? \"a\" : \"b\");",
        "double[] a = {1, 2f, 'c'}; for (double x : new int[3]) d += x;",
    ] {
        if let Err(error) = compile_body(statements) {
            panic!("{error} in: {statements}");
        }
    }
    let source = "class T { static String[] names = {\"a\"}; static int[] f(String s, int[]... a) { return a[0]; }
        static String g() { return names[0] + T.names.length + f(null, new int[][] {{1}}).length; }
        public static void main(String[] args) { main(args); System.out.println(args.length + args[0]); } }";
    assert!(compile_file(source).is_ok());
}

#[test]
fn rejects_misused_text_and_arrays() {
    for (statements, about) in [
        ("String s = 1;", "cannot convert int to String"),
        ("String s = 'a';", "cannot convert char to String"),
        ("i = \"a\";", "cannot convert String to int"),
        ("i = null;", "cannot convert null to int"),
        (
            "String s = \"a\" - \"b\";",
            "does not apply to String and String",
        ),
        ("b = \"a\" == 1;", "does not apply to String and int"),
        (
            "b = \"a\" == new int[1];",
            "does not apply to String and int[]",
        ),
        ("String s = (String) i;", "cannot convert int to String"),
        ("i += \"a\";", "does not apply"),
        ("\"a\".length;", "not a statement"),
        ("i = \"a\".length;", "String has no field `length`"),
        ("i = i.length();", "int has no method `length`"),
        ("i = i.x;", "int has no field `x`"),
        ("System.out.println(null);", "ambiguous"),
        ("int[] a = new long[1];", "cannot convert long[] to int[]"),
        ("int[] a = {1L};", "cannot convert long to int"),
        ("int[] a = {{1}};", "int is not an array"),
        ("var a = {1};", "needs a variable with an array type"),
        ("int a = {1};", "int is not an array"),
        ("i[0] = 1;", "int is not an array"),
        ("int[] a = {1}; i = a[0L];", "must be an int, not long"),
        ("int[] a = new int[2L];", "must be an int, not long"),
        (
            "int[] a = {1}; a.length = 2;",
            "length of an array cannot be assigned",
        ),
        ("int[] a; a[0] = 1;", "might not have been assigned"),
        ("for (int x : i) {}", "cannot loop over a value of type int"),
        (
            "for (int x : null) {}",
            "cannot loop over a value of type null",
        ),
        ("for (int x : new long[1]) {}", "cannot convert long to int"),
        (
            "int x; for (int y : new int[1]) x = y; i = x;",
            "might not have been assigned",
        ),
        (
            "switch (\"a\") { case \"b\": case \"b\": }",
            "already a case",
        ),
        ("switch (\"a\") { case 1: }", "cannot convert int to String"),
    ] {
        let kind = if about == "not a statement" {
            Syntax
        } else {
            Semantic
        };
        assert_rejected(compile_body(statements), kind, about);
    }
}

#[test]
fn accepts_objects() {
    for source in [
        "class T { final int a; int b = 1; T(int a) { this.a = a; b += this.a; } T() { this(2); }
           int f() { return a + this.b + f() + this.f() + g(); } static int g() { return new T().b; } }",
        "class T { final int a; T(boolean b) { if (b) a = 1; else { a = 2; return; } } }",
        "class T { final int a; T(int n) { switch (n) { case 1 -> a = 1; default -> a = 2; } } }",
        "class T { T next; T[] all = {this, next}; T f(T t) { return t == null ? this : t.next.f(all[0]); } }",
        "class T { static class U { private int x; static int y; U f() { y++; return this; } }
           int g(U u) { T.U v = new T.U(); u = (U) v; return u.f().x + v.x++ + U.y + T.U.y; } }",
        "class T { static int s; static void h() {} static class U { static class V { int f() { h(); return s + T.s; } } } }",
        "class T { int x; void f(int x) { this.x = x; { int y = x; } this.x++; } static void g(T t) { t.x += 1; } }",
        "class T { static void f(boolean b) { final int x, y; if (b) x = 1; else x = 2; y = x; } }",
        "class T { private T() { super(); } static T make() { return new T(); } }",
        "class T { int f; int f() { return f; } static int g(T t) { return t.f() + t.f; } }",
        "class T { public String toString() { return null; } String f() { return \"\" + this + new T(); } }",
        "class T { static void f() { StringBuilder s = new StringBuilder(); s.append(1).append(\"a\"); } }",
    ] {
        if let Err(error) = compile_file(source) {
            panic!("{error} in: {source}");
        }
    }
}

#[test]
fn rejects_misused_objects() {
    for (source, about) in [
        (
            "class T { int x; static int f() { return x; } }",
            "field `x` needs an object",
        ),
        (
            "class T { int x; static int f() { return T.x; } }",
            "field `x` needs an object",
        ),
        (
            "class T { void f() {} static void g() { f(); } }",
            "method `f` needs an object",
        ),
        (
            "class T { void f() {} static void g() { T.f(); } }",
            "method `f` needs an object",
        ),
        (
            "class T { static T f() { return this; } }",
            "`this` cannot be used",
        ),
        (
            "class T { int f() { return new T().y; } }",
            "class `T` has no field `y`",
        ),
        (
            "class T { void f() { this.g(); } }",
            "class `T` has no method `g`",
        ),
        (
            "class T { void f() { g(); } }",
            "class `T` has no method `g`",
        ),
        (
            "class T { T(int a) {} static T f() { return new T(); } }",
            "no accessible method",
        ),
        ("class T { T(int a) {} T(int b) {} }", "already defined"),
        (
            "class T { T() { int a = 1; this(1); } T(int a) {} }",
            "must be the first statement",
        ),
        (
            "class T { int a = 1; T() { this(a); } T(int a) {} }",
            "field `a` needs an object",
        ),
        ("class T { T() { super(1); } }", "takes no arguments"),
        (
            "class T { private int x; } class U { int f(T t) { return t.x; } }",
            "`T.x` is private",
        ),
        (
            "class T { private T() {} } class U { T t = new T(); }",
            "no accessible method",
        ),
        (
            "class T { private void f() {} } class U { void g(T t) { t.f(); } }",
            "no accessible method",
        ),
        (
            "class T { final int a = 1; void f() { a = 2; } }",
            "cannot assign the final",
        ),
        (
            "class T { final int a = 1; void f(T t) { t.a++; } }",
            "cannot assign the final",
        ),
        (
            "class T { final int a; }",
            "`a` might not have been assigned",
        ),
        (
            "class T { final int a; T() {} }",
            "`a` might not have been assigned",
        ),
        (
            "class T { final int a; T(boolean b) { if (b) return; a = 1; } }",
            "`a` might not have been",
        ),
        (
            "class T { final int a; T(boolean b) { if (b) a = 1; } }",
            "`a` might not have been",
        ),
        (
            "class T { final int a; T(boolean b) { if (b) a = 1; a = 2; } }",
            "cannot assign the final",
        ),
        (
            "class T { final int a; T() { a = 1; a = 2; } }",
            "cannot assign the final",
        ),
        (
            "class T { final int a; T() { int b = a; a = 1; } }",
            "`a` might not have been",
        ),
        (
            "class T { final int a; T() { a = 1; } void f() { a = 1; } }",
            "cannot assign the final",
        ),
        (
            "class T { final int a; T() { this(1); a = 1; } T(int b) { a = b; } }",
            "cannot assign the final",
        ),
        (
            "class T { void f(boolean b) { final int x; if (b) x = 1; x = 2; } }",
            "cannot assign the final",
        ),
        (
            "class T { void f(boolean b) { final int x; b = b && (x = 1) > 0; x = 2; } }",
            "cannot assign the final",
        ),
        ("class T { int a = b, b = 1; }", "before it is initialized"),
        ("class T { int a = 1L; }", "cannot convert long to int"),
        (
            "class T { } class U { T t = new U(); }",
            "cannot convert U to T",
        ),
        (
            "class T { } class U { boolean f(T t, U u) { return t == u; } }",
            "does not apply to T and U",
        ),
        (
            "class T { } class U { T f(U u) { return (T) u; } }",
            "cannot convert U to T",
        ),
        (
            "class T { static class T {} }",
            "has the name of a class around it",
        ),
        (
            "class T { static class U {} static class U {} }",
            "already defined",
        ),
        (
            "class T { String toString() { return null; } }",
            "that one is public",
        ),
        (
            "class T { public int toString() { return 1; } }",
            "result types do not match",
        ),
        ("class T { static int f() { return T; } }", "`T` is a class"),
        (
            "class T { int[] a; void f() { this.a.length = 1; } }",
            "cannot be assigned",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    assert_rejected(
        compile_file("class T { f() {} }"),
        Syntax,
        "needs a result type",
    );
    assert_rejected(
        compile_file("class T { static T() {} }"),
        Syntax,
        "cannot have this modifier",
    );
}

#[test]
fn accepts_inheritance() {
    for source in [
        "class A { int x; A(int x) { this.x = x; } A f() { return this; } } class B extends A { B() { super(1); }
           @Override B f() { return super.x > x ? (B) super.f() : this; } A g() { return new B().f(); } }",
        "interface I { int K = 1 + 2; int f(); default int g() { return f() + K; } static int h() { return I.K; } private void p() {} }
           class C implements I { public int f() { return K + C.K + I.h(); } } class D { I i = new C(); int x = i.g() + i.hashCode(); }",
        "abstract class A { abstract int f(); int g() { return f(); } } abstract class B extends A { }
           class C extends B { int f() { return 1; } static A a = new C(); }",
        "interface I { void f(); } interface J extends I { void f(); void g(); } class A { public void f() {} }
           class B extends A implements J { public void g() {} }",
        "interface I { default int f() { return 1; } } interface J extends I { default int f() { return 2; } } class A implements I, J { }",
        "class T { boolean f(Object o) { return o instanceof String s && s.length() > 1 || o instanceof T t && t.f(t); } }",
        "class T { int f(Object o) { if (!(o instanceof String s)) return 0; return s.length(); } }",
        "class T { int f(Object o) { if (o instanceof String s) return s.length(); else if (o instanceof T s) return s.f(s); return 1; } }",
        "class T { int s; int f(Object o) { int n = o instanceof String s ? s.length() : s; while (!(o instanceof T t)) o = this; return n + s; } }",
        "class T { static int n; static int f(T t) { t.n = 1; return t.n++ + (t.n += 2); } }",
        "class T { Object o = null, p = \"a\", q = new int[1]; String s = (String) p; int[] a = (int[]) q; boolean b = o == p || q == a; }",
        "class T { static class A { private int x; } static class B extends A { int f() { return super.x + ((A) this).x; } } }",
        "class A { private int f() { return 1; } } class B extends A { private String f() { return null; } }",
        "class A { static int f() { return 1; } } class B extends A { static int f() { return 2; } int g() { return A.f() + B.f() + f(); } }",
        "class T { int f(boolean b) { int x; if (b && (x = 1) > 0) return x; if (!b || (x = 2) < 0) return 0; return x; } }",
        "@SuppressWarnings({\"a\", \"b\"}) @FunctionalInterface interface I { void f(); }",
    ] {
        if let Err(error) = compile_file(source) {
            panic!("{error} in: {source}");
        }
    }
}

#[test]
fn rejects_invalid_inheritance() {
    for (source, about) in [
        ("class A extends A {}", "extends itself"),
        (
            "class A extends B {} class B extends A {}",
            "extends itself",
        ),
        (
            "interface I extends J {} interface J extends I {}",
            "extends itself",
        ),
        (
            "interface I {} class A extends I {}",
            "not a class that can be extended",
        ),
        (
            "final class A {} class B extends A {}",
            "not a class that can be extended",
        ),
        ("class A {} class B implements A {}", "not an interface"),
        ("class A extends String {}", "cannot extend"),
        (
            "abstract class A { abstract void f(); } class B extends A {}",
            "implement the method `f`",
        ),
        (
            "interface I { void f(); } class A implements I {}",
            "implement the method `f`",
        ),
        (
            "interface I { void f(); } class A implements I { void f() {} }",
            "that one is public",
        ),
        (
            "interface I { default void f() {} } interface J { default void f() {} } class A implements I, J { public void f(int x) {} }",
            "must override them",
        ),
        (
            "interface I { default void f() {} } interface J { void f(); } interface K extends I, J {}",
            "must override them",
        ),
        ("class A { abstract void f(); }", "must be abstract"),
        (
            "class A { int f() { return 1; } } class B extends A { long f() { return 1; } }",
            "result types",
        ),
        (
            "class A { final void f() {} } class B extends A { void f() {} }",
            "that one is final",
        ),
        (
            "class A { static void f() {} } class B extends A { void f() {} }",
            "one of them is static",
        ),
        ("class A { @Override void f() {} }", "does not override"),
        (
            "class A { A(int x) {} } class B extends A {}",
            "no accessible method",
        ),
        (
            "class A { A(int x) {} } class B extends A { B() {} }",
            "no accessible method",
        ),
        (
            "class A { private int x; } class B extends A { int f() { return x; } }",
            "`x` is not defined",
        ),
        (
            "class A { private void f() {} } class B extends A { void g() { f(); } }",
            "no method `f`",
        ),
        (
            "abstract class A { static A a = new A(); }",
            "which is abstract",
        ),
        ("interface I { I i = new I(); }", "which is abstract"),
        (
            "abstract class A { abstract void f(); } class B extends A { void f() { super.f(); } }",
            "superclass is abstract",
        ),
        (
            "interface I { int X = 1; } class A implements I { void f() { X = 2; } }",
            "cannot assign the final",
        ),
        (
            "class A {} class B extends A { B b = new A(); }",
            "cannot convert A to B",
        ),
        (
            "class A {} class B { A a = (A) new B(); }",
            "cannot convert B to A",
        ),
        (
            "class A { boolean b = \"a\" instanceof A; }",
            "cannot be a A",
        ),
        (
            "class A { boolean b = 1 instanceof Object; }",
            "cannot be a Object",
        ),
        (
            "class A { int f(Object o) { if (o instanceof String s || true) return s.length(); return 0; } }",
            "`s` is not defined",
        ),
        (
            "class A { int f(Object o) { if (o instanceof String s) {} return s.length(); } }",
            "`s` is not defined",
        ),
        (
            "class A { void f(Object o, int s) { boolean b = o instanceof String s; } }",
            "already defined",
        ),
        (
            "class A { static void f(Object o) { o.g(); } }",
            "no method `g`",
        ),
        (
            "class A {} class B { static boolean f(A a, String s) { return a == s; } }",
            "does not apply",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    let source = "abstract class A { abstract final void f(); }";
    assert_rejected(compile_file(source), Syntax, "cannot have these modifiers");
}

#[test]
fn compiles_calls_to_a_choice_only_where_there_is_one() {
    let classes = "abstract class A { abstract int f(); int g() { return 1; } }
        class B extends A { int f() { return 2; } } class C extends A { int f() { return 3; } }";
    let compile = |code: &str| {
        let source = format!("{classes} class T {{ static int t(A a, B b) {{ return {code}; }} }}");
        compile_file(&source).unwrap().to_string()
    };
    assert!(compile("a.f()").contains("virtual"));
    assert!(!compile("a.g() + b.f() + b.g()").contains("virtual"));
}

#[test]
fn reports_unsupported_features_instead_of_guessing() {
    for (statements, about) in [
        ("Process s = null;", "the class `Process`"),
        (
            "int[] a = {}; System.out.println(a);",
            "printing a value of type int[]",
        ),
        (
            "int[] a = {}; String s = \"\" + a;",
            "joining int[] to text",
        ),
        ("\"a\".codePoints();", "the method `String.codePoints`"),
        ("i = $String.units(\"\");", "the method `$String.units`"),
        ("new Process();", "the class `Process`"),
        (
            "java.util.concurrent.Phaser s = null;",
            "the class `java.util.concurrent.Phaser`",
        ),
        ("new java.util.ArrayList<T>().spliterator();", "the method"),
        ("new String(i, l);", "`new String(int, long)`"),
        (
            "final int x; while (b) x = 1;",
            "a final variable in a loop",
        ),
        ("new int[1].getClass();", "the method `getClass` of int[]"),
        ("int[][][][][][][][][] a;", "this many dimensions"),
        ("d = Math.fma(d, d, d);", "the method `Math.fma`"),
        (
            "i = Integer.parseInt(1);",
            "the method `Integer.parseInt(int)`",
        ),
        ("i = Integer.NOTHING;", "the field `Integer.NOTHING`"),
        ("i = a.b.c;", "the field `a.b.c`"),
        ("System.out.write(1);", "the method `PrintStream.write"),
        (
            "System.out.println(switch (i) { case 1 -> 1; default -> 2L; });",
            "different types",
        ),
        (
            "new Error().getStackTrace();",
            "the method `Error.getStackTrace`",
        ),
        ("a: { break a; }", "labels on statements"),
        ("int x = (x = 1) + 1;", "own initial value"),
        ("i = '\\u000a';", "Unicode escapes"),
    ] {
        assert_rejected(compile_body(statements), Unsupported, about);
    }
    for (source, about) in [
        ("class T extends U {}", "the class `U`"),
        ("class T { static Process x; }", "the class `Process`"),
        (
            "class T { void f() throws java.sql.SQLException {} }",
            "the class `java.sql.SQLException`",
        ),
        ("@Test class T {}", "the annotation `@Test`"),
        ("class T { <A> T(A a) {} }", "generic constructors"),
        ("class T { static native void f(); }", "`native`"),
        (
            "class T { static void f(Process s) {} }",
            "the class `Process`",
        ),
        (
            "class T { boolean f(Object o) { return o == 1; } }",
            "comparing Object to int",
        ),
        (
            "class T { public static void main(String[] a) { System.out.println(a); } }",
            "printing a value of type String[]",
        ),
    ] {
        assert_rejected(compile_file(source), Unsupported, about);
    }
}

fn assert_accepted(sources: &[&str]) {
    for source in sources {
        if let Err(error) = compile_file(source) {
            panic!("{error} in: {source}");
        }
    }
}

#[test]
fn accepts_static_blocks() {
    assert_accepted(&[
        "class T { static int a = 1; static { a = b = 2; int c = a; a += c; T.b++; } static int b = a; }",
        "class T { static final int A, B; static { A = 1; } static { if (A > 0) B = A; else B = T.A; } }",
        "class T { static { A = 1; } static final int A; static { int x = A; } static int f() { return A; } }",
        "class T { static final int[] A; static { A = new int[3]; for (int i = 0; i < 3; i++) A[i] = i; } }",
        "class T { static { Object o = null; if (o instanceof String s) s.length(); } static class U { static {} } }",
    ]);
}

#[test]
fn rejects_invalid_static_blocks() {
    for (source, about) in [
        ("class T { static final int A; }", "`A` might not have been"),
        (
            "class T { static final int A; static { if (T.b) A = 1; } static boolean b; }",
            "`A` might not have been",
        ),
        (
            "class T { static final int A; static { int x = A; A = 1; } }",
            "`A` might not have been",
        ),
        (
            "class T { static final int A; static { A = 1; A = 2; } }",
            "cannot assign the final",
        ),
        (
            "class T { static final int A; static { T.A = 1; } }",
            "cannot assign the final",
        ),
        (
            "class T { static final int A; static { A = 1; } static void f() { A = 2; } }",
            "cannot assign the final",
        ),
        (
            "class T { static final int A; T() { A = 1; } }",
            "might not have been",
        ),
        (
            "class T { static { int x = a; } static int a; }",
            "before it is initialized",
        ),
        (
            "class T { static { a++; } static int a; }",
            "before it is initialized",
        ),
        ("class T { static { return; } }", "outside of a method"),
        ("class T { static { while (true); } }", "reach its end"),
        (
            "class T { int a; static { a = 1; } }",
            "`a` needs an object",
        ),
        ("interface T { int A; }", "`A` might not have been"),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    for (source, about) in [
        ("interface T { static { } }", "not allowed here"),
        (
            "class T { private static { } }",
            "cannot have this modifier",
        ),
    ] {
        assert_rejected(compile_file(source), Syntax, about);
    }
}

#[test]
fn accepts_exceptions() {
    assert_accepted(&[
        "class T { int f(int n) { if (n > 0) throw new RuntimeException(\"a\"); throw null; } }",
        "class T { int f() { try { return g(); } catch (Exception e) { return 1; } } int g() throws Exception { throw new Exception(); } }",
        "class T { int f() { int x; try { x = 1; } catch (RuntimeException e) { x = 2; } finally { } return x; } }",
        "class T { int f() { int x; try { g(); } finally { x = 1; } return x; } void g() { } }",
        "class T { int f() { try { throw new Error(); } finally { return 1; } } }",
        "class T { void f() { try { throw new Exception(); } finally { return; } } }",
        "class T { int f() { while (true) { try { break; } finally { g(); } } return 1; } void g() { } }",
        "class T { static class A extends Exception { } static class B extends A { } void g(int n) throws A { if (n > 1) throw new B(); }
           void f() { try { g(1); } catch (B b) { } catch (A a) { } } void h() throws A { try { g(2); } catch (Exception e) { throw e; } } }",
        "class T { void f() { try { } catch (Exception e) { } try { } catch (Throwable e) { } try { } catch (Error | RuntimeException e) { } } }",
        "class T { void g() throws IOException, InterruptedException { } void f() { try { g(); } catch (IOException | InterruptedException e) { Exception x = e; } } }",
        "class A { void f() throws Exception { } } class B extends A { void f() throws IOException { } void g() throws IOException { f(); } } class C extends B { void f() { } }",
        "class A { A() throws Exception { } } class B extends A { B() throws Exception { } } class C extends A { int x = 1; C(int n) throws Exception { super(); } }",
        "class T { final int a; T() { int t; try { t = 1; } catch (Error e) { t = 2; } a = t; } }",
        "class T { final int a; T() { try { a = 1; } finally { } } }",
        "class T { int f(int n) { return switch (n) { case 1 -> { try { yield 1; } finally { n = 2; } } case 2 -> throw new Error(); default -> 3; }; } }",
        "class T { static int x; static { try { x = 1; } catch (RuntimeException e) { x = 2; } } }",
        "class T { void f() { for (int i = 0; i < 3; i++) { try { if (i == 1) continue; } catch (Error e) { break; } finally { i++; } } } }",
        "class T { int f(int n) { switch (n) { case 1: try { return 1; } finally { n++; } case 2: throw new Error(\"\" + n, null); default: return 2; } } }",
        "class T { void f(Exception e) { try { throw (RuntimeException) e; } catch (IllegalStateException s) { throw s; } } }",
    ]);
}

#[test]
fn rejects_invalid_exceptions() {
    for (source, about) in [
        (
            "class T { void f() { throw new Exception(); } }",
            "`Exception` must be caught or declared",
        ),
        (
            "class T { void g() throws Exception { } void f() { g(); } }",
            "must be caught or declared",
        ),
        (
            "class T { T() throws Exception { } static void f() { new T(); } }",
            "must be caught or declared",
        ),
        (
            "class T { T() throws Exception { } } class U extends T { }",
            "must be caught or declared",
        ),
        (
            "class T { static int g() throws Exception { return 1; } static int x = g(); }",
            "must be caught or declared",
        ),
        (
            "class T { static int g() throws Exception { return 1; } int x = g(); }",
            "must be caught or declared",
        ),
        (
            "class T { void f() { try { throw new Exception(); } catch (RuntimeException e) { } } }",
            "must be caught or declared",
        ),
        (
            "class T { void f() { try { } catch (Error e) { throw new Exception(); } } }",
            "must be caught or declared",
        ),
        (
            "class T { void f() { try { throw new Exception(); } catch (Exception e) { e = new Exception(); throw e; } } }",
            "must be caught or declared",
        ),
        (
            "class T { static class A extends Exception { } void f() { try { } catch (A a) { } } }",
            "`T.A` is never thrown",
        ),
        (
            "class T { void f() { try { } catch (Exception e) { } catch (RuntimeException e) { } } }",
            "already caught",
        ),
        (
            "class T { void f() { try { } catch (Error | AssertionError e) { } } }",
            "related to another alternative",
        ),
        (
            "class T { void f() { try { } catch (Error | RuntimeException e) { e = null; } } }",
            "cannot assign the final",
        ),
        (
            "class T { void f() { try { } catch (String e) { } } }",
            "cannot catch values of type String",
        ),
        (
            "class T { void f() { throw \"a\"; } }",
            "cannot throw a value of type String",
        ),
        (
            "class T { void f() throws T { } }",
            "`T` is not an exception",
        ),
        (
            "class T { void f() { throw new Error(); f(); } }",
            "unreachable",
        ),
        (
            "class T { void f() { try { return; } finally { } f(); } }",
            "unreachable",
        ),
        (
            "class T { void f() { try { } finally { throw new Error(); } f(); } }",
            "unreachable",
        ),
        (
            "class T { int f() { try { return 1; } catch (Error e) { } } }",
            "does not return a value",
        ),
        (
            "class T { int f() { int x; try { x = 1; } catch (Error e) { } return x; } }",
            "might not have been assigned",
        ),
        (
            "class T { int f() { int x; try { x = 1; } finally { f(); } try { x = 2; } catch (Error e) { } int y; try { y = 1; } catch (Error e) { y++; } return x; } }",
            "might not have been assigned",
        ),
        (
            "class T { void f() { final int x; try { x = 1; } catch (Error e) { x = 2; } } }",
            "cannot assign the final",
        ),
        (
            "class T { final int a; T() { try { a = 1; } catch (Error e) { } } }",
            "might not have been assigned",
        ),
        (
            "class T { final int a; T() { try { a = 1; } finally { a = 2; } } }",
            "cannot assign the final",
        ),
        (
            "class T { void f(Object e) { try { } catch (Error e) { } } }",
            "already defined",
        ),
        (
            "class A { void f() { } } class B extends A { void f() throws Exception { } }",
            "because the one in `A` does not",
        ),
        ("class T { static { throw new Error(); } }", "reach its end"),
        (
            "class T { int f(int n) { return switch (n) { default -> { try { return 1; } finally { } } }; } }",
            "cannot jump out",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    for (source, about) in [
        (
            "class T { void f() { try { } } }",
            "expected `catch` or `finally`",
        ),
        (
            "class T { void f() { try f(); finally { } } }",
            "expected `{`",
        ),
        ("class T { void f() { try { } catch { } } }", "expected `(`"),
        ("class T { void f() { throw; } }", "expected an expression"),
    ] {
        assert_rejected(compile_file(source), Syntax, about);
    }
}

#[test]
fn checks_for_exceptions_only_after_calls_that_can_throw() {
    let compile = |body: &str| {
        let source = format!(
            "class T {{ static int g(int n) {{ {body} }} static int f() {{ return g(1); }} }}"
        );
        compile_file(&source).unwrap().to_string()
    };
    let text = compile("return n + 1;");
    assert!(!text.contains("<exception>"), "{text}");
    let text = compile("return 1 / n;");
    let caller = text.split("function @\"T.f()\"").nth(1).unwrap();
    assert!(caller.contains("get_global !\"<exception>\""), "{text}");
    // An exception that is always caught does not reach the caller.
    let text = compile("try { return 1 / n; } catch (Throwable t) { return 0; }");
    let caller = text.split("function @\"T.f()\"").nth(1).unwrap();
    let caller = caller.split("function").next().unwrap();
    assert!(caller.contains("call @"), "{text}");
}

#[test]
fn accepts_boxing() {
    assert_accepted(&[
        "class T { Integer a = 1; Byte b = 2; Character c = 65; Short s = 'a'; Object o = 1, p = 'c'; Number n = 1.5; Long l = 1L; }",
        "class T { void f(Integer a, Double d, Boolean b) { int i = a; long l = a; double x = a; if (b && !b) a++; d += a; a = b ? 1 : null; } }",
        "class T { int f(Object o) { return (int) o + (Integer) o + (int) (Integer) 5; } long g(Integer i) { return (long) i; } }",
        "class T { static void f(Object... s) { f(1, 2); f('a'); } static void g(int... s) { } static void g(Object o) { g(1); } }",
        "class T { boolean f(Integer a, int b, Object o) { return a == b && a != null && o == a && a.equals(1) && a <= b; } }",
        "class T { int f(Character c, Integer i) { switch (c) { case 'a': return 1; } return switch (i) { case 1 -> i; default -> 2; }; } }",
    ]);
}

#[test]
fn rejects_invalid_boxing() {
    for (statements, about) in [
        ("Long x = 1;", "cannot convert int to Long"),
        ("Integer x = 1L;", "cannot convert long to Integer"),
        ("Byte x = 200;", "cannot convert int to Byte"),
        ("Character x = i;", "cannot convert int to Character"),
        ("Integer x = 'a';", "cannot convert char to Integer"),
        ("Double x = 1;", "cannot convert int to Double"),
        (
            "Integer x = 1; byte y = x;",
            "cannot convert Integer to byte",
        ),
        ("Integer x = 1; x += 1L;", "cannot convert long to Integer"),
        ("Byte x = 1; x += 1;", "cannot convert int to Byte"),
        (
            "Integer x = 1; byte y = (byte) x;",
            "cannot convert Integer to byte",
        ),
        ("Long x = (Long) 1;", "cannot convert int to Long"),
        (
            "b = (Integer) 1 == (Long) 1L;",
            "does not apply to Integer and Long",
        ),
        ("Integer x = 1; if (x) v();", "must be boolean, not int"),
        ("Boolean x = true; x++;", "need a numeric variable"),
        ("Integer x = true;", "cannot convert boolean to Integer"),
        ("Object x = 1; i = x;", "cannot convert Object to int"),
        (
            "Object x = 1; i = x + 1;",
            "does not apply to Object and int",
        ),
        (
            "Long x = 1L; int[] y = {1}; i = y[x];",
            "must be an int, not long",
        ),
        (
            "Long x = 1L; switch (x) { }",
            "cannot switch on a value of type long",
        ),
        ("i = b ? 1 : \"a\";", "cannot convert Object to int"),
    ] {
        assert_rejected(compile_body(statements), Semantic, about);
    }
}

#[test]
fn accepts_generics() {
    assert_accepted(&[
        "class T<A, C extends A> { A a; C c; A f() { return c; } <D extends C> A g(D d) { return d; } }",
        "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { B<String> b = new B<>(); String f() { b.set(null); return b.get() + b.x.length(); } B<B<String>> n = new B<B<String>>(b); int g() { return n.get().get().length() >> 1 >>> 1; } }",
        "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f(B<?> a, B<? extends Number> b, B<? super Integer> c) { Object o = a.get(); Number n = b.x; c.set(1); o = c.get(); a.set(null); a = b; b = new B<Integer>(); c = new B<Object>(); } }",
        "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { B<Number> f() { B<Number> b = new B<>(1); b = B.of(1); b = B.<Number>of(1); return true ? new B<>(2) : B.of(2.5); } void g(B<Number> b) { g(new B<>(1)); g(B.of(1)); g(new B<>()); } }",
        "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f(B b) { B<String> s = b; b.set(1); b = s; Object o = b.get(); String[] a = {\"a\"}; } boolean g(Object o) { return o instanceof B<?> b && b.get() == null || o instanceof B; } }",
        "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class C<Z> extends B<Z[]> { Z first() { return x[0]; } } class D extends C<Integer> { int f() { return first() + get()[1] + x.length; } @Override Integer[] get() { return super.get(); } }",
        "class T<A> { A[] a; @SuppressWarnings(\"unchecked\") T(int n) { a = (A[]) new Object[n]; } static <X> X id(X x) { return x; } int f() { int i = id(1) + T.<Integer>id(2); long l = id(3); return i; } A last(A... all) { return all[all.length - 1]; } }",
        "interface I<A> { A f(A a); } class T implements I<String> { public String f(String s) { return s; } } class U<Q> implements I<Q> { public Q f(Q q) { return q; } } class V { I<String> i = new T(), j = new U<>(); I<Integer>[] k = new I[2]; }",
        "class T implements Comparable<T> { public int compareTo(T t) { return 0; } static <A extends Comparable<A>> A max(A a, A b) { return a.compareTo(b) > 0 ? a : b; } T f() { return max(this, max(this, null)); } int g() { return max(1, 2) + max(\"a\", \"b\").length(); } }",
        "interface M { <R> R pick(R a, R b); } class T implements M { public <S> S pick(S a, S b) { return a; } Object f() { return pick(1, \"a\"); } String g() { return pick(\"a\", null); } }",
        "class T { static <A extends RuntimeException> void f(A a) { throw a; } static <A, C extends A> A up(C c) { return c; } Object o = up(\"a\"); Number n = up(1); }",
        "record P<A extends Comparable<A>, C>(A a, C c) { P { a.compareTo(a); } <D> P<A, D> with(D d) { return new P<>(a, d); } } class T { int f(P<String, Integer> p) { return p.a().length() + p.c() + p.with('c').c(); } }",
        "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { boolean f(B<Integer> a) { int i = 1; i += a.get(); a.x++; a.x += 2; return i < a.x && a.get() > i || a.x == 3; } void g(B<Integer> a) { for (int i = a.x; i < a.get(); i++) { } } }",
        "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f() { super.toString(); } static Object g(B<? extends B<? extends Number>> b) { return b.get().get().intValue(); } static void h() { g(new B<B<Integer>>()); } }",
    ]);
}

#[test]
fn rejects_invalid_generics() {
    for (source, about) in [
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { B<String> b = new B<Integer>(); }",
            "cannot convert B<Integer> to B<String>",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { B<Object> b = new B<String>(); }",
            "cannot convert B<String> to B<Object>",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f(B<String> b) { b.set(1); } }",
            "no accessible method",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { int f(B<String> b) { return b.get(); } }",
            "cannot convert String to int",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f(B<? extends Number> b) { b.set(1); } }",
            "no accessible method",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { Integer f(B<? super Integer> b) { return b.get(); } }",
            "cannot convert Object to Integer",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f(B<?> b) { b.x = 1; } }",
            "cannot convert int to",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { B<int> b; }",
            "cannot be a type argument",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { B<String, String> b; }",
            "needs 1 type arguments",
        ),
        ("class T { T<String> t; }", "does not take type arguments"),
        (
            "class T { String<String> t; }",
            "does not take type arguments",
        ),
        (
            "class T<A> { static A a; }",
            "cannot use the type variables",
        ),
        (
            "class T<A> { static A f() { return null; } }",
            "cannot use the type variables",
        ),
        (
            "class T<A> { A f() { return new A(); } }",
            "cannot create objects of the variable",
        ),
        (
            "class T<A> { A[] f() { return new A[1]; } }",
            "cannot create arrays of the generic type",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { Object o = new B<String>[1]; }",
            "cannot create arrays of the generic type",
        ),
        ("class T<A, A> { }", "already defined"),
        (
            "class T<A extends Number> { T<String> t; }",
            "not within the bounds",
        ),
        (
            "class T<A extends Number> { void f() { new T<String>(); } }",
            "not within the bounds",
        ),
        (
            "class T { static <A extends Number> void f(A a) { f(\"a\"); } }",
            "no accessible method",
        ),
        (
            "class T { static <A extends Comparable<A>> void f(A a) { f(new Object()); } }",
            "no accessible method",
        ),
        (
            "class T { static <A> A f(A a) { return 1; } }",
            "cannot convert int to A",
        ),
        (
            "class T { static <A> int f(A a) { return a.length(); } }",
            "has no method `length`",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { boolean f(Object o) { return o instanceof B<String>; } }",
            "cannot safely be tested",
        ),
        (
            "class T<A> { boolean f(Object o) { return o instanceof A; } }",
            "cannot safely be tested",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f(B<String> a) {} void f(B<Integer> a) {} }",
            "already defined",
        ),
        (
            "interface I<A> { void f(A a); } class T implements I<String> { public void f(Object... o) {} }",
            "implement the method `f`",
        ),
        (
            "interface I<A> { A f(); } class T implements I<String> { public Integer f() { return 1; } }",
            "result types",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { B<Integer> f(B<String> b) { return (B<Integer>) b; } }",
            "cannot convert B<String> to B<Integer>",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { void f(B<Number> b) { f(B.of(\"a\")); } }",
            "cannot convert B<String> to B<Number>",
        ),
        (
            "class B<X> { X x; B() {} B(X x) { this.x = x; } X get() { return x; } void set(X x) { this.x = x; } static <Y> B<Y> of(Y y) { return new B<>(y); } } class T { Object o = new B<?>(); }",
            "which has a wildcard",
        ),
        (
            "class T { Object o = new T<>(); }",
            "does not take type arguments",
        ),
        (
            "class T { static <A> A f() { return null; } int g() { return T.<String>f(); } }",
            "cannot convert String to int",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    for (source, about) in [
        ("class T<> { }", "expected a name"),
        ("class T<A { }", "expected `>`"),
        ("enum T<A> { X }", "cannot have type parameters"),
        ("class T { <A> int x; }", "expected `(`"),
        ("class T { T<String x; }", "expected `>`"),
    ] {
        assert_rejected(compile_file(source), Syntax, about);
    }
}

#[test]
fn accepts_functions() {
    assert_accepted(&[
        "class T { Runnable r = () -> {}, s = () -> { return; }, t = this::f; void f() {} Function<String, Integer> l = String::length, m = s -> s.length(), n = (final String s) -> 1, o = (var s) -> 2; }",
        "class T { void f(int a) { int b = 1; int c; c = 2; Supplier<Integer> s = () -> a + b + c; for (int i : new int[1]) { Runnable r = () -> System.out.println(i); } } }",
        "class T { Object f(boolean b) { Object o = (Runnable) () -> {}; Runnable r = b ? () -> {} : T::g; return (Supplier<Runnable>) () -> () -> g(); } static void g() {} }",
        "class T { static <A, B> B ap(A a, Function<? super A, ? extends B> f) { return f.apply(a); } int f() { String s = ap(1, x -> \"\" + x); return ap(\"a\", x -> x.length()) + ap(ap(2, x -> x + 1), (Integer y) -> y * 2) + ap(3, x -> { if (x > 1) return x; return 0; }); } }",
        "class T { int x; Runnable f() { return new Runnable() { int x = 2; public void run() { x++; T.this.x += x; g(); Runnable r = () -> { this.x++; T.this.g(); }; r.run(); } }; } void g() {} }",
        "class T<A> { Comparator<A> f(Function<A, Integer> k) { return new Comparator<A>() { public int compare(A a, A b) { A c = a; return k.apply(c) - k.apply(b); } }; } <B> Supplier<B> g(B b) { return new Supplier<B>() { public B get() { return b; } }; } }",
        "interface F { int f(int a) throws Exception; } class T { F f = a -> { throw new Exception(); }, g = a -> a, h = Math::abs; F i = new F() { public int f(int a) { return a; } }; }",
        "class T { static int o(Runnable r) { return 1; } static int o(Supplier<String> s) { return 2; } static int o(Function<String, String> s) { return 3; } int f() { return o(() -> {}) + o(() -> \"a\") + o(a -> a); } }",
        "class T { void f(Object o) { String x = \"\"; Runnable r = new Runnable() { public void run() { int x = 1; String o = \"\"; } }; var a = new Object() { int n = 3; }; a.n++; } }",
        "interface A<X> { X a(X x); boolean equals(Object o); } interface B extends A<String> { default void d() {} static void s() {} } class T { B b = x -> x.trim(); A<Integer> c = x -> x + 1; }",
        "class T { int[] f() { IntFunction<int[]> a = int[]::new; Function<Integer, String[][]> b = String[][]::new; Supplier<T> c = T::new; Function<String, StringBuilder> d = StringBuilder::new; return a.apply(1); } }",
        "class T { static int f(int n) { return n < 1 ? 0 : ((IntUnaryOperator) x -> f(x - 1)).applyAsInt(n); } Comparator<String> c = Comparator.comparing(String::length, (a, b) -> b - a); Comparator<T> d = Comparator.comparing((T t) -> t.h()).thenComparing(t -> t.h()); int h() { return 1; } }",
        "class T { void f() { try { Runnable r = () -> {}; r.run(); } catch (RuntimeException e) { Supplier<String> s = () -> e.getMessage(); } } int g(Object o) { return o instanceof String s ? ((Supplier<Integer>) () -> s.length()).get() : 0; } }",
        "class T { int x(int k) { return switch (k) { case 1 -> { Supplier<Integer> s = () -> { return 5; }; yield s.get(); } default -> ((Supplier<Integer>) () -> 2).get(); }; } }",
    ]);
}

#[test]
fn rejects_invalid_functions() {
    for (source, about) in [
        (
            "class T { void f() { int a = 1; a++; Runnable r = () -> System.out.println(a); } }",
            "`a` changes",
        ),
        (
            "class T { void f() { int a = 1; Runnable r = () -> System.out.println(a); a = 2; } }",
            "`a` cannot change",
        ),
        (
            "class T { void f() { int a = 1; Runnable r = () -> { a++; }; } }",
            "cannot assign the final variable `a`",
        ),
        (
            "class T { void f() { for (int i = 0; i < 2; i++) { Runnable r = () -> System.out.println(i); } } }",
            "`i` cannot change",
        ),
        (
            "class T { void f() { int a; Runnable r = () -> System.out.println(a); } }",
            "`a` might not have been",
        ),
        (
            "class T { void f(int a) { a = 1; Runnable r = new Runnable() { public void run() { int b = a; } }; } }",
            "`a` changes",
        ),
        (
            "class T { void f(int a) { Function<Integer, Integer> g = a -> a; } }",
            "already defined",
        ),
        (
            "class T { void f(int a) { Runnable r = () -> { int a = 1; }; } }",
            "already defined",
        ),
        ("class T { Object o = () -> {}; }", "single abstract method"),
        (
            "class T { void f() { var r = () -> {}; } }",
            "where its interface is known",
        ),
        (
            "class T { Comparator<String> c = a -> 1; }",
            "takes 2 arguments",
        ),
        ("class T { Runnable r = () -> 5; }", "must be a statement"),
        (
            "class T { Supplier<Integer> s = () -> {}; }",
            "does not return a value",
        ),
        (
            "class T { Supplier<Integer> s = () -> \"a\"; }",
            "cannot convert String to Integer",
        ),
        (
            "class T { Supplier<Integer> s = () -> { return; }; }",
            "must return a value",
        ),
        (
            "class T { Runnable r = () -> { return 1; }; }",
            "cannot return a value",
        ),
        (
            "class T { Supplier<Integer> s = () -> f(); static void f() {} }",
            "does not return a value",
        ),
        (
            "class T { Function<String, Integer> f = (Object o) -> 1; }",
            "has the type String, not Object",
        ),
        (
            "class T { Runnable r = () -> { throw new Exception(); }; }",
            "must be caught or declared",
        ),
        (
            "class T { Runnable r = T::f; static void f() throws Exception {} }",
            "must be caught or declared",
        ),
        (
            "class T { static void f() { Runnable r = () -> this.g(); } void g() {} }",
            "there is no object here",
        ),
        (
            "class T { Function<Integer, String> f = Integer::toString; }",
            "ambiguous",
        ),
        (
            "class T { Function<String, String> f = String::length; }",
            "cannot convert int to String",
        ),
        (
            "class T { Supplier<Integer> f = T::g; int g() { return 1; } }",
            "needs an object",
        ),
        (
            "abstract class A {} class T { Supplier<A> f = A::new; }",
            "which is abstract",
        ),
        (
            "interface I { void a(); void b(); } class T { I i = () -> {}; }",
            "single abstract method",
        ),
        (
            "class T { Runnable r = new Runnable() { }; }",
            "implement the method `run`",
        ),
        (
            "class T { Runnable r = new Runnable() { void run() {} }; }",
            "that one is public",
        ),
        (
            "class T { Runnable r = new Runnable(1) { public void run() {} }; }",
            "takes no arguments",
        ),
        (
            "final class A {} class T { A a = new A() { }; }",
            "can be extended",
        ),
        (
            "class T { void f() { Runnable r = new Runnable() { public void run() { x = 1; } }; } }",
            "`x` is not defined",
        ),
        (
            "class T { static void f() { Runnable r = new Runnable() { public void run() { g(); } }; } void g() {} }",
            "needs an object",
        ),
        (
            "class T { static void f() { Object o = new Object() { T t = T.this; }; } }",
            "no object of `T`",
        ),
        (
            "class T { void f() { Runnable r = () -> { break; }; } }",
            "outside of a loop",
        ),
        (
            "class T { void f() { while (true) { Runnable r = () -> { break; }; } } }",
            "outside of a loop",
        ),
        (
            "class T { static <A> A f(Function<A, A> f, A a) { return a; } T i = f(x -> x.length(), new T()); }",
            "has no method `length`",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    for (source, about) in [
        ("class T { Runnable r = () -> ; }", "expected an expression"),
        ("class T { Runnable r = () -> {; }", "expected"),
        ("class T { Runnable r = T::; }", "expected a name"),
        ("class T { Object o = (a, 1) -> 2; }", "expected `)`"),
        ("class T { void f() { () -> {}; } }", "not a statement"),
    ] {
        assert_rejected(compile_file(source), Syntax, about);
    }
}

#[test]
fn accepts_collections() {
    assert_accepted(&[
        "class T { int f(List<Integer> l, Map<String, List<Integer>> m) { int n = 0; for (int i : l) n += i; for (var e : m.entrySet()) for (Integer i : e.getValue()) n += e.getKey().length() * i; for (Object o : (Collection) l) n++; return n; } }",
        "class T<A> implements Iterable<A> { List<A> l = new ArrayList<>(); public Iterator<A> iterator() { return l.iterator(); } static <X extends Iterable<? extends Number>> double g(X x) { double d = 0; for (Number n : x) d += n.doubleValue(); return d; } double h() { return g(List.of(1, 2.5)); } }",
        "class T { void f() { Map<Integer, String> m = new TreeMap<>(Comparator.reverseOrder()); m.put(1, \"a\"); List<Map.Entry<Integer, String>> l = new ArrayList<>(m.entrySet()); l.sort(Map.Entry.comparingByValue()); l.sort((a, b) -> b.getKey() - a.getKey()); Collections.sort(new ArrayList<>(m.values())); } }",
        "class T { int[] f(int[] a) { int[] b = a.clone(); int[][] c = {a, b}; String[] s = new String[] {\"a\"}.clone(); Arrays.sort(s, Comparator.comparing(x -> x.length())); return c.clone()[0]; } }",
        "class T { Set<String> s = new HashSet<>(Arrays.asList(\"a\", \"b\")); Deque<int[]> d = new ArrayDeque<>(); Queue<Integer> q = new LinkedList<>(); void f() { d.push(new int[] {1, 2}); int x = d.pop()[0]; q.add(x); s.removeIf(String::isEmpty); x = q.poll() + s.size(); } }",
        "class T { Map<Character, Integer> c = new HashMap<>(); void f(String s) { for (char x : s.toCharArray()) c.put(x, c.getOrDefault(x, 0) + 1); c.forEach((k, v) -> System.out.println(k + v)); int best = Collections.max(c.values()); } }",
        "class T { Iterator<String> i = new Iterator<String>() { public boolean hasNext() { return false; } public String next() { return null; } }; List<? super Integer> l = new ArrayList<Number>(); void f() { l.add(1); Object o = l.get(0); List<String> e = Collections.emptyList(); Optional<Integer> x = Optional.of(1).map(y -> y + 1); } }",
        "class T { java.util.List<java.lang.Integer> l = new java.util.ArrayList<>(); int n = java.util.Arrays.asList(1).size(); java.util.function.Function<String, Integer> f = java.lang.Integer::parseInt; }",
        "class T { static int f(Iterable<String> all) { for (final String s : all) { if (s == null) continue; return s.length(); } return 0; } }",
    ]);
}

#[test]
fn rejects_invalid_uses_of_collections() {
    for (source, about) in [
        (
            "class T { void f(List<String> l) { for (int s : l) { } } }",
            "cannot convert String to int",
        ),
        (
            "class T { void f(Map<String, String> m) { for (var e : m) { } } }",
            "cannot loop over",
        ),
        (
            "class T { void f(String s) { for (char c : s) { } } }",
            "cannot loop over",
        ),
        (
            "class T { void f() { for (Object o : null) { } } }",
            "cannot loop over",
        ),
        (
            "class T { void f(List<Integer> l) { int x; for (int i : l) x = i; l.add(x); } }",
            "might not have been assigned",
        ),
        (
            "class T { List<Object> l = new ArrayList<String>(); }",
            "cannot convert ArrayList<String> to List<Object>",
        ),
        (
            "class T { int f(List<String> l) { return l.get(0); } }",
            "cannot convert String to int",
        ),
        (
            "class T implements Iterable<String> { }",
            "implement the method `iterator`",
        ),
        (
            "class T { Object o = new List<String>(); }",
            "which is abstract",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
}

#[test]
fn accepts_inner_classes() {
    assert_accepted(&[
        "class T { class U {} static class V { U u = new T().new U(); } }",
        "class T { class U { static int n = 1; static int f() { return n; } } int g() { return U.f(); } }",
        "class T { void f() { int x = 1; class L { int g() { return x; } } int y = new L().g(); } }",
        "class T { void f() { interface I { int g(); } enum E { A } record R(E e) {} I i = () -> 1; } }",
        "class T { { x = 1; } int x; T() { x = 2; } }",
        "class T { final int x; { x = 1; } }",
        "class T<A> { class U { A a; } A f(T<A>.U u) { return u.a; } String g(T<String> t) { return t.new U().a; } }",
        "class T { static class A { class B {} } static class C extends A { B b = new B(); } }",
        "class T { void f() { class L {} { class M extends L {} new M(); } } void g() { class L {} new L(); } }",
        "class T { void f() { int L = 1; class L {} int y = L; new L(); } }",
        "class T { class U {} static void f(T t) { T.U u = t.new U(); } }",
        "class T { class U {} class W extends U { class X extends U {} } void f() { class V extends U {} new U() {}; new V(); } }",
        "class T { T(int a) {} T() { this(new Object() { int g() { return 3; } }.hashCode()); } }",
        "class T { class U {} static class V extends T { class W extends U {} } }",
        "class T { static class A { class B {} } static class C { class D extends A { class E extends B {} } } }",
        "class T { void f(int i) { switch (i) { case 1: class L {} case 2: class M {} } } }",
    ]);
}

#[test]
fn rejects_invalid_inner_classes() {
    for (source, kind, about) in [
        (
            "class T { class U {} static U f() { return new U(); } }",
            Semantic,
            "`T.U` needs an object of `T`",
        ),
        (
            "class T { static class U {} void f(T t) { t.new U(); } }",
            Semantic,
            "T has no inner class `U`",
        ),
        (
            "class T { void f(String s) { s.new U(); } }",
            Semantic,
            "String has no inner classes",
        ),
        (
            "class T { void f(int s) { s.new U(); } }",
            Semantic,
            "int has no inner classes",
        ),
        (
            "class T { int x; class U { static int f() { return x; } } }",
            Semantic,
            "field `x` needs an object",
        ),
        (
            "class T { int x; class U { static int f() { return T.this.x; } } }",
            Semantic,
            "there is no object of `T` here",
        ),
        (
            "class T { void f() { int x = 1; x++; class L { int g() { return x; } } } }",
            Semantic,
            "variable `x` changes",
        ),
        (
            "class T { void f() { int x = 1; class L { int g() { return x; } } x = 2; } }",
            Semantic,
            "variable `x` cannot change",
        ),
        (
            "class T { void f() { int x; class L { int g() { return x; } } } }",
            Semantic,
            "`x` might not have been assigned",
        ),
        (
            "class T { void f() { int x = 1; class L { void g() { x = 2; } } } }",
            Semantic,
            "cannot assign the final variable `x`",
        ),
        (
            "class T { void f() { int x = 1; class L { static int g() { return x; } } } }",
            Semantic,
            "static code cannot use the variable `x`",
        ),
        (
            "class T { void f() { int x = 1; record R(int a) { int g() { return x; } } } }",
            Semantic,
            "variable `x` is not defined",
        ),
        (
            "class T { int x; void f() { record R(int a) { int g() { return x; } } } }",
            Semantic,
            "field `x` needs an object",
        ),
        (
            "class T { void f() { { class L {} } new L(); } }",
            Unsupported,
            "the class `L`",
        ),
        (
            "class T { void f(int i) { switch (i) { case 1: class L {} case 2: new L(); } } }",
            Unsupported,
            "the class `L`",
        ),
        (
            "class T { void f() { class L {} { class L {} } } }",
            Semantic,
            "class `L` is already defined",
        ),
        (
            "class T { void f() { class L {} new Object() { void g() { class L {} } }; } }",
            Unsupported,
            "hiding the name of a class within a method",
        ),
        (
            "class T { void f() { class L {} class M<L> {} } }",
            Unsupported,
            "hiding the name of a class within a method",
        ),
        (
            "class T { void f() { class T {} } }",
            Semantic,
            "has the name of a class around it",
        ),
        (
            "class T { void f() { static class L {} } }",
            Syntax,
            "cannot be `static`",
        ),
        (
            "class T { void f() { if (true) class L {} } }",
            Syntax,
            "expected an expression",
        ),
        (
            "class T { { return; } }",
            Semantic,
            "`return` outside of a method",
        ),
        (
            "class T { { throw new RuntimeException(); } }",
            Semantic,
            "must be able to reach its end",
        ),
        (
            "class T { final int x; { } }",
            Semantic,
            "final field `x` might not have been assigned",
        ),
        (
            "class T { final int x; { x = 1; } T() { x = 2; } }",
            Semantic,
            "cannot assign the final variable `x`",
        ),
        (
            "class T { { int y = x; } int x = 1; }",
            Semantic,
            "field `x` is used before",
        ),
        (
            "class T { interface I { { } } }",
            Syntax,
            "not allowed here",
        ),
        (
            "class T { class U {} static class W extends U {} }",
            Semantic,
            "the superclass of `T.W` needs an object of `T`",
        ),
        (
            "class T { T(int a) {} class U {} T() { this(new U().hashCode()); } }",
            Semantic,
            "`T.U` needs an object of `T`",
        ),
        (
            "class T { static class V {} T<String>.V x; }",
            Semantic,
            "does not take type arguments",
        ),
        (
            "class A extends A.B { class B {} }",
            Semantic,
            "class `A` extends a class within itself",
        ),
        (
            "class T { void f() { class L extends L {} } }",
            Semantic,
            "class `L` extends itself",
        ),
        (
            "class T { void f() { abstract class L {} new L(); } }",
            Semantic,
            "is abstract",
        ),
    ] {
        assert_rejected(compile_file(source), kind, about);
    }
}

#[test]
fn accepts_threads() {
    assert_accepted(&[
        "class T { void f() throws InterruptedException { Thread t = new Thread(() -> System.out.println(\"x\")); t.start(); t.join(100); Thread.sleep(1); } }",
        "class T extends Thread { T() { super(\"n\"); } public void run() { super.run(); } static void f() { new T().start(); Thread.yield(); } }",
        "class T implements Runnable { public void run() { } void f() { new Thread(this, \"n\").start(); Thread.State s = new Thread(this).getState(); } }",
    ]);
    // Loops only let other threads run if there can be any.
    let pauses = |source| {
        let text = compile_file(source).unwrap().to_string();
        (
            text.contains("neon_pause_requested"),
            text.contains("@\"<thread>\""),
        )
    };
    let source =
        "class T { static void f() { while (true) { } } static void g(Thread t) { t.isAlive(); } }";
    assert_eq!(pauses(source), (false, false));
    let source =
        "class T { static void f() { while (true) { } } static void g(Thread t) { t.start(); } }";
    assert_eq!(pauses(source), (true, true));
}

#[test]
fn rejects_invalid_uses_of_threads() {
    for (source, about) in [
        (
            "class T { void f() { Thread.sleep(1); } }",
            "the exception `InterruptedException` must be caught",
        ),
        (
            "class T { void f() { new Thread(() -> { Thread.sleep(1); }); } }",
            "the exception `InterruptedException` must be caught",
        ),
        (
            "class T { void f(Thread t) { t.join(); } }",
            "the exception `InterruptedException` must be caught",
        ),
        (
            "class T extends Thread { public int run() { return 1; } }",
            "the result types do not match",
        ),
        (
            "class T extends Thread { void run() { } }",
            "that one is public",
        ),
        (
            "class T { void f() { int n = 0; new Thread(() -> n++); } }",
            "cannot assign the final variable `n`",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
}

#[test]
fn accepts_locks_and_class_literals() {
    assert_accepted(&[
        "class T { volatile int a; transient volatile long b; private static volatile boolean c; synchronized static void f() { } synchronized int g() { return 1; } }",
        "class T { int f(Object o) { synchronized (o) { return 1; } } int g() { final int x; synchronized (this) { x = 2; } return x; } }",
        "class T { void f(int[] a, String s) throws InterruptedException { synchronized (a) { synchronized (s) { a[0]++; } } synchronized (T.class) { T.class.wait(1); } notifyAll(); } }",
        "class T<A> { Class<?> f(A a) { return a.getClass(); } Class<? extends Number> g(Integer i) { Class<Integer> c = Integer.class; return i.getClass(); } boolean equals(T<?> o) { return getClass() == o.getClass(); } }",
        "class T { final Class<String> a = String.class; Class<int[]> b = int[].class; Class<Integer> c = int.class; Class<?> d = java.util.Map.Entry.class; }",
        "class T { void f() { try { wait(); } catch (InterruptedException e) { } synchronized (\"a\") { } } synchronized strictfp void g() { } }",
    ]);
}

#[test]
fn rejects_invalid_locks_and_class_literals() {
    for (source, kind, about) in [
        (
            "class T { final volatile int a = 1; }",
            Syntax,
            "a field cannot have these modifiers",
        ),
        (
            "class T { volatile void f() { } }",
            Syntax,
            "a method cannot have this modifier",
        ),
        (
            "class T { transient void f() { } }",
            Syntax,
            "a method cannot have this modifier",
        ),
        (
            "class T { synchronized int a; }",
            Syntax,
            "a field cannot have these modifiers",
        ),
        (
            "class T { synchronized T() { } }",
            Syntax,
            "only for fields or methods",
        ),
        (
            "synchronized class T { }",
            Syntax,
            "only for fields or methods",
        ),
        (
            "class T { abstract synchronized void f(); }",
            Syntax,
            "an abstract method cannot have",
        ),
        (
            "abstract class T { abstract synchronized void f(); }",
            Syntax,
            "an abstract method cannot have",
        ),
        (
            "interface T { synchronized void f(); }",
            Syntax,
            "a method cannot have this modifier",
        ),
        (
            "class T { void f() { synchronized (1) { } } }",
            Semantic,
            "only an object can be used as a lock",
        ),
        (
            "class T { void f() { wait(); } }",
            Semantic,
            "the exception `InterruptedException` must be caught",
        ),
        (
            "class T { int f() { synchronized (this) { } } }",
            Semantic,
            "does not return a value on every path",
        ),
        (
            "class T { void f() { synchronized (this) return; } }",
            Syntax,
            "expected `{`",
        ),
        (
            "class T { public void notify() { } }",
            Semantic,
            "that one is final",
        ),
        (
            "class T { public Class<?> getClass() { return null; } }",
            Semantic,
            "that one is final",
        ),
        (
            "class T<A> { Class<A> f() { return A.class; } }",
            Semantic,
            "the type variable `A` has no class",
        ),
        (
            "class T { void f() { Class<String> c = Integer.class; } }",
            Semantic,
            "cannot convert Class<Integer> to Class<String>",
        ),
        (
            "class T { void f() { Class<String> c = \"a\".getClass(); } }",
            Semantic,
            "cannot convert Class<?",
        ),
        (
            "class T { void f() { volatile int a = 1; } }",
            Syntax,
            "expected an expression",
        ),
    ] {
        assert_rejected(compile_file(source), kind, about);
    }
}

#[test]
fn accepts_concurrency() {
    assert_accepted(&[
        "class T { Future<Integer> f(ExecutorService e) { return e.submit(() -> 1); } Future<?> g(ExecutorService e) { return e.submit(() -> { for (;;) { break; } }); } void h() { } Future<?> i(ExecutorService e) { return e.submit(() -> h()); } Future<?> j(ExecutorService e) { return e.submit(this::h); } }",
        "class T { Future<String> f(ExecutorService e) { return e.submit(() -> { throw new Exception(); }); } Future<Object> g(ExecutorService e) { return e.submit(() -> { while (true) Thread.sleep(1); }); } }",
        "class T { List<Callable<Integer>> f() { return List.of(() -> 1, () -> { return 2; }); } List<Supplier<String>> g(String s) { return Arrays.asList(s::trim, () -> s); } }",
        "class T { int f(CompletableFuture<Integer> a) { return a.thenApply(x -> x + 1).exceptionally(e -> 0).join(); } }",
        "class T { void f(java.util.concurrent.locks.Lock l, java.util.concurrent.atomic.AtomicInteger a) { l.lock(); a.updateAndGet(x -> x + 1); } }",
    ]);
}

#[test]
fn rejects_invalid_uses_of_concurrency() {
    for (source, kind, about) in [
        (
            "class T { int f(ExecutorService e) { return e.submit(() -> 1).get(); } }",
            Semantic,
            "the exception `InterruptedException` must be caught",
        ),
        (
            "class T { void f(ExecutorService e) { Future<Integer> x = e.submit(() -> \"a\"); } }",
            Semantic,
            "cannot convert String to Integer",
        ),
        (
            "class T { void f(ExecutorService e) { e.execute(() -> { Thread.sleep(1); }); } }",
            Semantic,
            "the exception `InterruptedException` must be caught",
        ),
        (
            "class T { void h() { } void f(ExecutorService e) { Future<String> x = e.submit(() -> h()); } }",
            Semantic,
            "cannot convert Future<?",
        ),
        (
            "class T { void f() { var l = List.of(() -> 1); } }",
            Semantic,
            "a function cannot be passed here",
        ),
        (
            "class T { void f(CompletableFuture<Integer> a) { String s = a.thenApply(x -> x + 1).join(); } }",
            Semantic,
            "cannot convert Integer to String",
        ),
        (
            "class T { void f(Map<String, Integer> m) { ConcurrentMap<String, Integer> c = m; } }",
            Semantic,
            "cannot convert Map<String, Integer> to ConcurrentMap",
        ),
        (
            "class T { void f(BlockingQueue<Integer> q) { q.put(1); } }",
            Semantic,
            "the exception `InterruptedException` must be caught",
        ),
        (
            "class T { void f(CompletableFuture<Integer> a) { a.thenAccept(x -> { return x; }); } }",
            Unsupported,
            "CompletableFuture.thenAccept(function)",
        ),
        (
            "class T { Object o = new ThreadLocal<>() { }; }",
            Unsupported,
            "anonymous classes with `<>`",
        ),
    ] {
        assert_rejected(compile_file(source), kind, about);
    }
}

#[test]
fn accepts_streams() {
    assert_accepted(&[
        "class T { List<Integer> f(List<String> l) { return l.stream().map(String::length).collect(Collectors.toList()); } }",
        "class T { <X extends Exception> void f(X x) throws X { throw x; } void g() throws java.io.IOException { f(new java.io.IOException(\"\")); f(new RuntimeException()); } }",
        "class T { String f(Optional<String> o) throws Exception { return o.orElseThrow(() -> new Exception(\"none\")); } String g(Optional<String> o) { return o.orElseThrow(IllegalStateException::new); } }",
        "class T { Object[] f(String[] a) { Stream<String> s = Stream.of(a); Stream<int[]> t = Stream.of(new int[] {1}); return s.toArray(); } }",
        "class T { double f(Stream<? extends Number> s) { return s.mapToDouble(Number::doubleValue).sum(); } void g(Stream<? extends Number> s) { s.forEach(n -> n.intValue()); } }",
        "class T { <A, B extends Comparable<B>> Optional<A> f(Collection<A> c, Function<A, B> k) { return c.stream().max(Comparator.comparing(k)); } }",
        "class T { String f(IntStream s) { return s.mapToObj(Integer::toString).collect(Collectors.joining()); } }",
        "import static java.lang.Math.*; import static java.lang.Integer.MAX_VALUE; import static java.util.Map.Entry.comparingByKey; class T { int f(int a) { return max(a, abs(MAX_VALUE)) + (PI > 3 ? 1 : 0); } Object g() { return comparingByKey(); } }",
        "import static java.lang.Math.*; class T { static int max(int a) { return a; } int f() { return max(1); } }",
        "import static java.lang.Math.max; import static java.lang.Integer.*; class T { int f() { return max(1, 2); } }",
    ]);
}

#[test]
fn rejects_invalid_uses_of_streams() {
    for (source, kind, about) in [
        (
            "class T { List<String> f(List<String> l) { return l.stream().map(String::length).collect(Collectors.toList()); } }",
            Semantic,
            "cannot convert Collector<String, ?, List<String>> to",
        ),
        (
            "class T { List<Integer> f(List<Integer> l) { return l.stream().map(x -> x + 1); } }",
            Semantic,
            "cannot convert Stream<Integer> to List<Integer>",
        ),
        (
            "class T { String f(List<Integer> l) { return l.stream().collect(Collectors.joining(\",\")); } }",
            Semantic,
            "to Collector<? super Integer, ?, String>",
        ),
        (
            "class T { void f(List<Integer> l) { l.stream().filter(x -> x + 1); } }",
            Semantic,
            "cannot convert int to boolean",
        ),
        (
            "class T { Map<String, Integer> f(List<String> l) { return l.stream().collect(Collectors.groupingBy(String::length)); } }",
            Semantic,
            "cannot convert int to String",
        ),
        (
            "class T { Map<Integer, Integer> f(List<String> l) { return l.stream().collect(Collectors.groupingBy(String::length, Collectors.counting())); } }",
            Semantic,
            "cannot convert Map<Integer, Long> to Map<Integer, Integer>",
        ),
        (
            "class T { String f(Optional<String> o) { return o.orElseThrow(() -> new Exception(\"none\")); } }",
            Semantic,
            "the exception `Exception` must be caught",
        ),
        (
            "class T { <X extends Exception> void f(X x) { throw x; } }",
            Semantic,
            "the exception `X` must be caught",
        ),
        (
            "class T { <X extends Exception> void f(X x) throws X { throw new Exception(); } }",
            Semantic,
            "the exception `Exception` must be caught",
        ),
        (
            "class T { <X extends Exception> void f(X x) throws X { throw x; } void g() { f(new java.io.IOException(\"\")); } }",
            Semantic,
            "the exception `IOException` must be caught",
        ),
        (
            "class T { <X> void f() throws X { } }",
            Semantic,
            "`X` is not an exception",
        ),
        (
            "class T { void f(IntStream s) { s.map(x -> \"a\"); } }",
            Semantic,
            "cannot convert String to int",
        ),
        (
            "class T { void f() { new Stream<String>(); } }",
            Semantic,
            "which is abstract",
        ),
        (
            "class T { int n = 0; void f(List<Integer> l) { int sum = 0; l.stream().forEach(x -> sum += x); } }",
            Semantic,
            "cannot assign the final variable `sum`",
        ),
        (
            "import static java.lang.Math.*; import static java.lang.Integer.*; class T { int f() { return max(1, 2); } }",
            Unsupported,
            "static imports of `max` from several classes",
        ),
        (
            "import static java.lang.Math.*; class T { static int max(int a) { return a; } int f() { return max(1, 2); } }",
            Semantic,
            "no accessible method",
        ),
        (
            "import static java.util.Nothing.*; class T { }",
            Unsupported,
            "the class `java.util.Nothing`",
        ),
        (
            "class T { int f() { return max(1, 2); } }",
            Semantic,
            "has no method `max`",
        ),
    ] {
        assert_rejected(compile_file(source), kind, about);
    }
}

#[test]
fn accepts_text_and_resources() {
    assert_accepted(&[
        "class T { void f() throws Exception { try (Scanner a = new Scanner(\"x\"); var b = new BufferedReader(new StringReader(\"y\"));) { a.next(); } try (Scanner c = new Scanner(\"\")) { } catch (RuntimeException e) { } finally { } Scanner d = new Scanner(\"\"); try (d) { } } }",
        "class T { int f() { try (Scanner s = new Scanner(\"1\")) { return s.nextInt(); } } static class R implements AutoCloseable { public void close() { } } void g() { try (R r = new R()) { } } }",
        "class T { String s = String.format(\"%d %s\", 1, \"a\") + \"%d\".formatted(2); void f() { System.out.printf(\"%n\").printf(\"x\"); System.err.println(1); PrintStream p = System.out; p.println(); String[] a = \"a,b\".split(\",\"); Runnable r = System.err::println; } }",
        "class T { String s = \"\"\"\n  a \"b\" \\\"\"\" c\n    d\\\n  e\n  \"\"\"; static final String K = \"\"\"\n  k\"\"\"; int f(String x) { switch (x) { case K: return 1; default: return 0; } } }",
        "class T { boolean f(String s) { Matcher m = Pattern.compile(\"(a)\").matcher(s); return m.find() && m.group(1) == null || s.matches(\"b\") || java.util.regex.Pattern.matches(\"a\", s); } }",
    ]);
}

#[test]
fn rejects_invalid_text_and_resources() {
    for (source, about) in [
        (
            "class T { static class R implements AutoCloseable { public void close() throws Exception { } } void f() { try (R r = new R()) { } } }",
            "`Exception` must be caught",
        ),
        (
            "class T { void f() { try (Scanner s = new Scanner(\"\")) { s = null; } } }",
            "cannot assign the final",
        ),
        (
            "class T { void f() { try (Scanner s = new Scanner(\"\")) { } s.next(); } }",
            "is not defined",
        ),
        (
            "class T { void f() { BufferedReader r = new BufferedReader(new StringReader(\"\")); r.readLine(); } }",
            "`IOException` must be caught",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    for (source, about) in [
        (
            "class T { String s = \"\"\"a\"\"\"; }",
            "begins on the line after",
        ),
        (
            "class T { String s = \"\"\"\na; }",
            "unterminated text block",
        ),
        (
            "class T { void f() { try () { } } }",
            "expected an expression",
        ),
        (
            "class T { void f() { try (Scanner s;) { } } }",
            "needs an initial value",
        ),
    ] {
        assert_rejected(compile_file(source), Syntax, about);
    }
}

#[test]
fn chooses_between_methods_with_variable_arguments() {
    let called = |methods: &str, call: &str| {
        let source = format!(
            "class T {{ {methods} static void t(String s, int[] a, byte b) {{ {call}; }} }}"
        );
        compile_file(&source).map(|module| module.to_string())
    };
    // The name of a function contains its parameter types.
    for (parameters, call, expected) in [
        (&["int... a"][..], "f()", "int[]"),
        (&["int... a"], "f(1, b, 'c')", "int[]"),
        (&["int... a"], "f(a)", "int[]"),
        (&["int... a"], "f(null)", "int[]"),
        (&["int... a", "int a"], "f(1)", "int"),
        (&["int... a", "long a"], "f(1)", "long"),
        (&["int... a", "long... a"], "f(1)", "int[]"),
        (&["int... a", "long... a"], "f()", "int[]"),
        (&["int a, long... b", "int... a"], "f(1)", "int[]"),
        (
            &["String s, Object... o", "String... s"],
            "f(s, s)",
            "String[]",
        ),
        (&["String s, int... a", "String s"], "f(s)", "String"),
        (&["int[]... a", "int... a"], "f(a, a)", "int[][]"),
    ] {
        let methods: String = parameters
            .iter()
            .map(|parameters| format!("static void f({parameters}) {{}} "))
            .collect();
        let text = called(&methods, call).unwrap();
        let test = text.split("function @\"T.t(").nth(1).unwrap();
        assert!(
            test.contains(&format!("call @\"T.f({expected})\"")),
            "{call} with {parameters:?}: {text}"
        );
    }
    for (methods, call, about) in [
        (
            "static void f(int... a) {} static void f(int a, int... b) {}",
            "f(1)",
            "ambiguous",
        ),
        (
            "static void f(int... a) {} static void f(String... a) {}",
            "f(null)",
            "ambiguous",
        ),
        (
            "static void f(int... a) {}",
            "f(1L)",
            "no accessible method",
        ),
        (
            "static void f(int a, int... b) {}",
            "f()",
            "no accessible method",
        ),
        (
            "static void f(int... a) {} static void f(int[] a) {}",
            "f()",
            "already defined",
        ),
    ] {
        assert_rejected(
            called(methods, call).map(|_| panic!("{methods}")),
            Semantic,
            about,
        );
    }
    for source in [
        "class T { void f(int... a, int b) {} }",
        "class T { void f(int... a, int... b) {} }",
    ] {
        assert_rejected(compile_file(source), Syntax, "only the last parameter");
    }
}

#[test]
fn accepts_enums() {
    assert_accepted(&[
        "enum E {} enum F { A, B, } enum G { A; } enum H { ; static int x; }",
        "enum E { A(1), B(2, 3), C { int f() { return 2; } }; private final int n; E(int... n) { this.n = n.length; } int f() { return n; } }",
        "enum E { A { int f() { return g(); } int x = 1; int g() { return x; } }; abstract int f(); }",
        "interface I { int f(); } enum E implements I { A { public int f() { return 1; } }, B { public int f() { return ordinal(); } } }",
        "enum E { A, B; static final E[] ALL = values(); static final int N = 3; final int m; E() { m = N; } @Override public String toString() { return name() + m; } }",
        "class T { enum E { A, B } static int f(E e) { return switch (e) { case A -> 1; case B -> 2; }; } }",
        "class T { enum E { A, B } static int f(E e) { return switch (e) { case A: yield 1; case B: { yield 2; } }; } }",
        "class T { enum E { A, B } static int f(E e) { switch (e) { case A: return 1; default: return e.compareTo(E.B); } } }",
        "class T { enum E { A } static boolean f(E e, Object o, Enum n) { for (E x : E.values()) e = x; return e == E.valueOf(\"A\") && o == e && e.equals(o) && n == e && o instanceof E y && y.ordinal() == n.ordinal(); } }",
        "public enum E { A; public static void main(String[] args) { System.out.println(A); } }",
        "enum E { A; enum F { B; } interface I { enum G { C } } } class T { Object o = E.F.B, p = E.I.G.C; }",
        "enum E { @Deprecated A, @SuppressWarnings(\"x\") B() }",
    ]);
}

#[test]
fn rejects_invalid_enums() {
    for (source, about) in [
        ("enum E { A, A }", "`A` is already defined"),
        (
            "enum E { A; static E f() { return new E(); } }",
            "which is an enum",
        ),
        ("enum E { A(1) }", "no accessible method"),
        ("enum E { A; E(int x) {} }", "no accessible method"),
        ("enum E { A; abstract void f(); }", "must be abstract"),
        (
            "enum E { A { void f() {} }, B; abstract void f(); }",
            "must be abstract",
        ),
        (
            "enum E { A { }; abstract void f(); }",
            "implement the method `f`",
        ),
        (
            "interface I { void f(); } enum E implements I { A }",
            "implement the method `f`",
        ),
        ("enum E { A; E() { super(); } }", "cannot call `super"),
        (
            "enum E { A; static int n; E() { n++; } }",
            "while the constants",
        ),
        (
            "enum E { A; static int n; int m = E.n; }",
            "while the constants",
        ),
        ("enum E { A; E e = A; }", "while the constants"),
        (
            "enum E { A; static E[] values() { return null; } }",
            "already defined",
        ),
        (
            "enum E { A; public int hashCode() { return 1; } }",
            "that one is final",
        ),
        ("enum E { A } class T extends E {}", "that can be extended"),
        (
            "enum E { A {} } class T extends E {}",
            "that can be extended",
        ),
        ("class T extends Enum {}", "that can be extended"),
        ("class T extends Record {}", "that can be extended"),
        (
            "enum E { A } class T { void f() { E.A = null; } }",
            "cannot assign the final",
        ),
        (
            "enum E { A } class T { E e = 0; }",
            "cannot convert int to E",
        ),
        (
            "enum E { A } enum F { B } class T { boolean b = E.A == F.B; }",
            "does not apply to E and F",
        ),
        (
            "enum E { A } enum F { B } class T { int i = E.A.compareTo(F.B); }",
            "no accessible method",
        ),
        (
            "enum E { A, B; int f() { return switch (this) { case A -> 1; }; } }",
            "all constants of an enum",
        ),
        (
            "enum E { A; void f() { switch (this) { case A: case A: } } }",
            "already a case",
        ),
        (
            "enum E { A; void f() { switch (this) { case B: } } }",
            "`E` has no constant `B`",
        ),
        (
            "enum E { A; static final E B = A; void f() { switch (this) { case B: } } }",
            "`E` has no constant `B`",
        ),
        (
            "enum E { A; void f() { switch (this) { case 1: } } }",
            "must be constants of `E`",
        ),
        (
            "enum E { A; int f() { int x; switch (this) { case A: x = 1; } return x; } }",
            "might not have been assigned",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    for (source, about) in [
        ("enum E { A B }", "expected `,`, `;` or `}`"),
        ("enum E { int x; }", "expected a name"),
        ("enum E extends T { A }", "expected `{`"),
        ("final enum E { A }", "cannot have this modifier"),
        ("abstract enum E { A }", "cannot have this modifier"),
        ("enum E { A; public E() {} }", "are private"),
        ("enum E { A { A() {} } }", "needs a result type"),
        ("enum E { A", "expected"),
    ] {
        assert_rejected(compile_file(source), Syntax, about);
    }
}

#[test]
fn accepts_records() {
    assert_accepted(&[
        "record P() {} record Q(int a, P p, String... s) { } class T { int f() { return new Q(1, new P(), \"a\", \"b\").s().length; } }",
        "record P(int x, int y) { P { if (x < 0) x = 0; int z = y; y = z + 1; } P(int x) { this(x, 0); } static P of() { return new P(1); } }",
        "record P(int x) { P(int x) { this.x = x + 1; } @Override public int x() { return x; } static int n; static { n = 1; } }",
        "interface I { int x(); default int twice() { return x() * 2; } } record P(int x) implements I { int f() { return twice() + this.x + x() + x; } }",
        "record P(int x) { @Override public boolean equals(Object o) { return o instanceof P p && p.x == x; } public int hashCode() { return 1; } public String toString() { return \"\"; } }",
        "record P(boolean a, byte b, char c, short d, long e, float f, double g, Object h, int[] i, P[] j) { }",
        "class T { record P(T t) { enum E { A } } private record Q(P p) {} Q q = new Q(new P(this)); T t = q.p.t; Object o = q.p() == null ? q : q.p().t(); }",
        "record P(int x) { int x(int y) { return y; } boolean equals(P p) { return true; } }",
        "class T { int record; void f(int record) { record = 1; record++; this.record = record; } int record() { return record(); } }",
    ]);
}

#[test]
fn rejects_invalid_records() {
    for (source, about) in [
        ("record P(int x, int x) {}", "already defined"),
        ("record P(int hashCode) {}", "cannot have the name"),
        (
            "record P(int x) { void f() { x = 1; } }",
            "cannot assign the final",
        ),
        (
            "record P(int x) { P { this.x = x; } }",
            "cannot assign the final",
        ),
        ("record P(int x) { P { return; } }", "might not have been"),
        ("record P(int x) { P(int x) { } }", "might not have been"),
        (
            "record P(int x) { P(int y) { x = y; } }",
            "must be called `x`",
        ),
        ("record P(int x) { P() { } }", "must begin with `this(...)`"),
        (
            "record P(int x) { P(int x) { this(); } P() { this(1); } }",
            "cannot call another",
        ),
        (
            "record P(int x) { P { } P(int x) { this.x = x; } }",
            "already defined",
        ),
        (
            "record P(int x) { int x() { return x; } }",
            "must be public",
        ),
        (
            "record P(int x) { public long x() { return x; } }",
            "return int",
        ),
        (
            "record P(int x) { @Override public int y() { return x; } }",
            "does not override",
        ),
        (
            "record P(int x) { public String toString() { return super.toString(); } }",
            "is abstract",
        ),
        (
            "record P(int x) {} class T extends P {}",
            "that can be extended",
        ),
        (
            "record P(int x) {} class T { P p = new P(); }",
            "no accessible method",
        ),
        (
            "record P(int x) {} class T { void f(P p) { p.x = 1; } }",
            "is private",
        ),
    ] {
        assert_rejected(compile_file(source), Semantic, about);
    }
    for (source, about) in [
        ("record P(int x) { int y; }", "must be static"),
        ("record P(int x) { { } }", "not allowed here"),
        ("record P(final int x) {}", "cannot have modifiers"),
        ("abstract record P(int x) {}", "cannot have this modifier"),
        ("record P(int x) extends T {}", "expected `{`"),
        ("record P {}", "expected a class"),
    ] {
        assert_rejected(compile_file(source), Syntax, about);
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
    let thread = std::thread::Builder::new().stack_size(5 << 20);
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
        "i = switch (i) { default -> ".repeat(100_000),
        // Each level is short, but together they are too deep.
        format!(
            "i = {}1{};",
            "switch (i) { default -> ".repeat(10),
            format!("; }}{}", " + 1".repeat(150)).repeat(10)
        ),
        "{".repeat(100_000),
        format!("i = a{};", "[0]".repeat(100_000)),
        format!("i = {}1;", "a[".repeat(100_000)),
        format!("int[] a = {};", "{".repeat(100_000)),
        format!("i = s{};", ".trim()".repeat(100_000)),
        format!("Runnable r = {}1;", "() -> ".repeat(100_000)),
        format!("Runnable r = {}", "() -> { r = ".repeat(100_000)),
        format!("Object o = {}", "new T() { Object p = ".repeat(100_000)),
        format!("Object o = {}", "f(x -> ".repeat(100_000)),
        format!(
            "T t = {}null{};",
            "new T(".repeat(100_000),
            ")".repeat(100_000)
        ),
    ] {
        assert_rejected(compile_body(&statements), Unsupported, "");
    }
}

#[test]
fn damaged_source_never_panics() {
    check_damaged(
        "package p; enum E implements I { A(1, 2) { int f() { return 1; } }, @Deprecated B { int f() { return 2; } }; \
        static final int N; static { N = values().length; } final int[] n; E(int... n) { this.n = n; } abstract int f(); } \
        interface I { } record R(int x, String... s) implements I { R { x++; } R(E e) { this(switch (e) { case A -> 1; \
        case B -> e.f(); }); } public int x() { return x; } static R r = new R(E.valueOf(\"A\")); }",
    );
    check_damaged(
        "class X extends Exception { X(Exception e) throws X { super(\"\", e); } static int f(int n) throws X, IOException { \
        a: while (n > 0) { try { if (n == 1) break; if (n == 2) continue a; if (n == 3) return n; throw new X(null); } \
        catch (final X | IllegalStateException e) { throw e; } catch (Error e) { n--; } finally { n -= 2; } } \
        try { f(1); } finally { n = 0; } throw new IOException(\"\" + n); } }",
    );
    check_damaged(
        "class G<A extends Comparable<? super A>, B> implements I<A> { A[] a; B b; <C extends A> G<C, B> f(G<? extends A, ?> g, C c) { \
        G<G<A, B>, I<A>[]> n = null; A x = (A) g.a[0]; if (x.compareTo(c) < 1 >> 2) return new G<>(); return G.<G<C, B>>id(null); } \
        static <T> T id(T t) { return t; } public int compareTo(I<A> i) { return b == i ? 1 : 0; } } interface I<T> extends Comparable<I<T>> { }",
    );
    check_damaged(
        "class L { int n; Runnable f(int a) { Function<Integer, Function<Integer, L>> g = x -> (final var y) -> { n += x + y + a; return this; }; \
        Supplier<int[]> s = () -> new int[a]; IntFunction<L[]> m = L[]::new; return n > 1 ? L::new : new Runnable() { int k = a; public void run() \
        { g.apply(k).apply(1).f(L.this.n).run(); Comparator<L> c = Comparator.comparing((L l) -> l.n).thenComparing(this::h); } int h(L l) { return k; } }; } }",
    );
    check_damaged(
        "class O<T> { int n; T t; { n = 1; } class I { T v = t; class J extends I { int k = n; } { n++; } } O<T>.I i = new I(); static { class S {} new S(); } \
        int f(O<String> o, int a) { abstract class L { final int b; L(int b) { this.b = b + a; } abstract int g(); } class M extends L { M() { super(a); } \
        int g() { class K { int h() { return a + b + n; } } return new K().h() + O.this.n; } } record R(int x) {} enum E { A } interface F { int m(); } \
        F q = () -> new M().g(); O<String>.I s = o.new I(); return q.m() + s.v.length() + new R(1).x() + E.A.ordinal(); } }",
    );
    check_damaged(
        "import static java.util.stream.Collectors.*; class S { static <X extends Exception> int f(Stream<String> l, Supplier<X> x) throws X { \
        String m = l.filter(s -> !s.isEmpty()).collect(mapping(s -> s + 1, joining())); \
        if (m == null) throw x.get(); return IntStream.of(1).map(i -> i + 2).sum(); } }",
    );
    let source = "package p; import java.util.*; /* c */ public class T { static int f(final int a) \
        { int x = 0x1F, y; a: for (int i = 0; i < 9; i++) { if (i == 3) continue a; x += i / a; } \
        do { y = x--; } while (x > 1 && true || !false); return (byte) x + 'a' * -y; } \
        public static void main(String[] args) { System.out.println(\"\\u0041\" + 1.5e3f); } \
        private static long s = Math.max(1, 2); static String[][] q = {{\"a\", null}, new String[2]}; \
        static int z(String t) { for (String[] r : q) t += r[0].trim() + new int[3][2][1].length; return t.length(); } \
        static class N { final int v; N n; N(int v) { this.v = v; } N() { this(1); } N g() { n = new N(); return n.g().n; } } \
        interface I { int h(); default int k() { return h(); } } static abstract class V implements I { abstract int m(); } \
        static class W extends V { W() { super(); } @Override int m() { return super.hashCode(); } public int h() { return 1; } \
        boolean n(Object o) { return !(o instanceof W w) || (V) w == this && w.m() > 0; } } static int w(int i) { switch (i) { case 1: i++; default: break; } \
        return switch (i) { case 1, 2 -> T.f(1); default -> { yield 3; } }; } }";
    check_damaged(source);
}

/// Removes and inserts text everywhere in valid source code.
fn check_damaged(source: &str) {
    const THREADS: usize = 4;
    assert!(compile_file(source).is_ok());
    std::thread::scope(|scope| {
        for first in 0..THREADS {
            scope.spawn(move || {
                for index in (first..source.len()).step_by(THREADS) {
                    let (before, after) = source.split_at(index);
                    let _ = compile_file(before);
                    let _ = compile_file(&format!("{before}{}", &after[1..]));
                    for inserted in ["(", "}", "\"", "'", "0", ".", "=", "\\", "x "] {
                        let _ = compile_file(&format!("{before}{inserted}{after}"));
                    }
                }
            });
        }
    });
}

/// `javac` 21 accepts these, except for the last ones, where `_` needs Java 22.
#[test]
fn accepts_patterns_and_sealed_classes() {
    for members in [
        "sealed interface S permits A,B{} record A(int x) implements S{} record B() implements S{} static int f(S s){return switch(s){case A a->1;case B b->2;};}",
        "sealed interface S permits A{} static non-sealed class A implements S{} static class B extends A{}",
        "static int f(Object o){return switch(o){case Object c->1;};}",
        "static void f(Object o){switch(o){case String s when s.length()>1: break;case Integer i:break;default:}}",
        "static int f(Integer o){return switch(o){case 1->2;case Integer i->1;};}",
        "static int f(Integer o){return switch(o){case null->2;case Integer i->1;};}",
        "record P(int x,String y){} static int f(Object o){if(!(o instanceof P(int a,var b)))return 0;return a+b.length();}",
        "record P(Object x,Object y){} static int f(P p){return switch(p){case P(String a,Object b)->1;case P(Object a,Object b)->2;};}",
        "sealed interface S permits A,B{} record A() implements S{} record B() implements S{} record P(S x,S y){} static int f(P p){return switch(p){case P(A a,A b)->1;case P(A a,B b)->2;case P(B a,A b)->3;case P(B a,B b)->4;};}",
        "sealed interface S<T> permits A,B{} record A<T>() implements S<T>{} record B() implements S<String>{} static int f(S<Integer> p){return switch(p){case A<Integer> a->1;};}",
        "enum E{X,Y} static int f(E e){return switch(e){case X->1;case Y->2;case null->3;};}",
        "enum E{X,Y} static void f(E e){switch(e){case X->{}}}",
        "enum E{X,Y} static int f(E e){return switch(e){case E.X->1;case E.Y->3;};}",
        "static void f(Object o){int x; switch(o){case String s->x=1;case Object p->x=2;} System.out.println(x);}",
        "static int f(Object o){switch(o){case String s->{return 1;}case Object p->{return 2;}}}",
        "static int f(Object o){switch(o){case String s:return 1;case Object p:return 2;}}",
        "static void f(){java.util.Comparator<String> c=new java.util.Comparator<>(){public int compare(String a,String b){return 0;}};}",
        "static <T extends Comparable<T>> int f(Object o){return switch(o){case Integer i when i>0->1;case Number n->2;case int[] a->a.length;case Object x->0;};}",
        "static int f(Object o){final int k=1;return switch(o){case Integer i when i==k->1;default->0;};}",
        "sealed interface S permits A,B{} static final class A implements S{} static abstract sealed class B implements S permits C{} static final class C extends B{} static int f(S s){return switch(s){case A a->1;case C c->2;};}",
        "sealed interface S permits E{} enum E implements S{X,Y} static int f(S s){return switch(s){case E e->1;};}",
        "record P(int x, String y) {} static int f(Object o) { return switch (o) { case P(_, var _) -> 1; case Integer _, String _ -> 2; case Object _ -> 3; }; }",
        "static void f(int[] a) { for (var _ : a) {} int _ = 1; int _ = 2; try { f(a); } catch (Exception _) {} java.util.function.BiFunction<Integer, Integer, Integer> g = (_, _) -> 1; Runnable r = () -> {}; java.util.function.Function<Integer, Integer> h = _ -> 1; }",
        "int sealed; int permits; int non; int when; int f() { int sealed = 5; return sealed - non - sealed; }",
    ] {
        let result = compile_file(&format!("class T {{ {members} }}"));
        assert!(result.is_ok(), "{members}: {:?}", result.err());
    }
}

/// `javac` rejects all of these as well.
#[test]
fn rejects_invalid_patterns_and_sealed_classes() {
    for (members, about) in [
        (
            "sealed interface S permits A,B{} record A(int x) implements S{} record B() implements S{} static int f(S s){return switch(s){case A a->1;};}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "sealed interface S permits A,B{} record A(int x) implements S{} record B() implements S{} static int f(S s){return switch(s){case A a when a.x()>1->1;case B b->2;};}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "sealed interface S permits A,B{} record A(int x) implements S{} record B() implements S{} static void f(S s){switch(s){case A a->{}}}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "sealed interface S permits A{} static class A implements S{}",
            "a class that extends the sealed class `S` must be `final`, `sealed` or `non-sealed`",
        ),
        (
            "sealed interface S permits A{} static final class A{}",
            "class `A` must extend `S` directly",
        ),
        (
            "sealed interface S permits A{} static final class A implements S{} static final class B implements S{}",
            "this class is not allowed to extend the sealed class `S`",
        ),
        (
            "sealed interface S{}",
            "no class extends the sealed class `S`",
        ),
        (
            "static non-sealed class A{}",
            "a class that is `non-sealed` must extend a sealed one",
        ),
        (
            "static int f(Object o){return switch(o){case Number c->1;case Integer s->2;default->3;};}",
            "a case above already matches all of these values",
        ),
        (
            "static int f(Object o){return switch(o){case Object c->1;default->3;};}",
            "`default` can never match after a pattern for all values",
        ),
        (
            "static int f(Object o){return switch(o){case String s->1;};}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "static int f(Object o){return switch(o){default->3;case String s->1;};}",
            "a pattern after `default` can never match",
        ),
        (
            "static void f(Object o){switch(o){case String s: System.out.println();case Integer i:break;default:}}",
            "the previous case must not continue into one with variables",
        ),
        (
            "static int f(Integer o){return switch(o){case Integer i->1;case 1->2;};}",
            "a case above already matches all of these values",
        ),
        (
            "static int f(Integer o){return switch(o){case null->2;case null,default->1;};}",
            "there is already a case for this value",
        ),
        (
            "static int f(String o){return switch(o){case String s when false->1;default->2;};}",
            "this condition is never true",
        ),
        (
            "record P(int x,String y){} static boolean f(Object o){return o instanceof P(int a);}",
            "the record `T.P` has 2 components, not 1",
        ),
        (
            "record P(int x,String y){} static boolean f(Object o){return o instanceof P(long a,var b);}",
            "a value of type int cannot match a pattern of type long",
        ),
        (
            "record P(int x,String y){} static boolean f(Object o){return o instanceof P(int a,Integer b);}",
            "a value of type String cannot be a Integer",
        ),
        (
            "record P(int x,String y){} static int f(Object o){return o instanceof P(int a,var b)?a:b.length();}",
            "variable `b` is not defined",
        ),
        (
            "record P(int x,String y){} static boolean f(Object o){return o instanceof P(int a,var a);}",
            "variable `a` is already defined",
        ),
        (
            "static boolean f(Object o){return o instanceof String(var a);}",
            "String is not a record",
        ),
        (
            "record P(Object x,Object y){} static int f(P p){return switch(p){case P(String a,Object b)->1;case P(Object a,String b)->2;};}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "sealed interface S permits A,B{} record A() implements S{} record B() implements S{} record P(S x,S y){} static int f(P p){return switch(p){case P(A a,A b)->1;case P(A a,B b)->2;case P(B a,A b)->3;};}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "enum E{X,Y} static int f(E e){return switch(e){case X->1;case null->3;};}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "static int f(int e){return switch(e){case 1->1;case null->3;default->2;};}",
            "a value of type int cannot be compared to patterns or `null`",
        ),
        (
            "static void f(Object o){int x; switch(o){case String s->x=1;case Object p->{}} System.out.println(x);}",
            "variable `x` might not have been assigned",
        ),
        (
            "static void f(Object o){switch(o){case String s->System.out.println(s);default->System.out.println(s);}}",
            "variable `s` is not defined",
        ),
        (
            "static void f(){int x;assert (x=1)>0;System.out.println(x);}",
            "variable `x` might not have been assigned",
        ),
        (
            "static void f(){assert 1;}",
            "a condition must be boolean, not int",
        ),
        (
            "static void f(java.util.List<String> o){if(o instanceof java.util.ArrayList<Integer> x){}}",
            "a value of type List<String> cannot safely be tested for ArrayList<Integer>",
        ),
        (
            "sealed interface S permits A,B{} static final class A implements S{} static sealed class B implements S permits C{} static final class C extends B{} static int f(S s){return switch(s){case A a->1;case C c->2;};}",
            "this switch does not cover all possible values; it needs a `default` case",
        ),
        (
            "static int f(Object o){return switch(o){case Integer i,String s->1;default->2;};}",
            "a case with several patterns cannot have variables",
        ),
        (
            "static int f() { int _ = 1; return _; }",
            "expected an expression",
        ),
        (
            "static boolean f() { return 1 instanceof int x; }",
            "is not an object",
        ),
        (
            "sealed final class A {}",
            "`sealed` and `non-sealed` are not allowed here",
        ),
        (
            "sealed interface S permits A { } record A() implements S { } static void f() { class B implements S { } }",
            "not allowed to extend",
        ),
        (
            "static int f(Object o) { return switch (o) { case String s, 1 -> 1; default -> 2; }; }",
            "both constants and patterns",
        ),
    ] {
        let error = compile_file(&format!("class T {{ {members} }}")).expect_err(members);
        assert!(error.message.contains(about), "{members}: {error}");
        assert_ne!(error.kind, Unsupported, "{members}: {error}");
    }
}

#[test]
fn strings_are_sequences_of_characters() {
    for members in [
        "static CharSequence f(CharSequence c) { return f(\"\" + c.length()); }",
        "static CharSequence[] f() { return new String[] { \"a\" }; }",
        "static boolean f(CharSequence c) { return c instanceof String s && s.isEmpty(); }",
        "static String f(CharSequence c) { return (String) c + new String(new StringBuilder(c)); }",
        "static CharSequence f(boolean b) { return b ? \"a\" : new StringBuffer(); }",
        "static <T extends CharSequence & Comparable<T>> int f(T a) { return a.compareTo(a) + a.length(); } static int g() { return f(\"a\"); }",
        "static String f(byte[] b) throws java.io.UnsupportedEncodingException { return new String(b, \"UTF-8\"); }",
    ] {
        let result = compile_file(&format!("class T {{ {members} }}"));
        assert!(result.is_ok(), "{members}: {:?}", result.err());
    }
    for (members, about) in [
        (
            "static String f(CharSequence c) { return c; }",
            "cannot convert CharSequence to String",
        ),
        (
            "static String f(byte[] b) { return new String(b, \"UTF-8\"); }",
            "UnsupportedEncodingException",
        ),
        (
            "static class C implements CharSequence { public int length() { return 0; } }",
            "must be abstract or implement the method",
        ),
        (
            "static Integer f(CharSequence c) { return (Integer) c; }",
            "Integer",
        ),
    ] {
        let result = compile_file(&format!("class T {{ {members} }}"));
        assert_rejected(result, Semantic, about);
    }
}
