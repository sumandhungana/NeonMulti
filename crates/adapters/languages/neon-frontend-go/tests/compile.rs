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
        (
            "for range func(func() bool) {} { }",
            "`range` over functions",
        ),
        ("g := fmt.Scan", "`fmt.Scan`"),
        ("_ = error.Error", "methods of interfaces as functions"),
        ("panic := 1", "another meaning for `panic`"),
        (
            "defer copy(l, l)",
            "`copy`, `delete` and `clear` with `defer`",
        ),
        ("type t[p any] int", "generic types in functions"),
        (
            "type t []t; var z t",
            "types that consist only of lists of themselves",
        ),
        (
            "type t struct{ a, b, c, d, e, f, g, h, i, j string }; type w struct { a, b, c, d, e, f, g, h, i, j t }; var z struct { a, b, c, d w }",
            "types this large",
        ),
        ("var z struct{ a [1<<40]int }", "arrays this large"),
        (
            "<-chan int(nil)",
            "conversions after `<-` without parentheses around the type",
        ),
        ("go copy(l, l)", "`copy`, `delete` and `clear` with `go`"),
        ("goto L", "`goto`"),
        ("x = min(1, 2)", "`min`"),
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
        format!("{}{}", "defer func() { x++; ".repeat(60), "}()".repeat(60)),
        format!("var z any = x; _ = z{}", ".(any)".repeat(180)),
        format!("var z {}int; fmt.Println(z)", "map[int]".repeat(60)),
        format!(
            "var z any; {}{}",
            "switch z := z.(type) { default: _ = z; ".repeat(60),
            "}".repeat(60)
        ),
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
        (format!("_ = x{}", ".(any)".repeat(5000)), deep),
        (format!("var z {}", "interface{ m(".repeat(5000)), deep),
        (format!("defer {}", "func() { defer ".repeat(5000)), deep),
        (format!("var z {}int", "map[int]".repeat(5000)), deep),
        (format!("_ = map[int]int{}", "{1:".repeat(5000)), deep),
        (format!("_ = x{}", "[int]".repeat(5000)), deep),
        (format!("var z {}", "t[".repeat(5000)), deep),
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
            "invalid receiver type P (pointer or interface type)",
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

/// Go's compiler agrees on all of these.
#[test]
fn accepts_interfaces_and_deferred_calls() {
    for declarations in [
        "type I interface{ M() }; type T struct{}; func (*T) M() {}; func f() { var i I = &T{}; i.M() }",
        "type I interface{ M() }; func f() { var i I = nil; _ = i == nil }",
        "type I interface{ M() }; type J interface{ I; N() }; func f() { var j J; var i I = j; _ = i }",
        "type I interface{ M() }; type J interface{ I; N() }; func f() { var i I; j := i.(J); _ = j }",
        "type I interface{ M() }; type J interface{ I; M() }",
        "type I interface{ M() I }; type T struct{}; func (t T) M() I { return t }; func f() { var i I = T{}; i.M().M() }",
        "func f() { var a any = 1; _ = a.(int) + 1; s, ok := a.(string); _, _ = s, ok }",
        "func f() { var a any; switch x := a.(type) { case int: _ = x + 1; case string: _ = x + \"a\" } }",
        "func f() { var a any; switch a.(type) { case nil: case error: default: } }",
        "func f() { var a any; switch x := a.(type) { default: _ = x } }",
        "func f() { var a any; switch a := a.(type) { case int: a++; _ = a } }",
        "func f() { defer func() {}() }",
        "func f() { defer recover(); defer panic(1) }",
        "func f() int { panic(\"x\") }",
        "func f(a any) int { switch a.(type) { case int: return 1; default: panic(a) } }",
        "func f(a any) int { switch a.(type) { case int: break; default: return 1 }; return 2 }",
        "func f() { x := recover(); _ = x }",
        "func f() (err error) { return }",
        "func f() error { return nil }",
        "type E struct{}; func (E) Error() string { return \"\" }; func f() error { return E{} }",
        "type E string; func (e E) Error() string { return string(e) }; func f() error { return E(\"x\") }",
        "func f() { var a, b any; _ = a == b; _ = a == 1; _ = \"x\" == a }",
        "type I interface{ M() }; func f() { var i I; var a any = i; _ = a == i }",
        "type T struct{ error }; func f() { var t T; _ = t.Error(); var e error = t; _ = e }",
        "type A interface{ M() }; type T struct{ A }; func (T) M() {}; func f() { T{}.M(); T{}.A.M() }",
        "type A interface{ M() }; type B interface{ M() }; func f() { var a A; var b B = a; _ = b }",
        "func f() { var p *any; _ = *p; a := any(3); p = &a; *p = \"x\" }",
        "func f() { fs := []any{f, 1, nil, []any{}}; for _, x := range fs { _ = x } }",
        "func g(xs ...any) int { return len(xs) }; func f() { g(); g(1, \"a\", nil); g([]any{1}...); g([]int{1}) }",
        "func f() { var x interface{ M() int }; _ = x.M() + 1 }",
        "func f() { var x interface{ M() int }; g := x.M; _ = g }",
        "type I interface{ M() }; type T struct{}; func (t T) M() {}; var _ I = T{}; var _ I = (*T)(nil)",
        "type I = interface{ M() }; func f(i I) { i.M() }",
        "type I interface{ M(x int) (y string, e error) }; type T int; func (t T) M(z int) (string, error) { return \"\", nil }; var i I = T(1)",
        "func f() { for { defer func() { if r := recover(); r != nil { return } }() } }",
        "func f() (a, b int) { defer func() { a, b = b, a }(); return 1, 2 }",
        "func f() { var e error; if e, ok := e.(interface{ Is(error) bool }); ok { e.Is(nil) } }",
        "func f() { var a any = 1; var ok bool; var x int; x, ok = a.(int); _, _ = x, ok }",
        "func f() { var a any = 1; type B bool; var ok B; _, ok = a.(int); _ = ok }",
        "func f() { var a any = 1 << 3; var b any = 1.5; var c any = 'a'; _, _, _ = a, b, c }",
        "func f() { switch a := any(1); a { case 1, \"x\", nil: } }",
        "func f() { any := 1; _ = any }",
        "type error int; func f() { var e error = 1; _ = e }",
        "type T struct{ a any }; func f() { _ = T{1} == T{\"x\"}; _ = [2]any{} == [2]any{1} }",
        "var x any = f(); func f() int { return 1 }; var y = x.(int)",
        "var e = g().Error(); func g() error { return T{} }; type T struct{}; func (T) Error() string { return v }; var v = \"a\"",
        "func f() { func() { recover() }(); go1 := 1; _ = go1 }",
        "type N interface{ Next() N; Val() int }; type L struct{ n *L }; func (l *L) Next() N { return l.n }; func (l *L) Val() int { return 1 }; func f() { var n N = &L{}; for n != nil { n = n.Next() } }",
        "type A interface{ B() B }; type B interface{ A() A }; func f(a A) { a.B().A().B() }",
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        if let Err(error) = compile_file(&source) {
            panic!("{declarations}: {error}");
        }
    }
}

