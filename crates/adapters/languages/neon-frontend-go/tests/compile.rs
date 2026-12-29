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
        func two() (int, string) {{ return 1, \"a\" }}
        func many(a int, b ...string) {{}}
        func test(x, n int, b bool, d float64, u uint, y uint8, s string, l []int, a [3]int) {{\n{statements}\n}}"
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
source 1 \"library/text.go\"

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
        "c, x := 1, 2; _ = c",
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
        "var z string; z += s + \"a\"; z = s[1:] + string(s[0]) + string(rune(x))",
        "l = append(l, a[:]...); l = append(l[:1:2], x, 2.0); l[y]++; l[0], l[1] = l[1], l[0]",
        "l = nil; _ = l == nil || nil != l; _ = a == [3]int{2: 1}; a[1<<n] = 1",
        "_ = [][]int{{1}, nil, 5: {2: 3}}; _ = [...][2]string{{\"a\"}}; _ = []float32{1, 2.5}",
        "const k = len([4]string{}) + cap(a); var z [k]int; _ = z[k-1]",
        "_ = make([]string, u, 1<<n); copy(l, l[1:]); _ = copy([]byte(s), s); _ = []rune(s)",
        "for range x { }; for i := range 3 { _ = i }; for y = range 5 { }; for x, a[0] = range l { }",
        "for i, c := range s { x = i; var r rune = c; _ = r }; for _, z := range [2][]int{} { _ = z }",
        "z, w := two(); _, _ = z, w; many(two()); many(1); many(1, s, \"b\"); many(1, []string{s}...)",
        "switch { case s < \"a\": }; switch s { case \"a\", s: }; switch l { case nil: }",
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
        ("f(1) = 1", "cannot assign to a value of type int"),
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
            "operator - not defined on a value of type untyped string",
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
        ("_ = int()", "a conversion needs exactly one argument"),
        ("_ = len(x)", "invalid argument of type int for len or cap"),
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
        ("z := nil", "use of untyped nil in assignment"),
        (
            "x = nil",
            "cannot use a value of type untyped nil as int in assignment",
        ),
        (
            "l = a",
            "cannot use a value of type [3]int as []int in assignment",
        ),
        (
            "a = [2]int{}",
            "cannot use a value of type [2]int as [3]int in assignment",
        ),
        ("s[0] = 1", "cannot assign to a value of type uint8"),
        ("[3]int{}[0] = 1", "cannot assign to a value of type int"),
        (
            "_ = [3]int{}[:]",
            "cannot slice an array that is not a variable",
        ),
        ("_ = x[0]", "cannot index a value of type int"),
        ("_ = l[d]", "index of type float64 must be integer"),
        ("_ = l[-1]", "index -1 must not be negative"),
        ("_ = a[3]", "index 3 out of bounds [0:3]"),
        ("_ = \"abc\"[3]", "index 3 out of bounds [0:3]"),
        ("_ = a[:4]", "index 4 out of bounds [0:4]"),
        ("_ = l[2:1]", "invalid slice indices"),
        ("_ = s[0:1:2]", "cannot use 3-index slice of a string"),
        (
            "_ = l == l",
            "operator == not defined on values of type []int",
        ),
        (
            "_ = l + l",
            "operator + not defined on values of type []int",
        ),
        ("_ = s + 1", "mismatched types string and untyped int for +"),
        (
            "_ = nil == nil",
            "operator == not defined on values of type untyped nil",
        ),
        ("_ = [2]int{1, 2, 3}", "index 2 out of bounds"),
        (
            "_ = []int{1: 1, 1: 2}",
            "duplicate index 1 in array or slice literal",
        ),
        ("_ = [x]int{}", "array length must be constant"),
        (
            "var z [...]int",
            "invalid use of [...] array (outside a composite literal)",
        ),
        ("_ = []int{{1}}", "invalid composite literal type int"),
        (
            "_ = append(a, 1)",
            "cannot append to a value of type [3]int",
        ),
        (
            "_ = append(l, l)",
            "cannot use a value of type []int as int in append",
        ),
        (
            "_ = append(l, 1, l...)",
            "can only use ... with one argument in append",
        ),
        ("append(l, 1)", "a value of type []int is not used"),
        ("copy(l, s)", "cannot copy a value of type string to []int"),
        ("_ = make([]int)", "make of a slice needs a length"),
        ("_ = make([]int, 3, 2)", "length and capacity swapped"),
        ("_ = make(int, 3)", "cannot make a value of type int"),
        (
            "_ = []int8(l)",
            "cannot convert a value of type []int to []int8",
        ),
        (
            "_ = string(d)",
            "cannot convert a value of type float64 to string",
        ),
        (
            "for i, j := range 3 { }",
            "range over a number permits only one iteration variable",
        ),
        (
            "for i := range d { }",
            "cannot range over a value of type float64",
        ),
        ("for i := range l { }", "declared and not used: i"),
        (
            "for _ := range l { }",
            "no new variables on left side of :=",
        ),
        ("for i, i := range l { }", "i repeated on left side of :="),
        ("for y = range 300 { }", "constant 300 overflows uint8"),
        (
            "x = two()",
            "assignment mismatch: 1 on the left but 2 on the right",
        ),
        (
            "x = 1 + two()",
            "a call with several results is used as a single value",
        ),
        ("x, n := two(), 1", "no new variables on left side of :="),
        (
            "x, n, z := two()",
            "assignment mismatch: 3 on the left but 2 on the right",
        ),
        (
            "x, n = two()",
            "cannot use a value of type string as int in assignment",
        ),
        ("f(two())", "too many arguments in call"),
        ("many()", "not enough arguments in call"),
        (
            "many(1, 2)",
            "cannot use a value of type untyped int as string in argument",
        ),
        (
            "many(1, \"a\", []string{}...)",
            "too many arguments in call",
        ),
        ("f(l...)", "have (...) but the function is not variadic"),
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
        ("_ = l[]", "expected operand"),
        ("_ = l[::2]", "middle index required in 3-index slice"),
        ("_ = l[:1:]", "final index required in 3-index slice"),
        ("_ = []int{1 2}", "unexpected a literal, expected `,`"),
        ("x := range l", "unexpected `range`, expected an expression"),
        ("many(l..., 1)", "unexpected a literal, expected `)`"),
    ] {
        assert_rejected(compile_body(statements), statements, Syntax, message);
    }
}

