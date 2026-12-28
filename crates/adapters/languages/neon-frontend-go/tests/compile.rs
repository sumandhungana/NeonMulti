//! Tests that valid Go yields valid NIR and that everything else is rejected.
//! What programs do when they run is tested in `neon-cli`.
//!
//! Go's own compiler accepts and rejects the same programs, except for what is not supported.

use neon_frontend_go::GoErrorKind::{self, Semantic, Syntax, Unsupported};
use neon_frontend_go::{GoError, compile};

fn compile_file(source: &str) -> Result<neon_nir::Module, GoError> {
    let program = compile("t.go", source)?;
    let module = neon_hir::lower(&program).expect("HIR is valid");
    neon_nir::verify_module(&module).unwrap_or_else(|errors| panic!("{errors}\n{module}"));
    Ok(module)
}

/// Compiles statements in a function with variables of several types.
fn compile_body(statements: &str) -> Result<neon_nir::Module, GoError> {
    compile_file(&format!(
        "package main
        import \"fmt\"
        func f(a int) int {{ return a }}
        func v() {{ fmt.Println() }}
        func main() {{}}
        func test(x, n int, b bool, d float64, u uint, y uint8) {{\n{statements}\n}}"
    ))
}

fn assert_rejected(
    result: Result<neon_nir::Module, GoError>,
    source: &str,
    kind: GoErrorKind,
    message: &str,
) {
    match result {
        Ok(module) => panic!("accepted {source}:\n{module}"),
        Err(error) => {
            assert_eq!(error.message, message, "{source}");
            assert_eq!(error.kind, kind, "{source}");
        }
    }
}