/// Go's compiler rejects all of these, in other words.
#[test]
fn rejects_wrong_interfaces_and_deferred_calls() {
    for (declarations, message) in [
        (
            "type I interface{ M() }; type T struct{}; func f() { var i I = T{}; _ = i }",
            "cannot use a value of type T as I in variable declaration: missing method M",
        ),
        (
            "type I interface{ M() }; type T struct{}; func (*T) M() {}; func f() { var i I = T{}; _ = i }",
            "cannot use a value of type T as I in variable declaration: missing method M",
        ),
        (
            "type I interface{ M() }; type T struct{}; func (T) M(int) {}; func f() { var i I = T{}; _ = i }",
            "cannot use a value of type T as I in variable declaration: missing method M",
        ),
        (
            "type I interface{ M() }; func f() { var i I; i.N() }",
            "N undefined (type I has no field or method N)",
        ),
        (
            "type I interface{ M() }; type J interface{ I; N() }; func f() { var i I; var j J = i; _ = j }",
            "cannot use a value of type I as J in variable declaration: missing method N",
        ),
        ("type I interface{ M(); M() }", "duplicate method M"),
        (
            "type I interface{ M() }; type J interface{ I; M(int) }",
            "duplicate method with another signature",
        ),
        (
            "func f() { x := 1; _ = x.(int) }",
            "a value of type int is not an interface",
        ),
        (
            "func f() { var a any = 1; _ = a + 1 }",
            "mismatched types any and untyped int for +",
        ),
        (
            "func f() { var a any = 1; var i int = a; _ = i }",
            "cannot use a value of type any as int in variable declaration",
        ),
        (
            "type I interface{ M() }; type T struct{}; func f() { var i I; _ = i.(T) }",
            "impossible type assertion: T has no method M",
        ),
        (
            "type I interface{ M() }; type T struct{}; func f() { var i I; switch i.(type) { case T: } }",
            "impossible type assertion: T has no method M",
        ),
        (
            "func f() { var a any; switch x := a.(type) { case int: } }",
            "declared and not used: x",
        ),
        (
            "func f() { var a any; switch x := a.(type) { case int, string: _ = x + 1 } }",
            "mismatched types any and untyped int for +",
        ),
        (
            "func f() { var a any; switch a.(type) { case int, int: } }",
            "duplicate case int in type switch",
        ),
        (
            "func f() { var a any; switch a.(type) { case 1: } }",
            "a case of a type switch must be a type",
        ),
        (
            "func f() { var a any; switch a.(type) { case int: fallthrough; case string: } }",
            "cannot fallthrough in type switch",
        ),
        (
            "func f() { x := 1; switch x.(type) { } }",
            "a value of type int is not an interface",
        ),
        (
            "func f() { var a any; _ = a.(type) }",
            "use of .(type) outside type switch",
        ),
        (
            "func f() { defer 1 }",
            "expression in defer must be function call",
        ),
        (
            "func f() { defer func() {} }",
            "expression in defer must be function call",
        ),
        (
            "func f() { defer len(\"a\") }",
            "defer discards the result of this function",
        ),
        (
            "func f() { defer int(3) }",
            "defer needs a function call, not a conversion",
        ),
        (
            "func f(a any) int { switch a.(type) { case int: return 1 } }",
            "missing return",
        ),
        ("func f() { panic() }", "wrong number of arguments in call"),
        (
            "func f() { x := panic(1); _ = x }",
            "a call without a value is used as value",
        ),
        (
            "func f() { recover(1) }",
            "wrong number of arguments in call",
        ),
        (
            "func f() error { return \"x\" }",
            "cannot use a value of type string as error in return statement: missing method Error",
        ),
        (
            "type E struct{}; func (*E) Error() string { return \"\" }; func f() error { return E{} }",
            "cannot use a value of type E as error in return statement: missing method Error",
        ),
        (
            "func f() { var a any; _ = a == []int{} }",
            "operator == not defined on values of type []int",
        ),
        (
            "type I interface{ M() }; func f() { var i I; _ = i == 1 }",
            "mismatched types I and untyped int for ==",
        ),
        (
            "type I interface{ M() }; type J interface{ N() }; func f() { var i I; var j J; _ = i == j }",
            "mismatched types I and J for ==",
        ),
        (
            "type I interface{ m() }; func (i I) x() {}",
            "invalid receiver type I (pointer or interface type)",
        ),
        (
            "type A interface{ M() }; type B interface{ M() }; type T struct{ A; B }; func f() { T{}.M() }",
            "ambiguous selector M of type T",
        ),
        (
            "func g(xs ...any) int { return len(xs) }; func f() { g([]int{1}...) }",
            "cannot use a value of type []int as []any in argument",
        ),
        (
            "type I interface{ M() }; type T struct{}; var _ I = T{}",
            "cannot use a value of type T as I in variable declaration: missing method M",
        ),
        (
            "type I interface{ _() }",
            "methods must have a unique non-blank name",
        ),
        (
            "type I interface{ a int }",
            "unexpected `int`, expected the end of the statement",
        ),
        (
            "func f() { var a any = 1; x, y, z := a.(int); _, _, _ = x, y, z }",
            "assignment mismatch: 3 on the left but 1 on the right",
        ),
        (
            "func f() { var a any = 1; g := func(int, bool) {}; g(a.(int)) }",
            "not enough arguments in call",
        ),
        (
            "func f() { var a any = 1 << 70; _ = a }",
            "constant 1180591620717411303424 overflows int",
        ),
        (
            "func f() { switch a := any(1); a { case []int{}: } }",
            "operator == not defined on values of type []int",
        ),
        (
            "func f() { defer func() { x := 1 }() }",
            "declared and not used: x",
        ),
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        match compile_file(&source) {
            Ok(_) => panic!("accepted {declarations}"),
            Err(error) => assert_eq!(error.message, message, "{declarations}"),
        }
    }
}