#[test]
fn reports_what_is_not_supported() {
    for (statements, feature) in [
        ("var m map[int]int", "maps"),
        ("g := fmt.Println", "functions of `fmt` as values"),
        ("type t[p any] int", "generic types"),
        (
            "type t []t; var z t",
            "types that consist only of lists of themselves",
        ),
        (
            "type t struct{ a, b, c, d, e, f, g, h, i, j string }; type w struct { a, b, c, d, e, f, g, h, i, j t }; var z struct { a, b, c, d w }",
            "types this large",
        ),
        ("var z struct{ a [1<<40]int }", "arrays this large"),
        ("go f(1)", "goroutines"),
        ("defer f(1)", "`defer`"),
        ("goto L", "`goto`"),
        ("panic(1)", "`panic`"),
        ("x = min(1, 2)", "`min`"),
        ("var e error", "`error`"),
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
        ("package main; func (t T) f() {}", Semantic, "undefined: T"),
        (
            "package main; func (a, b int) f() {}",
            Syntax,
            "a method must have exactly one receiver",
        ),
        (
            "package main; func f[T any]() {}",
            Unsupported,
            "generic functions",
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
        (
            "package main; var a = b; var b = a",
            Semantic,
            "initialization cycle or refers to a",
        ),
        (
            "package main; var a int = f(); func f() int { return a }",
            Semantic,
            "initialization cycle for a",
        ),
        (
            "package main; var a = f(); func f() int { return g() }; func g() int { return a }",
            Semantic,
            "initialization cycle for a",
        ),
        (
            "package main; var a, b = 1",
            Semantic,
            "assignment mismatch: 2 on the left but 1 on the right",
        ),
        (
            "package main; var a = nil",
            Semantic,
            "use of untyped nil in assignment",
        ),
        (
            "package main; var main = 1",
            Semantic,
            "cannot declare main - must be func",
        ),
        (
            "package main; func f(a ...int, b int) {}",
            Syntax,
            "can only use ... with final parameter in list",
        ),
        (
            "package main; func f() (a int, b bool) { { a := 1; _ = a; return } }",
            Semantic,
            "result parameter a not in scope at return",
        ),
        (
            "package main; func f() (int, int) { return 1 }",
            Semantic,
            "not enough return values",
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

/// The library does not see the names of the program, which can redefine everything it uses.
#[test]
fn programs_can_redefine_what_the_library_uses() {
    let source = "package main
        const int64, len = 1, 2
        func append() {}
        func runesOf() {}
        func byte(x int) string { return string(rune(x)) }
        func main() { _ = []rune(byte(65)); append(); runesOf(); _ = int64 + len }";
    if let Err(error) = compile_file(source) {
        panic!("{error}");
    }
}

/// Everything at the limit of nesting has to fit into the stack.
#[test]
fn deeply_nested_lists_compile() {
    let statements = [
        format!("x = {}0{}", "l[".repeat(190), "]".repeat(190)),
        format!("var z {}int; _ = z", "[2]".repeat(35)),
        format!("s = {}s", "s + ".repeat(190)),
        format!("var z {}int; fmt.Println(z)", "[]".repeat(190)),
        format!("var z {}int; _ = {}z", "*".repeat(180), "*".repeat(180)),
        format!("{}{}", "func() { x++; ".repeat(60), "}()".repeat(60)),
        format!(
            "var z {}int{}; z2 := z; fmt.Println(z2 == z, z)",
            "struct{ a ".repeat(90),
            " }".repeat(90)
        ),
        format!(
            "{}for range l {{ {}",
            "for _, x = range l { ".repeat(60),
            "}".repeat(61)
        ),
    ];
    let thread = std::thread::Builder::new().stack_size(16 << 20);
    let compile = move || {
        for statements in statements {
            if let Err(error) = compile_body(&statements) {
                panic!("{statements}: {error}");
            }
        }
    };
    thread.spawn(compile).unwrap().join().unwrap();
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
        (
            format!("x = {}0{}", "l[".repeat(5000), "]".repeat(5000)),
            deep,
        ),
        (format!("var z {}int", "[]".repeat(5000)), deep),
        (format!("_ = []int{}", "{".repeat(5000)), deep),
        (format!("_ = {}", "func() { _ = ".repeat(5000)), deep),
        (
            format!("_ = {}x", "&*".to_owned() + &"*".repeat(5000)),
            deep,
        ),
        (format!("var z {}int", "*".repeat(5000)), deep),
        (format!("var z {}", "struct{ a ".repeat(5000)), deep),
        (format!("_ = x{}", ".a".repeat(5000)), deep),
        (format!("_ = f{}", "(1)".repeat(5000)), deep),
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

/// Go's compiler agrees on all of these.
#[test]
fn accepts_structures_pointers_and_functions() {
    for declarations in [
        "type T struct{ t *T; s []T; f func(T) T }",
        "type U []T; type T struct{ u U }",
        "type T struct{}; func (t *T) m() {}; func f() { (&T{}).m(); var t T; t.m() }",
        "type T struct{}; func (t *T) m() {}; func f() { _ = (*T).m; g := (*T).m; g(nil) }",
        "type A struct{ x int }; type B struct{ x int }; type C struct { A; B }; func f() { var c C; _ = c.A.x }",
        "func f() { x := 1; func() { _ = x }() }",
        "func f() { var g func(); _ = g == nil }",
        "func g(a int) (int, int) { return a, a }; func f() { h := g; a, b := h(1); _, _ = a, b }",
        "type C int; func f() { var c C = 1; _ = c + 2; _ = int(c) + 3 }",
        "type S string; func f() { var s S = \"a\"; s += \"b\"; _ = s == \"ab\"; const c = \"x\"; s = c }",
        "type B bool; func f() { var b B = 1 == 1; b = b && true; b = !b; if b { } }",
        "type L []int; func f() { var l L = []int{1}; l = append(l, 2); var m []int = l; _ = m; for range l { } }",
        "func f() { type T struct{ a int }; _ = T{1}.a }",
        "func f() { type T struct{ next *T }; _ = T{} }",
        "type T struct{ a int \"tag\" }; type U struct { a int }; func f() { _ = U(T{1}) }",
        "func f() { if x := (struct{ a int }{1}); x.a == 1 { } }",
        "type T struct{ a int }; func f() { if (T{1}) == (T{1}) { } }",
        "type T struct{ a int }; func f() { for _, t := range []T{{1}} { _ = t } }",
        "type T struct{ a int }; func f() { _ = []*T{{1}, nil}; _ = [...]T{{2}} }",
        "func f() { var a [3]int; p := &a; _, _ = p[1], p[:2]; for i := range p { _ = i }; const n = len(p); _ = n }",
        "func f() { p := new(int); *p++; (*p)--; p = nil; q := &p; **q = 1 }",
        "type I = int; type T struct{ I; *S }; type S struct{ v int }; func f() { t := T{I: 1, S: &S{2}}; t.I++; t.v = 3; _ = t }",
        "type T struct{ int }; func f() { t := T{int: 1}; t.int++ }",
        "type T struct{}; func (T) m(int, string) {}; func (*T) n() {}; func (_ T) o() {}; func f() { T{}.m(1, \"\") }",
        "type T struct{}; func (t T) _() {}; func (t T) _() {}",
        "type T struct{ f func(int) int }; func f() { t := T{func(i int) int { return i }}; _ = t.f(1) }",
        "type T struct{ f func(int) int }; func (t T) g() int { return t.f(2) }; var h = T.g",
        "var a = g(); var b = 1; func g() int { return T{}.m() }; type T struct{}; func (T) m() int { return b }",
        "const c = len([3]int{}); type T struct{ a [c]int; b [len(T2{}.x)]int }; type T2 struct{ x [2]int }",
        "type T [N]int; const N = 3; func f() { var t T; t[2] = 1; _ = t == T{1: 2}; _ = [3]int(t) }",
        "type T struct { a, b int; }; func f() { var t T; t.a, t.b = t.b, 1; p := &t.a; *p = 2 }",
        "func f() { x := 1; { x := x + 1; _ = &x }; _ = x }",
        "func f(a int, b ...string) { g := f; g(1); g(1, \"a\"); g(1, []string{\"b\"}...) }",
        "func f() { func() {}() ; func(a int) { _ = a }(1) }",
        "type F func(F) F; func f() { var g F; g = func(h F) F { return h }; _ = g(g) }",
        "type T struct{ x int }; func (t T) set() { t.x = 1 }; func f() { a := []T{{}}; a[0].set(); a[0].x++; }",
        "type T struct{ x int }; func g() *T { return &T{} }; func f() { g().x = 1; _ = g().x; *g() = T{} }",
        "type T struct{ x int }; func (t *T) p() *T { return t }; func f() { var t T; t.p().p().x++ }",
        "func f() { new := 1; _ = new }",
        "func f() { var p *struct{ a, b int }; _ = p.a; p = &struct{ a, b int }{1, 2} }",
        "type A struct{ B }; type B struct{ *A; n int }; func f() { var a A; _ = a.n; _ = a.A }",
        "func f() (x int) { defer1 := func() { x++ }; defer1(); return }",
        "func f() (x int) { func() { return }(); return x }",
        "type T struct{ a int }; func f() { t := T{}; t.a = 1 }",
        "type T struct{ a int }; func f() { var t *T; t.a = 1 }",
        "type T int; func (t T) String() string { return \"\" }; func f() { var s string = T(1).String(); _ = s }",
        "type T struct{ a int }; func f() { t := &T{}; pp := &t; (*pp).a = 1; (**pp).a = 2 }",
        "type T struct{ x, y int }; func f() { switch (T{1, 2}) { case T{1, 2}: } }",
        "type T struct{ A, B int; }; var t = T{A: 1}; var p = &t.B; func f() { *p = 2; t = T{}; q := &t; q.A = 2 }",
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        if let Err(error) = compile_file(&source) {
            panic!("{declarations}: {error}");
        }
    }
}

/// Go's compiler rejects all of these, in other words.
#[test]
fn rejects_wrong_structures_pointers_and_functions() {
    for (declarations, message) in [
        (
            "type T struct{ a int }; func f() { t := T{b: 1}; _ = t }",
            "unknown field b in struct literal of type T",
        ),
        (
            "type T struct{ a, b int }; func f() { _ = T{1} }",
            "too few values in struct literal of type T",
        ),
        (
            "type T struct{ a, b int }; func f() { _ = T{1, 2, 3} }",
            "too many values in struct literal of type T",
        ),
        (
            "type T struct{ a, b int }; func f() { _ = T{a: 1, 2} }",
            "mixture of field:value and value elements in struct literal",
        ),
        (
            "type T struct{ a, b int }; func f() { _ = T{a: 1, a: 2} }",
            "duplicate field name a in struct literal",
        ),
        ("type T struct{ a int; a string }", "a redeclared"),
        ("type T struct{ t T }", "invalid recursive type T"),
        ("type T struct{ t [2]T }", "invalid recursive type T"),
        (
            "type A struct{ b B }; type B struct{ a A }",
            "invalid recursive type A",
        ),
        ("type T T", "invalid recursive type T"),
        ("type A B; type B A", "invalid recursive type A"),
        ("type A = B; type B = A", "invalid recursive type A"),
        (
            "func f() { var x int; x.y = 1 }",
            "y undefined (type int has no field or method y)",
        ),
        (
            "type T struct{ a int }; func f() { var t T; t.c() }",
            "c undefined (type T has no field or method c)",
        ),
        (
            "type T struct{}; func (t T) m() {}; func (t *T) m() {}",
            "method T.m already declared",
        ),
        (
            "type T struct{ m int }; func (t T) m() {}",
            "field and method with the same name m",
        ),
        ("func (i int) m() {}", "invalid receiver type int"),
        (
            "type P *int; func (p P) m() {}",
            "invalid receiver type P (pointer type)",
        ),
        (
            "type T struct{}; func (t *T) m() {}; func f() { T{}.m() }",
            "cannot call a pointer method on a value of type T",
        ),
        (
            "type T struct{}; func (t *T) m() {}; func f() { _ = T.m }",
            "invalid method expression T.m (needs pointer receiver)",
        ),
        (
            "type A struct{ x int }; type B struct{ x int }; type C struct { A; B }; func f() { var c C; _ = c.x }",
            "ambiguous selector x of type C",
        ),
        (
            "func f() { p := 1; _ = *p }",
            "cannot indirect a value of type int",
        ),
        (
            "func f() { _ = &1 }",
            "cannot take address of a value of type untyped int",
        ),
        (
            "func f() { _ = &f() }",
            "a call without a value is used as value",
        ),
        (
            "func g() int { return 1 }; func f() { _ = &g() }",
            "cannot take address of a value of type int",
        ),
        ("func f() { x := 1; p := &x }", "declared and not used: p"),
        (
            "func f() { x := 1; func() { x = 2 }() }",
            "declared and not used: x",
        ),
        (
            "func f() { g := func() { return 1 }; g() }",
            "too many return values",
        ),
        ("func f() { g := func() int { }; g() }", "missing return"),
        (
            "func f() { g := func() { y := 1 }; g() }",
            "declared and not used: y",
        ),
        (
            "func f() { for { func() { break }() } }",
            "break is not in a loop or switch",
        ),
        (
            "func f() { L: for { func() { break L }() } }",
            "break label not defined: L",
        ),
        (
            "func f() { var g func(); _ = g == g }",
            "operator == not defined on values of type func()",
        ),
        ("func f() { g := f; g(1) }", "too many arguments in call"),
        (
            "func f() { var g func(int) = f; _ = g }",
            "cannot use a value of type func() as func(int) in variable declaration",
        ),
        (
            "type C int; func f() { var c C = 1; var i int = c; _ = i }",
            "cannot use a value of type C as int in variable declaration",
        ),
        (
            "type C int; func f() { var c C = 1; i := 2; _ = c + i }",
            "mismatched types C and int for +",
        ),
        (
            "type S string; func f() { var s S = \"a\"; s += \"b\"; _ = s == \"ab\"; var t string = s; _ = t }",
            "cannot use a value of type S as string in variable declaration",
        ),
        (
            "type S string; func f() { const c string = \"x\"; var s S = c; _ = s }",
            "cannot use a value of type string as S in variable declaration",
        ),
        (
            "type B bool; func f() { x := 1 == 1; var b B = x; _ = b }",
            "cannot use a value of type bool as B in variable declaration",
        ),
        (
            "type L []int; type M []int; func f() { var l L; var m M = l; _ = m }",
            "cannot use a value of type L as M in variable declaration",
        ),
        (
            "type T struct{ f []int }; func f() { _ = T{} == T{} }",
            "operator == not defined on values of type T",
        ),
        (
            "type T struct{ f func() }; func f() { var a, b T; _ = a == b }",
            "operator == not defined on values of type T",
        ),
        (
            "func f() { type T struct{ next T }; _ = T{} }",
            "invalid recursive type T",
        ),
        (
            "func f() { x := struct{ a int }{1}; x.a++; _ = struct{ b int }(x) }",
            "cannot convert a value of type struct{a int} to struct{b int}",
        ),
        (
            "type T struct{ a int \"tag\" }; type U struct { a int }; func f() { var u U = T{1}; _ = u }",
            "cannot use a value of type T as U in variable declaration",
        ),
        (
            "type T struct{ a int }; func f() { _ = [][]T{{{1}}}; _ = T{{1}} }",
            "missing type in composite literal",
        ),
        (
            "func f() { var a [3]int; p := &a; _ = p[5] }",
            "index 5 out of bounds [0:3]",
        ),
        (
            "func f() { p := new(int); p++ }",
            "mismatched types *int and untyped int for +",
        ),
        (
            "func f() { p := new(int); q := new(string); _ = p == q }",
            "mismatched types *int and *string for ==",
        ),
        (
            "type T struct{ *P }; type P *int",
            "embedded field type cannot be a pointer",
        ),
        (
            "type T struct{ _ int; _ string; a int }; func f() { t := T{a: 1}; _ = t._ }",
            "ambiguous selector _ of type T",
        ),
        (
            "var a = func() int { return b }(); var b = a",
            "initialization cycle or refers to a",
        ),
        (
            "var a = T.m; var b = 1; type T struct{}; func (T) m() int { _ = a; return b }",
            "initialization cycle for a",
        ),
        (
            "func f() { func() {} }",
            "a value of type func() is not used",
        ),
        (
            "type T struct{ x int }; func g() T { return T{} }; func f() { g().x = 1 }",
            "cannot assign to a value of type int",
        ),
        (
            "func f() { _ = new(1, 2) }",
            "wrong number of arguments in call",
        ),
        (
            "func f() { _ = new(); }",
            "wrong number of arguments in call",
        ),
        (
            "type T struct{}; func f() { var t T; t = nil }",
            "cannot use a value of type untyped nil as T in assignment",
        ),
        (
            "func f() { x := nil; _ = x }",
            "use of untyped nil in assignment",
        ),
        (
            "func f() { var p *int = 0; _ = p }",
            "cannot use a value of type untyped int as *int in variable declaration",
        ),
        (
            "type T [2][]int; func f() { var a, b T; _ = a == b }",
            "operator == not defined on values of type T",
        ),
        (
            "func f() { a := [2]int{}; b := a[:]; b[0] = 1; a.x = 1 }",
            "x undefined (type [2]int has no field or method x)",
        ),
        (
            "func f() { x := 5; p := &x; p.y = 1 }",
            "y undefined (type *int has no field or method y)",
        ),
        (
            "type T struct{ a int }; func f() { t := &T{}; pp := &t; pp.a = 1 }",
            "a undefined (type **T has no field or method a)",
        ),
        (
            "type P *T; type T struct{ a int }; func (T) m() {}; func f() { var p P; _ = p.a; p.m() }",
            "m undefined (type P has no field or method m)",
        ),
        (
            "func f() { a, b := 1, func() int { return a }; _ = b }",
            "undefined: a",
        ),
        (
            "func f() { var f2 = func(n int) int { return f2(n) }; _ = f2 }",
            "undefined: f2",
        ),
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        assert_rejected(compile_file(&source), &source, Semantic, message);
    }
}