#[test]
fn lowers_a_loop_to_ssa() {
    let source = "package main
func sum(n uint32) (total uint32) {
	for ; n > 0; n-- {
		total += n
	}
	return
}
func main() { _ = sum(3) }
";
    let text = compile_file(source).unwrap().to_string();
    // Locations are tested separately.
    let text: Vec<&str> = text
        .lines()
        .map(|line| line.split(" loc(").next().unwrap_or(line))
        .take_while(|line| *line != "}")
        .collect();
    assert_eq!(
        text.join("\n"),
        "\
module main
source 0 \"t.go\"

function @main.sum(%n: i32) -> i32 {
entry:
    %1 = const.i32 0
    jump loop(%n, %1)
loop(%n.2: i32, %total: i32):
    %4 = const.i32 0
    %5 = icmp.ugt %n.2, %4
    branch %5, body, break(%n.2, %total)
body:
    %8 = add %total, %n.2
    jump continue(%n.2, %8)
break(%n.6: i32, %total.7: i32):
    return %total.7
continue(%n.9: i32, %total.10: i32):
    %11 = const.i32 1
    %12 = sub %n.9, %11
    safepoint
    jump loop(%12, %total.10)"
    );
}

#[test]
fn division_has_a_location() {
    let module = compile_file("package main\nfunc main() {\n\tx := 1\n\t_ = 2 / x\n}").unwrap();
    let text = module.to_string();
    assert!(text.contains("sdiv %1, %0 loc(0:4:8)"), "{text}");
}

#[test]
fn accepts_valid_statements() {
    for statements in [
        "z := 1; { z := z; _ = z }; z++",
        "a, x := 1, 2; _ = a",
        "const unused = 1; for { break }",
        "x = f(2.0); f(1); (f(1)); (f)(1); ((x)) = 3",
        "int := 1; _ = int; true := false; _ = true",
        "switch b { case true, true: }",
        "switch x := 2; x { }",
        "switch y { case 1: fallthrough; default: ; case 'a', 2.0: }",
        "L: for { switch { case b: break L }; continue L }",
        "x = 1.0 << 3; x = 1 << n; y = 1<<n + 3; d = 1 << 3; _ = 1.0 << 3 == x",
        "x = 5 >> 1000 << n; _ = uint8(1)<<n == y",
        "d = d / 0.0; d++; d = 1; _ = 'a' + 0.5",
        "_ = ^uint8(1); _ = -5 % 3; _ = \"a\" + \"b\" < \"c\"",
        "if x := 1; b { } else if x > 0 { } else { _ = x }",
        "for i, j := 0, 9; i < j; i, j = i+1, j-1 { }",
        "return; x = 1",
    ] {
        if let Err(error) = compile_body(statements) {
            panic!("{statements}: {error}");
        }
    }
}

#[test]
fn rejects_what_breaks_the_rules() {
    for (statements, message) in [
        ("z := 1", "declared and not used: z"),
        ("var z int; z = 1", "declared and not used: z"),
        (
            "x := 1; x := 2; _ = x",
            "no new variables on left side of :=",
        ),
        ("_ := 1", "no new variables on left side of :="),
        ("z, z := 1, 2", "z repeated on left side of :="),
        ("f(1) := 2", "non-name on left side of :="),
        ("var z, z int", "z redeclared in this block"),
        ("z = 1", "undefined: z"),
        ("z := z", "undefined: z"),
        ("x = _", "cannot use _ as value"),
        ("_++", "cannot use _ as value"),
        ("f = 1", "cannot assign to f"),
        ("f(1) = 1", "cannot assign to this expression"),
        (
            "x, n = 1",
            "assignment mismatch: 2 on the left but 1 on the right",
        ),
        (
            "x = b",
            "cannot use a value of type bool as int in assignment",
        ),
        (
            "x = d",
            "cannot use a value of type float64 as int in assignment",
        ),
        ("x = 1.5", "constant 1.5 truncated to int"),
        ("y = 256", "constant 256 overflows uint8"),
        ("u = -1", "constant -1 overflows uint"),
        ("_ = 1 << 63", "constant 9223372036854775808 overflows int"),
        ("_ = int8(-128) * -1", "constant 128 overflows int8"),
        ("_ = float32(1e39)", "constant 1e39 overflows float32"),
        ("_ = 1 << 512", "constant shift overflow"),
        ("_ = 1 << 2000", "invalid shift count 2000"),
        ("x = x + u", "mismatched types int and uint for +"),
        ("b = b < b", "operator < not defined on values of type bool"),
        (
            "d = d % 2",
            "operator % not defined on values of type float64",
        ),
        (
            "_ = 5.0 & 1",
            "operator & not defined on values of type untyped float",
        ),
        ("b = !x", "operator ! not defined on a value of type int"),
        (
            "_ = -\"a\"",
            "operator - not defined on a value of type string",
        ),
        ("x = x / 0", "division by zero"),
        ("_ = 1.0 / 0", "division by zero"),
        ("x = x << -1", "negative shift count"),
        ("x = x << d", "shift count of type float64 must be integer"),
        (
            "d = 1 << n",
            "shifted operand of type float64 must be integer",
        ),
        (
            "b = 1<<n == 1.0",
            "shifted operand of type float64 must be integer",
        ),
        (
            "_ = 1.5 << 2",
            "shifted operand of type untyped float must be integer",
        ),
        ("y = 1<<n + 256", "constant 256 overflows uint8"),
        (
            "_ = bool(1)",
            "cannot convert a value of type untyped int to bool",
        ),
        (
            "_ = int()",
            "a conversion or `len` needs exactly one argument",
        ),
        ("_ = len(x)", "invalid argument of type int for len"),
        ("_ = x(1)", "cannot call a value of type int"),
        ("_ = int", "int is not an expression"),
        ("_ = iota", "cannot use iota outside constant declaration"),
        ("var z x", "x is not a type"),
        ("const k = x", "the value of a constant is not constant"),
        (
            "const k, l = 1",
            "missing value in a declaration of constants",
        ),
        (
            "const k = 1, 2",
            "extra value in a declaration of constants",
        ),
        ("const k = 1; k = 2", "cannot assign to k"),
        ("f()", "not enough arguments in call"),
        ("f(1, 2)", "too many arguments in call"),
        ("f(b)", "cannot use a value of type bool as int in argument"),
        ("x = v()", "a call without a value is used as value"),
        ("x + 1", "a value of type int is not used"),
        ("int(1.0)", "a value of type int is not used"),
        ("return 1", "too many return values"),
        ("if x { }", "a condition of type int must be boolean"),
        (
            "switch { case x: }",
            "a condition of type int must be boolean",
        ),
        (
            "switch x { case 1, 1.0: }",
            "duplicate case 1 in expression switch",
        ),
        (
            "switch \"a\" { case \"b\", \"b\": }",
            "duplicate case \"b\" in expression switch",
        ),
        (
            "switch x { case b: }",
            "mismatched types int and bool for ==",
        ),
        (
            "switch { default: default: }",
            "multiple defaults in switch",
        ),
        (
            "switch { case b: fallthrough }",
            "cannot fallthrough final case in switch",
        ),
        ("fallthrough", "fallthrough statement out of place"),
        ("break", "break is not in a loop or switch"),
        ("switch { case b: continue }", "continue is not in a loop"),
        ("L: for { }", "label L defined and not used"),
        ("for { break L }", "break label not defined: L"),
        ("L: for { }; for { break L }", "invalid break label L"),
        (
            "L: switch { case b: for { continue L } }",
            "invalid continue label L",
        ),
        (
            "L: for { break L }; L: for { break L }",
            "label L already defined",
        ),
        ("fmt = 1", "cannot assign to fmt"),
        ("_ = fmt", "use of package fmt without selector"),
    ] {
        assert_rejected(compile_body(statements), statements, Semantic, message);
    }
}

#[test]
fn rejects_invalid_syntax() {
    for (statements, message) in [
        (
            "x = 1 2",
            "unexpected a literal, expected the end of the statement",
        ),
        ("x = (1", "unexpected end of line, expected `)`"),
        (
            "x = x++",
            "unexpected `++`, expected the end of the statement",
        ),
        ("if x := 1 { }", "cannot use a statement as value"),
        ("if { }", "missing condition in if statement"),
        (
            "if b { }; else { }",
            "unexpected `else`, expected a statement",
        ),
        ("for x = 1; x < 2 { }", "unexpected `{`, expected `;`"),
        (
            "for ; b; z := 2 { }",
            "cannot declare in post statement of for loop",
        ),
        (
            "switch x { x = 1 }",
            "unexpected `x`, expected `case`, `default` or `}`",
        ),
        ("const k", "missing value of a constant"),
        ("var z", "unexpected end of line, expected a type"),
        ("x, n", "unexpected end of line, expected `:=`, `=` or `,`"),
    ] {
        assert_rejected(compile_body(statements), statements, Syntax, message);
    }
}

#[test]
fn reports_what_is_not_supported() {
    for (statements, feature) in [
        ("var s string", "strings that are not constant"),
        ("s := \"a\"", "strings that are not constant"),
        ("_ = string(x)", "converting numbers to strings"),
        ("var a [3]int", "arrays and slices"),
        ("_ = []int{1}", "arrays and slices"),
        ("var m map[int]int", "maps"),
        ("p := &x", "pointers"),
        ("var p *int", "pointers"),
        ("g := func() {}", "functions as values"),
        ("g := f", "functions as values"),
        ("_ = x[1]", "indexing"),
        ("_ = x.y", "fields and methods"),
        ("_ = t{1}", "composite literals"),
        ("for i := range 3 { }", "`range`"),
        ("for range 3 { }", "`range`"),
        ("go f(1)", "goroutines"),
        ("defer f(1)", "`defer`"),
        ("goto L", "`goto`"),
        ("panic(1)", "`panic`"),
        ("x = min(1, 2)", "`min`"),
        ("var e error", "`error`"),
        ("type t int", "type declarations"),
        ("fmt.Printf(\"a\")", "`fmt.Printf`"),
        ("_ = 2i", "complex numbers"),
        ("_ = 1e2000", "constants this large or precise"),
    ] {
        assert_rejected(compile_body(statements), statements, Unsupported, feature);
    }
}

#[test]
fn checks_declarations() {
    let main = "\nfunc main() {}\n";
    for (source, kind, message) in [
        ("package a", Unsupported, "packages other than `main`"),
        (
            "func f() {}",
            Syntax,
            "unexpected `func`, expected `package`",
        ),
        (
            "package main; x := 1",
            Syntax,
            "non-declaration statement outside function body",
        ),
        ("package main; var x = 1", Unsupported, "package variables"),
        (
            "package main; import \"os\"",
            Unsupported,
            "the package \"os\"",
        ),
        (
            "package main; import \"fmt\"",
            Semantic,
            "\"fmt\" imported and not used",
        ),
        (
            "package main; const a = 1; import \"fmt\"",
            Syntax,
            "imports must appear before other declarations",
        ),
        (
            "package main; import \"fmt\"; const fmt = 1",
            Semantic,
            "fmt redeclared in this block",
        ),
        (
            "package main; const a = b; const b = a",
            Semantic,
            "initialization cycle for a",
        ),
        (
            "package main; const main = 1",
            Semantic,
            "cannot declare main - must be func",
        ),
        ("package main; func f()", Syntax, "missing function body"),
        ("package main; func f(a, b) {}", Semantic, "undefined: a"),
        (
            "package main; func f(a int, b) {}",
            Syntax,
            "mixed named and unnamed parameters",
        ),
        (
            "package main; func f(a, a int) {}",
            Semantic,
            "a redeclared in this block",
        ),
        ("package main; func f() int { }", Semantic, "missing return"),
        (
            "package main; func f(b bool) int { if b { return 1 } }",
            Semantic,
            "missing return",
        ),
        (
            "package main; func f() int { L: for { for { break L } } }",
            Semantic,
            "missing return",
        ),
        (
            "package main; func f() int { return }",
            Semantic,
            "not enough return values",
        ),
        (
            "package main; func f() (r int) { { r := 1; _ = r; return } }",
            Semantic,
            "result parameter r not in scope at return",
        ),
        (
            "package main; func f() (int, int) { return 1, 2 }",
            Unsupported,
            "functions with several results",
        ),
        ("package main; func (t T) f() {}", Unsupported, "methods"),
        (
            "package main; func f[T any]() {}",
            Unsupported,
            "generic functions",
        ),
        (
            "package main; func f(a ...int) {}",
            Unsupported,
            "functions with a variable number of arguments",
        ),
        (
            "package main; func init() int { return 1 }",
            Semantic,
            "func init must have no arguments and no return values",
        ),
        (
            "package main; func g() { init() }",
            Semantic,
            "undefined: init",
        ),
    ] {
        let source = source.to_owned() + main;
        assert_rejected(compile_file(&source), &source, kind, message);
    }
    assert_rejected(
        compile_file("package main"),
        "nothing",
        Semantic,
        "function main is undeclared in the main package",
    );
}

#[test]
fn recognizes_functions_that_never_reach_their_end() {
    for body in [
        "for { }",
        "for { for { break } }",
        "{ return 1 }",
        "if b { return 1 } else if !b { return 2 } else { return 3 }",
        "switch { case b: return 1; default: return 2 }",
        "switch { case b: fallthrough; default: return 2 }",
        "L: for { for { continue L } }",
    ] {
        let source = format!("package main\nfunc f(b bool) int {{ {body} }}\nfunc main() {{}}");
        if let Err(error) = compile_file(&source) {
            panic!("{body}: {error}");
        }
    }
}

#[test]
fn hostile_input_ends_with_an_error() {
    let deep = "code nested this deeply";
    for (statements, message) in [
        (
            format!("x = {}x{}", "(".repeat(5000), ")".repeat(5000)),
            deep,
        ),
        (format!("x = {}x", "x + ".repeat(5000)), deep),
        (format!("x = {}x", "- ".repeat(5000)), deep),
        ("{".repeat(5000), deep),
        (format!("if b {{ }} {}", "else if b { }".repeat(5000)), deep),
        (
            (0..60).fold("const a0 = 1.1".to_owned(), |text, index| {
                format!("{text}; const a{} = a{index} * a{index}", index + 1)
            }),
            "constants this large or precise",
        ),
        (
            (0..60).fold("const a0 = \"abc\"".to_owned(), |text, index| {
                format!("{text}; const a{} = a{index} + a{index}", index + 1)
            }),
            "constant strings this long",
        ),
    ] {
        // Like the compiler, with more stack than tests usually have.
        let thread = std::thread::Builder::new().stack_size(16 << 20);
        let result = thread.spawn(move || compile_body(&statements));
        let result = result.unwrap().join().unwrap();
        assert_rejected(result, message, Unsupported, message);
    }
}