/// Go's compiler agrees on all of these.
#[test]
fn accepts_maps_and_generic_code() {
    for declarations in [
        "func f() { var m map[string]int; m[\"a\"] = 1; m[\"a\"]++; _ = m[\"b\"]; delete(m, \"a\") }",
        "type K struct{ s [2]string }; func f() { var m map[K]int; _ = m }",
        "type P struct{ x int }; func f() { m := map[string]*P{}; m[\"a\"].x = 1; m[\"a\"] = &P{} }",
        "func f() { m := map[string][]int{}; m[\"a\"][0] = 1; m[\"b\"] = append(m[\"b\"], 2) }",
        "func f() { m := map[string]int{}; _ = m == nil; m = nil }",
        "func f() { m := map[string]int{}; v, ok := m[\"a\"]; _, _ = v, ok; var b bool; v, b = m[\"b\"]; _ = b }",
        "func f() { m := map[string]int{}; for k, v := range m { _, _ = k, v }; for k := range m { _ = k }; for range m { } }",
        "func f() { var m map[any]int; m[1] = 2; m[\"a\"] = 3; m[nil] = 1 }",
        "type M map[string]M; func f() { m := M{\"a\": {\"b\": nil}}; _ = m[\"a\"][\"b\"] }",
        "func f() { m := map[string]struct{}{\"a\": {}}; _, ok := m[\"a\"]; _ = ok }",
        "func f() { m := map[[2]int]string{{1, 2}: \"a\"}; _ = m; n := map[string]*[]int{\"a\": {1}}; _ = n }",
        "func F[T any](x T) T { return x }; func f() { _ = F(1); _ = F(\"a\"); _ = F[int](2); var g = F[string]; _ = g }",
        "func F[T any](a, b T) {}; func f() { F(1, 2.5); F(1, 'a') }",
        "func F[T any](a, b T) {}; func f() { var x int8; F(x, 1); F(1, x) }",
        "func F[T int | string](a T) T { return a + a }",
        "func F[T ~int | ~float64](a T) T { return a*2 - 1 }",
        "func F[T comparable](a T) bool { return a == a }",
        "func F[T comparable](a T) {}; func f() { var x any; F(x) }",
        "func F[T interface{ M() }](a T) { a.M() }; type A struct{}; func (A) M() {}; func f() { F(A{}) }",
        "type L[T any] struct{ v T }; func (l L[T]) Get() T { return l.v }; func f() { l := L[int]{1}; var x int = l.Get(); _ = x }",
        "type L[T any] struct{ next *L[T] }; func (l *L[T]) Len() int { if l == nil { return 0 }; return 1 + l.next.Len() }; func f() { var l *L[int]; _ = l.Len() }",
        "type L[T any] []T; func f() { l := L[int]{1, 2}; l = append(l, 3); for _, v := range l { _ = v }; _ = l[0] }",
        "type L[T any] []T; func Len[T any](l L[T]) int { return len(l) }; func f() { _ = Len(L[int]{}); _ = Len([]int{}) }",
        "type P[A, B any] struct { a A; b B }; func Swap[A, B any](p P[A, B]) P[B, A] { return P[B, A]{p.b, p.a} }; func f() { q := Swap(P[int, string]{1, \"a\"}); var s string = q.a; _ = s }",
        "func F[S ~[]E, E any](s S) E { return s[0] }; type I []int; func f() { var x int = F(I{1}); _ = x }",
        "func F[M ~map[K]V, K comparable, V any](m M) (k K, v V) { return }; func f() { k, v := F(map[string]int{}); _ = k + \"a\"; _ = v + 1 }",
        "func F[T any](f func(T) T) {}; func f() { F(func(i int) int { return i }) }",
        "func F[T any](x T) { switch any(x).(type) { case int: case T: case string: } }; func f() { F(1); F(\"a\") }",
        "func F[T string | []byte](x T) int { return len(x) }; func f() { _ = F(\"a\"); _ = F([]byte{}) }",
        "func F[T int | float64, U int8 | int](x T) U { return U(x) }; func f() { _ = F[int, int8](3) }",
        "func F[T *int | []int](x T) { x = nil; _ = x == nil }",
        "func F[T any](x T) { type L struct { v T }; _ = L{x} }",
        "func F[T int](x T) T { return x + 1 }; func f() { _ = F(2) }",
        "type C interface{ comparable; M() }; func F[T C](x T) { x.M(); _ = x == x }",
        "type A[T any] struct{ B[T] }; type B[T any] struct{ v T }; func (b *B[T]) Set(v T) { b.v = v }; func f() { var a A[int]; a.Set(1); _ = a.v; _ = a.B.v }",
        "func F[T ~func(int) int](x T) int { return x(1) }; func f() { _ = F(func(i int) int { return i }) }",
        "type S[T any] struct{}; func (s S[int]) M(x int) {}; func f() { S[string]{}.M(\"a\") }",
        "type S[T any] struct{}; func (S[_]) M() {}; func f() { S[string]{}.M(); g := S[int].M; g(S[int]{}) }",
        "var v = F(2); func F[T any](x T) T { _ = w; return x }; var w = 1",
        "func F[K comparable, V any](m map[K]V) []K { var r []K; for k := range m { r = append(r, k) }; return r }; func f() { _ = F(map[string]int{}); _ = F(map[string]bool{\"a\": true})[0] + \"b\" }",
        "type Q[T any] struct{ items []T }; func (q *Q[T]) Pop() (v T, ok bool) { if len(q.items) == 0 { return }; v = q.items[0]; q.items = q.items[1:]; return v, true }; func f() { q := &Q[string]{}; s, ok := q.Pop(); _ = s + \"a\"; _ = !ok }",
        "type S[T any] struct{}; func (S[T]) _() {}; func (S[T]) _() {}",
        "func F[T ~int](x T) { var a [3]int; _ = a[x]; _ = 1 << x; for range x { }; _ = make([]int, x) }",
        "func F[T ~string](x T) { for i, r := range x { _, _ = i, r }; _ = x[0]; _ = x[1:]; _ = x + \"a\"; _ = []byte(x) }",
        "func F[T ~bool](x T) { if x { }; _ = !x; _ = x && true }",
        "func F[T float32 | float64](x T) T { return x / 2.5 }",
        "func F[T int | uint](x T) T { x++; x <<= 2; x |= 1; return ^x }",
        "func F[T any](x T) { defer func() { recover(); _ = x }() }",
        "type T1[P any] struct{ f func(P) P; m map[string]P; c [2]P; p *P; a any }; func f() { x := T1[int]{f: func(i int) int { return i }}; _ = x.f(1) + x.m[\"a\"] + x.c[0] + *x.p }",
        "type N[T any] interface{ Next() N[T]; Val() T }; type I struct{}; func (I) Next() N[int] { return nil }; func (I) Val() int { return 0 }; func f() { var n N[int] = I{}; _ = n.Next() }",
        "func F[T any](x T) { G[T](x); G(x); H(&x) }; func G[U any](u U) {}; func H[U any](u *U) {}; func f() { F(1) }",
        "func F[T any](x, y T) bool { return any(x) == any(y) }; func f() { _ = F(1, 2) }",
        "func F[E comparable](s []E) map[E]int { m := make(map[E]int); for i, e := range s { m[e] = i }; return m }; func f() { _ = F([]string{\"a\"})[\"a\"] }",
        "type Opt[T any] func(*T); func New[T any](opts ...Opt[T]) *T { t := new(T); for _, o := range opts { o(t) }; return t }; type C struct{ n int }; func W(n int) Opt[C] { return func(c *C) { c.n = n } }; func f() { _ = New(W(1)).n }",
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        if let Err(error) = compile_file(&source) {
            panic!("{declarations}: {error}");
        }
    }
}

