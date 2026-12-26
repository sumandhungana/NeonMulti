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
            "var x = switch (i) { case 1 -> 1; default -> true; };",
            "unrelated types",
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
        ("Thread s = null;", "the class `Thread`"),
        ("Object o = 1;", "converting int to Object"),
        (
            "Object[] o = new String[1];",
            "converting String[] to Object[]",
        ),
        ("b = \"\" instanceof T(int x);", "record patterns"),
        (
            "int[] a = {}; System.out.println(a);",
            "printing a value of type int[]",
        ),
        (
            "int[] a = {}; String s = \"\" + a;",
            "joining int[] to text",
        ),
        ("int[] a = {}; a.clone();", "the method `clone` of int[]"),
        ("\"a\".split(\",\");", "the method `String.split`"),
        ("\"a\".equals(1);", "the method `String.equals(int)`"),
        ("i = $String.units(\"\");", "the method `$String.units`"),
        ("new Thread();", "the class `Thread`"),
        ("new T() { };", "anonymous classes"),
        ("new String(i, l);", "`new String(int, long)`"),
        (
            "final int x; while (b) x = 1;",
            "a final variable in a loop",
        ),
        ("new T().getClass();", "the method `T.getClass`"),
        ("new T().equals(1);", "the method `T.equals(int)`"),
        ("int[][][][][][][][][] a;", "this many dimensions"),
        ("java.util.List<String> s = null;", "generic types"),
        ("d = Math.random();", "the method `Math.random`"),
        (
            "i = Integer.parseInt(1);",
            "the method `Integer.parseInt(int)`",
        ),
        ("i = Integer.NOTHING;", "the field `Integer.NOTHING`"),
        ("i = a.b.c;", "the field `a.b.c`"),
        ("System.out.printf(\"a\");", "`System.out.printf`"),
        ("switch (i) { case 1 -> throw null; }", "`throw`"),
        (
            "System.out.println(switch (i) { case 1 -> 1; default -> 2L; });",
            "different types",
        ),
        ("try {} finally {}", "`try`"),
        ("throw null;", "`throw`"),
        ("a: { break a; }", "labels on statements"),
        ("int x = (x = 1) + 1;", "own initial value"),
        ("i = \"\"\"\n\"\"\";", "text blocks"),
        ("i = '\\u000a';", "Unicode escapes"),
    ] {
        assert_rejected(compile_body(statements), Unsupported, about);
    }
    for (source, about) in [
        ("class T extends U {}", "the class `U`"),
        (
            "class T { static final int X; }",
            "final static fields without",
        ),
        ("class T { static Thread x; }", "the class `Thread`"),
        ("class T extends Exception {}", "the class `Exception`"),
        ("class T implements Comparable<T> {}", "generic types"),
        ("@Test class T {}", "the annotation `@Test`"),
        ("sealed class T {}", "sealed classes"),
        ("enum T {}", "enums"),
        ("class T { static { } }", "initializer blocks"),
        ("class T { static native void f(); }", "`native`"),
        ("class T { class U {} }", "inner classes"),
        ("class T { static enum U {} }", "enums"),
        ("record T() {}", "records"),
        (
            "class T { static void f(Thread s) {} }",
            "the class `Thread`",
        ),
        (
            "class T { static void f(int... s) { f(1, 2); } }",
            "variable number of arguments",
        ),
        ("import org.example.Thing; class T {}", "imports"),
        (
            "class T { public static void main(String[] a) { System.out.println(a); } }",
            "printing a value of type String[]",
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
    assert!(compile_file(source).is_ok());
    const THREADS: usize = 4;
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