/// Go's compiler rejects all of these, in other words. Most are wrong even if nothing uses them.
#[test]
fn rejects_wrong_maps_and_generic_code() {
    for (declarations, message) in [
        (
            "func f() { var m map[[]int]int; _ = m }",
            "invalid map key type []int",
        ),
        (
            "type K struct{ s []int }; func f() { var m map[K]int; _ = m }",
            "invalid map key type K",
        ),
        (
            "func f() { m := map[string]int{\"a\": 1, \"a\": 2}; _ = m }",
            "duplicate key \"a\" in map literal",
        ),
        (
            "func f() { m := map[string]int{\"a\"}; _ = m }",
            "missing key in map literal",
        ),
        (
            "func f() { m := map[string]int{1: 2}; _ = m }",
            "cannot use a value of type untyped int as string in map literal",
        ),
        (
            "func f() { m := map[string]int{}; _ = m[1] }",
            "cannot use a value of type untyped int as string in map index",
        ),
        (
            "func f() { m := map[string]int{}; _ = &m[\"a\"] }",
            "cannot take address of a value of type int",
        ),
        (
            "type P struct{ x int }; func f() { m := map[string]P{}; m[\"a\"].x = 1 }",
            "cannot assign to a value of type int",
        ),
        (
            "type P struct{ x int }; func (p *P) s() {}; func f() { m := map[string]P{}; m[\"a\"].s() }",
            "cannot call a pointer method on a value of type P",
        ),
        (
            "func f() { m := map[string][2]int{}; m[\"a\"][0] = 1 }",
            "cannot assign to a value of type int",
        ),
        (
            "func f() { m := map[string]int{}; _ = m == m }",
            "operator == not defined on values of type map[string]int",
        ),
        (
            "func f() { m := map[string]int{}; a, b, c := m[\"a\"]; _, _, _ = a, b, c }",
            "assignment mismatch: 3 on the left but 1 on the right",
        ),
        (
            "func f() { m := map[string]int{}; for a, b, c := range m { } }",
            "range clause permits at most two iteration variables",
        ),
        (
            "func f() { m := map[string]int{}; _ = cap(m) }",
            "invalid argument of type map[string]int for len or cap",
        ),
        (
            "func f() { m := map[string]int{}; _ = m[:] }",
            "cannot slice a value of type map[string]int",
        ),
        (
            "func f() { delete([]int{}, 1); }",
            "cannot delete from a value of type []int",
        ),
        (
            "func f() { m := map[string]int{}; delete(m) }",
            "wrong number of arguments in call",
        ),
        (
            "func f() { m := map[string]int{}; x := delete(m, \"a\"); _ = x }",
            "a call without a value is used as value",
        ),
        (
            "func f() { m := map[string]int{}; clear(m); clear([]int{}); clear(1) }",
            "cannot clear a value of type untyped int",
        ),
        (
            "func f() { _ = make(map[string]int, 1, 2) }",
            "make of a map needs at most a size",
        ),
        (
            "func f() { _ = make(map[string]int, \"a\") }",
            "index of type untyped string must be integer",
        ),
        ("type M map[M]int", "invalid map key type M"),
        (
            "func F[T any](x T) T { return x }; func f() { g := F; _ = g }",
            "cannot use generic function F without instantiation",
        ),
        (
            "func F[T any]() {}; func f() { F() }",
            "in call to F, cannot infer T",
        ),
        (
            "func F[T any]() {}; func f() { F[int](); F[int, string]() }",
            "too many type arguments for type F: have 2, want 1",
        ),
        (
            "func F[T any](a, b T) {}; func f() { F(1, \"a\") }",
            "cannot use a value of type untyped string as int in argument",
        ),
        (
            "func F[T any](a, b T) {}; func f() { var x int8; F(x, 1000) }",
            "constant 1000 overflows int8",
        ),
        (
            "func F[T any](a T) { _ = a + a }",
            "operator + not defined on values of type T",
        ),
        (
            "func F[T int | string](a T) T { return a - a }",
            "operator - not defined on values of type T",
        ),
        (
            "func F[T ~int | ~float64](a T) T { return a % 2 }",
            "operator % not defined on values of type T",
        ),
        (
            "func F[T ~int8 | ~int](a T) T { return a + 1000 }",
            "cannot use a value of type untyped int as T in operation",
        ),
        (
            "func F[T any](a T) bool { return a == a }",
            "operator == not defined on values of type T",
        ),
        (
            "func F[T comparable](a T) bool { return a < a }",
            "operator < not defined on values of type T",
        ),
        (
            "func F[T comparable](a T) {}; func f() { F(1); F([]int{}) }",
            "[]int does not satisfy any: == is not defined",
        ),
        (
            "func F[T interface{ M() }](a T) { a.M() }; type A struct{}; func f() { F(A{}) }",
            "A does not satisfy interface{M()}: missing method M",
        ),
        (
            "func F[T interface{ M() }](a T) { a.N() }",
            "N undefined (type T has no field or method N)",
        ),
        (
            "func F[T any](a T) { a.N() }",
            "N undefined (type T has no field or method N)",
        ),
        (
            "func F[T any](a T) { var x any = a; _, _ = x.(T); _ = a.(int) }",
            "a value of type T is not an interface",
        ),
        (
            "type N interface{ ~int | ~string }; func f() { var n N; _ = n }",
            "cannot use type N outside a type constraint: interface contains type constraints",
        ),
        (
            "type N interface{ ~int | ~string }; func F[T N](a T) {}; type I int; func f() { F(I(1)); F(\"a\"); F(1.5) }",
            "float64 does not satisfy N: it is not one of its types",
        ),
        (
            "type N interface{ int }; func F[T N](a T) {}; type I int; func f() { F(I(1)) }",
            "I does not satisfy N: it is not one of its types",
        ),
        (
            "type L[T any] struct{ v T }; func f() { var l L; _ = l }",
            "cannot use generic type L without instantiation",
        ),
        (
            "type L[T any] struct{ v T }; func f() { l := L{1}; _ = l }",
            "cannot use generic type L without instantiation",
        ),
        (
            "type L[T any] struct{ v T }; func (l L) M() {}",
            "cannot use generic type L without instantiation",
        ),
        (
            "type L[T any] struct{ v T }; func f() { _ = L[int, int]{} }",
            "too many type arguments for type L: have 2, want 1",
        ),
        (
            "type L[T any] struct{ v T }; func f() { var a L[int]; var b L[string]; a = b; _ = a }",
            "cannot use a value of type L[string] as L[int] in assignment",
        ),
        (
            "type L[T any] struct{ v T }; func (l L[T]) M() { var s string = l.v; _ = s }",
            "cannot use a value of type T as string in variable declaration",
        ),
        (
            "type L[T any] struct{ next L[T] }",
            "invalid recursive type L[T]",
        ),
        (
            "type P[K comparable, V any] struct { k K; v V }; func f() { _ = P[string, int]{\"a\", 1}; _ = P[[]int, int]{} }",
            "[]int does not satisfy any: == is not defined",
        ),
        (
            "func F[T any](x []T) (r T) { for _, v := range x { r = v }; return }; func f() { _ = F([]int{1}); _ = F(1) }",
            "in call to F, cannot infer T",
        ),
        (
            "func F[S ~[]E, E comparable](s S, e E) {}; func f() { F([]string{\"a\"}, \"b\"); F([]string{\"a\"}, 1) }",
            "cannot use a value of type untyped int as string in argument",
        ),
        (
            "func F[T any](f func(T) string, x T) {}; func f() { F(func(i int) string { return \"\" }, 1); F(func(i int) string { return \"\" }, \"a\") }",
            "cannot use a value of type untyped string as int in argument",
        ),
        (
            "func F[T any](n int) { if n > 0 { F[[]T](n - 1) } }; func f() { F[int](3) }",
            "instantiation cycle",
        ),
        (
            "func F[T int | []int](x T) int { return len(x) }",
            "invalid argument of type T for len or cap",
        ),
        (
            "func F[T int | string](x T) { _ = float64(x) }",
            "cannot convert a value of type T to float64",
        ),
        (
            "func F[T any](x T) { var y T; y = x; _ = y; x = nil }",
            "cannot use a value of type untyped nil as T in assignment",
        ),
        ("func F[T any, T any]() {}", "T redeclared in this block"),
        (
            "type N interface{ ~I }; type I int",
            "invalid use of ~ (I is a defined type)",
        ),
        (
            "type C interface{ comparable }; func f() { var c C; _ = c }",
            "cannot use type C outside a type constraint: interface is (or embeds) comparable",
        ),
        (
            "type E interface{ int; string }; func F[T E]() {}; func f() { F[int]() }",
            "int does not satisfy E: it is not one of its types",
        ),
        (
            "type A[T any] interface{ Get() T }; type B struct{}; func (B) Get() int { return 1 }; func f() { var a A[int] = B{}; _ = a.Get() + 1; var s A[string] = B{}; _ = s }",
            "cannot use a value of type B as A[string] in variable declaration: missing method Get",
        ),
        (
            "func F[T interface{ *int | *string }](x T) { _ = *x }",
            "cannot indirect a value of type T",
        ),
        (
            "func F[T ~[]int | ~map[int]int](x T) { _ = x[0]; _ = len(x) }",
            "cannot index a value of type T",
        ),
        (
            "func F[T ~struct{ a int }](x T) { _ = x.a }",
            "a undefined (type T has no field or method a)",
        ),
        (
            "type S[T any] struct{}; func (S[T]) M() {}; func (*S[T]) M() {}",
            "method S.M already declared",
        ),
        (
            "type S[T any] struct{ M int }; func (S[T]) M() {}",
            "field and method with the same name M",
        ),
        (
            "func main[T any]() {}",
            "func main must have no type parameters",
        ),
        (
            "func F[T any](x ...T) int { return len(x) }; func f() { _ = F[int](); _ = F(1, 2); _ = F([]string{}...); _ = F() }",
            "in call to F, cannot infer T",
        ),
        (
            "func F[T any](x T) { unused := 1 }",
            "declared and not used: unused",
        ),
        ("func F[T any](x T) int { }", "missing return"),
        (
            "func F[T any](x T) { G(x) }; func G[T fmtLike](x T) {}; type fmtLike interface{ String() string }",
            "T does not satisfy fmtLike: missing method String",
        ),
        (
            "func F[T any](x T) { var m map[T]int; _ = m }",
            "invalid map key type T",
        ),
        (
            "func F[T any](p *T) { *p = *new(T) }; func f() { x := 1; F(&x); F(x) }",
            "type int does not match *T",
        ),
        (
            "func f() { x := []int{}; _ = x[int](1) }",
            "int is not an expression",
        ),
        (
            "func F[T int8 | float64](x T) T { return x / 2.5 }",
            "cannot use a value of type untyped float as T in operation",
        ),
        (
            "func F[T any, U any](x T) (u U) { return }; func f() { var s string = F[int, string](1); _ = s; _ = F[int](1) }",
            "in call to F, cannot infer U",
        ),
        (
            "func F[T, U any](x T, u U) {}; func f() { F[int](1, \"a\"); F[string](1, \"a\") }",
            "cannot use a value of type untyped int as string in argument",
        ),
        (
            "type T2[P any] struct{}; func (t T2[P]) m() T2[[]P] { return T2[[]P]{} }; func f() { T2[int]{}.m() }",
            "instantiation cycle",
        ),
        (
            "type T3[P any] struct{ x *T3[[]P] }; func f() { _ = T3[int]{} }",
            "instantiation cycle",
        ),
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        match compile_file(&source) {
            Ok(_) => panic!("accepted {declarations}"),
            Err(error) => assert_eq!(error.message, message, "{declarations}"),
        }
    }
}

#[test]
fn accepts_goroutines_and_what_they_need() {
    for declarations in [
        "func f() { go f(); go func() {}(); go func(a int) {}(1); go panic(1); go recover() }",
        "func g() int { return 1 }; func f() { go g() }",
        "type T struct{}; func (t *T) M() {}; func f() { var t T; go t.M(); g := t.M; go g() }",
        "func F[T any](x T) {}; func f() { go F(3); go F[string](\"a\") }",
        "func f() int { select {} }",
        "func f() { for i := range 3 { go func() { defer f(); _ = i }() } }",
        "import \"time\"; func f() { time.Sleep(3); time.Sleep(2 * time.Second); go time.Sleep(3) }",
        "import \"time\"; func f(n int) { time.Sleep(time.Duration(n) * time.Second) }",
        "import \"time\"; type T struct{ time.Duration }; func f() { t := T{3}; _ = t.Seconds() + t.Duration.Hours() }",
        "import \"time\"; type T struct{ *time.Duration }; func f() { t := T{nil}; _ = t.Duration }",
        "import \"time\"; func f(time.Duration) {}; func g(a, b time.Duration) time.Duration { f(3); return a + b }",
        "import \"time\"; func f(x any) { switch x.(type) { case time.Duration: }; _ = x.(time.Duration) }",
        "import \"time\"; func f() { _ = []time.Duration{1}; _ = [time.Microsecond]int{}; _ = (*time.Duration)(nil) }",
        "import \"time\"; const c = 2 * time.Second; func f() { var i = int(c); _ = i; _ = time.Sleep }",
        "import t \"time\"; func f() { t.Sleep(t.Second); g := t.Duration.String; _ = g(3) }",
        "import \"runtime\"; func f() { runtime.Gosched(); go runtime.Gosched(); defer runtime.Gosched() }",
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        if let Err(error) = compile_file(&source) {
            panic!("{declarations}: {}", error.message);
        }
    }
}

#[test]
fn rejects_wrong_goroutines_and_uses_of_packages() {
    for (declarations, message) in [
        (
            "func f() { go f }",
            "expression in go must be function call",
        ),
        (
            "func f() { go int(3) }",
            "go needs a function call, not a conversion",
        ),
        (
            "func f() { go len(\"a\") }",
            "go discards the result of this function",
        ),
        ("func f(a int) { go f() }", "not enough arguments in call"),
        (
            "func f() { x := go f() }",
            "unexpected `go`, expected an expression",
        ),
        (
            "import \"time\"; func f() {}",
            "\"time\" imported and not used",
        ),
        (
            "import \"time\"; func f(n int) { time.Sleep(n) }",
            "cannot use a value of type int as time.Duration in argument",
        ),
        (
            "import \"time\"; func f(n int) { _ = n * time.Second }",
            "mismatched types int and time.Duration for *",
        ),
        (
            "import \"time\"; func f() { _ = time.Duration }",
            "time.Duration (type) is not an expression",
        ),
        (
            "import \"time\"; func f() { var x time.Second; _ = x }",
            "time.Second is not a type",
        ),
        (
            "import \"time\"; func f() { time := 3; var x time.Duration; _ = x }",
            "time.Duration is not a type",
        ),
        (
            "import \"time\"; func f() { var x time.Month; _ = x }",
            "`time.Month`",
        ),
        ("import \"time\"; func f() { _ = time.Now() }", "`time.Now`"),
        ("func f(d time.Duration) {}", "undefined: time"),
        (
            "import \"time\"; func f(time.Duration int) {}",
            "mixed named and unnamed parameters",
        ),
        (
            "import \"time\"; type T struct{ time.Duration int }",
            "unexpected `int`, expected the end of the field",
        ),
        (
            "import \"time\"; func (d time.Duration) X() {}",
            "cannot define new methods on non-local type time.Duration",
        ),
        (
            "import \"time\"; type D time.Duration; func f(d D) { _ = d.Seconds() }",
            "Seconds undefined (type D has no field or method Seconds)",
        ),
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        match compile_file(&source) {
            Ok(_) => panic!("accepted {declarations}"),
            Err(error) => assert_eq!(error.message, message, "{declarations}"),
        }
    }
}

/// Only loops of the program itself let other goroutines continue, and only if there are any.
#[test]
fn loops_let_goroutines_continue() {
    let pauses = |start: &str| {
        let source = format!(
            "package main\nfunc f() {{}}\nfunc main() {{ {start}; m := map[int]int{{}}; for i := range 9 {{ m[i] = i }} }}"
        );
        let module = compile_file(&source).expect("source is valid").to_string();
        let functions = module.split("\nfunction @").skip(1);
        let functions =
            functions.filter(|text| text.contains("runtime_call @neon_pause_requested"));
        let names = functions.map(|text| text.split('(').next().unwrap_or_default().to_owned());
        names.collect::<Vec<_>>()
    };
    assert_eq!(pauses("f()"), Vec::<String>::new());
    assert_eq!(pauses("go f()"), ["main.main"]);
}

#[test]
fn accepts_channels() {
    for declarations in [
        "func f(c chan int) { c <- 1; <-c; v := <-c; _ = v; w, ok := <-c; _, _ = w, ok; (<-c) }",
        "func f(c <-chan int) { for v := range c { _ = v }; for range c { } }",
        "func f(c chan any, d chan float64) { c <- 1; c <- \"a\"; c <- nil; d <- 1 }",
        "func f(c chan int) { if v, ok := <-c; ok { _ = v }; var r <-chan int = c; var s chan<- int = c; _, _ = r, s }",
        "func f(c chan bool) { if <-c { }; for <-c { }; switch <-c { case true: } }",
        "type C chan int; type D <-chan int; func f(c C, d chan int) { var r <-chan int = c; var e D = d; _, _ = r, e; _ = chan int(c); _ = (<-chan int)(c) }",
        "func f(n uint8) { c := make(chan int, n); _ = len(c) + cap(c); _ = make(<-chan int); _ = make(chan<- string, 2.0) }",
        "func f(c chan int, d <-chan int) { _ = c == d; _ = d != c; _ = c == nil; m := map[chan int]int{c: 1}; _ = m }",
        "func f(c chan int) { select { case <-c: case v := <-c: _ = v; case v, ok := <-c: _, _ = v, ok; case c <- 1: default: } }",
        "func f(c chan int) { var s []int; var m map[int]bool; select { case s[0], m[1] = <-c: case _ = <-c: case (<-c): } }",
        "func f(c chan int) { L: for { select { case <-c: break L; default: continue L } } }",
        "func f(c chan int) int { select { case <-c: return 1; case c <- 1: panic(1) } }",
        "func f(c chan int) int { for { select { case <-c: break } } }",
        "func f(c chan (<-chan int), d chan<- chan int, e <-chan <-chan int) { <-<-c; d <- make(chan int); <-<-e }",
        "type T struct { c chan T; r, s <-chan *T }; func f(t T) { t.c <- t; t = <-t.c; <-t.r }",
        "type T chan T; func f(t T) { t <- t; t = <-t }",
        "func F[T any](c chan T, v T) T { c <- v; return <-c }; func f() { F(make(chan int), 1); F(make(chan string), \"a\") }",
        "func F[T any](c <-chan T) (v T) { return }; func f(c chan int) { var i int = F(c); _ = i }",
        "func F[C ~chan E, E any](c C) (e E) { for v := range c { e = v }; return }; type C chan int; func f(c C) { _ = F(c) + 1 }",
        "func F[C chan int | chan string](c C) { _ = len(c); close(c) }",
        "func f(x any) { switch x.(type) { case chan int: case <-chan int: case chan<- int: } }",
        "func f(c chan func(), d chan struct{ a int }) { (<-c)(); _ = (<-d).a }",
        "func f(c chan int) { close(c); defer close(c); go close(c) }",
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        if let Err(error) = compile_file(&source) {
            panic!("{declarations}: {}", error.message);
        }
    }
}

#[test]
fn rejects_wrong_uses_of_channels() {
    for (declarations, message) in [
        (
            "func f(c <-chan int) { c <- 1 }",
            "cannot send to a receive-only channel",
        ),
        (
            "func f(c chan<- int) { <-c }",
            "cannot receive from a send-only channel",
        ),
        (
            "func f(c chan<- int) { for range c { } }",
            "cannot receive from a send-only channel",
        ),
        (
            "func f() { <-1 }",
            "cannot receive from a value of type untyped int",
        ),
        (
            "func f(c int) { c <- 1 }",
            "cannot send to a value of type int",
        ),
        (
            "func f(c chan int) { for i, v := range c { } }",
            "range over a channel permits only one iteration variable",
        ),
        (
            "func f(c <-chan int) { close(c) }",
            "cannot close a receive-only channel",
        ),
        (
            "func f() { close(1) }",
            "cannot close a value of type untyped int",
        ),
        (
            "func f(c chan int) { x := close(c) }",
            "a call without a value is used as value",
        ),
        (
            "func f(c chan int) { c <- \"a\" }",
            "cannot use a value of type untyped string as int in send",
        ),
        (
            "func f(c chan int) { a, b, d := <-c }",
            "assignment mismatch: 3 on the left but 1 on the right",
        ),
        (
            "func f(c <-chan int) { var r chan int = c; _ = r }",
            "cannot use a value of type <-chan int as chan int in variable declaration",
        ),
        (
            "type C chan int; type D <-chan int; func f(c C) { _ = D(c) }",
            "cannot convert a value of type C to D",
        ),
        (
            "func f() { _ = make(chan int, 1, 2) }",
            "make of a channel needs at most a size",
        ),
        (
            "func f(c chan<- int, d <-chan int) { _ = c == d }",
            "mismatched types chan<- int and <-chan int for ==",
        ),
        (
            "func f(c chan int) { _ = c < c }",
            "operator < not defined on values of type chan int",
        ),
        (
            "func f(c chan int) { select { case v := <-c: } }",
            "declared and not used: v",
        ),
        (
            "func f(c chan int) { select { case _ := <-c: } }",
            "no new variables on left side of :=",
        ),
        (
            "func f(c chan int) { select { case v := <-c: _ = v; case <-c: _ = v } }",
            "undefined: v",
        ),
        (
            "func f(c chan int) { select { default: ; default: } }",
            "multiple defaults in select",
        ),
        (
            "func f(c chan int) { select { case c: } }",
            "select case must be receive, send or assign recv",
        ),
        (
            "func f(c chan int) { var s string; select { case s = <-c: } }",
            "cannot use a value of type int as string in assignment",
        ),
        (
            "func f(c chan int) { L: select { case <-c: continue L } }",
            "invalid continue label L",
        ),
        (
            "func f(c chan int) int { select { case <-c: return 1; default: } }",
            "missing return",
        ),
        (
            "func f(c chan int) int { select { case <-c: if true { break }; return 1 } }",
            "missing return",
        ),
        (
            "func F[T any](c chan T) {}; func f(c <-chan int) { F(c) }",
            "type <-chan int does not match chan T",
        ),
        (
            "func f(c chan (<-chan int)) { c <- 1 }",
            "cannot use a value of type untyped int as <-chan int in send",
        ),
        (
            "func f(c chan int) { go <-c }",
            "expression in go must be function call",
        ),
    ] {
        let source = format!("package main\n{declarations}\nfunc main() {{}}");
        match compile_file(&source) {
            Ok(_) => panic!("accepted {declarations}"),
            Err(error) => assert_eq!(error.message, message, "{declarations}"),
        }
    }
}
