//! Tests programs of several files. `javac` agrees on which of them are valid.

use std::collections::BTreeMap;
use std::path::Path;

use neon_compiler::Tracer;
use neon_compiler::ports::{AdapterError, Files, Frontend, FrontendError, Silent, Source};
use neon_frontend_java::Java;
use neon_nir::Module;

/// Files in memory, by their paths with `/`.
#[derive(Debug)]
struct Memory(BTreeMap<String, String>);

impl Memory {
    /// Splits text in which each file begins with a line such as `== a/B.java`.
    fn new(text: &str) -> Self {
        let files = text.split("== ").skip(1).map(|file| {
            let (path, contents) = file.split_once('\n').expect("files have contents");
            (path.trim().to_owned(), contents.to_owned())
        });
        Self(files.collect())
    }
}

fn normal(path: &Path) -> String {
    path.to_str().expect("path is Unicode").replace('\\', "/")
}

impl Files for Memory {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AdapterError> {
        let text = self
            .0
            .get(&normal(path))
            .map(|text| text.clone().into_bytes());
        text.ok_or_else(|| format!("{}: missing", normal(path)).into())
    }

    fn list(&self, folder: &Path) -> Vec<String> {
        let folder = normal(folder);
        let below = self.0.keys().filter_map(|path| {
            let rest = path.strip_prefix(&folder)?;
            let rest = match &*folder {
                "" => rest,
                _ => rest.strip_prefix('/')?,
            };
            rest.split('/').next().map(str::to_owned)
        });
        below.collect()
    }
}

/// Compiles the program that starts with the first file.
fn compile(text: &str) -> Result<Module, String> {
    let files = Memory::new(text);
    let first = text
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("== "));
    let first = first.expect("the first line names a file");
    let source = Source {
        path: Path::new(first),
        contents: files.0[first].as_bytes(),
        files: &files,
    };
    let module = Java
        .compile(&source, &Tracer::new(&Silent))
        .map_err(|error| match &error {
            FrontendError::At {
                file: Some(file), ..
            } => format!("{}:{error}", normal(file)),
            _ => error.to_string(),
        })?;
    neon_nir::verify_module(&module).unwrap_or_else(|errors| panic!("{errors}\n{module}"));
    Ok(module)
}

/// Two packages: `a`, where the program starts, and `b`.
fn with_b(main: &str, b: &str) -> String {
    format!("== a/Main.java\npackage a; import b.B;\n{main}\n== b/B.java\npackage b;\n{b}")
}

const BASE: &str = "public class B {
    public int open; protected int kept; int hidden; private int secret;
    public static int openStatic; protected static int keptStatic; static int hiddenStatic;
    public B() { } protected B(int i) { } B(long l) { } private B(char c) { }
    public void show() { } protected void keep() { } void hide() { } private void conceal() { }
    protected static void keepStatic() { }
    public static class Open { } protected static class Kept { public Kept() { } }
    static class Hidden { } private static class Secret { }
}
class Other { }";

#[test]
fn accepts_what_packages_allow() {
    for main in [
        "class Main { B b = new B(); int f() { b.show(); return b.open + B.openStatic; } }",
        "class Main { b.B x = new b.B(); b.B.Open y = new B.Open(); }",
        "class Main extends B { Main() { super(1); } int f(Main m) { keep(); super.keep(); m.keep();
            keepStatic(); B.keepStatic(); return kept + this.kept + super.kept + m.kept + B.keptStatic; } }",
        "class Main extends B { int g() { super.kept = 1; return new Object() { int h() { keep(); return kept; } }.h(); } }",
        "class Main extends B { Kept k = new Kept(); class Inner { Main m; int f() { return m.kept; } } }",
        "class Main { Object o = new B(1) { }; }",
        "class Main extends B { protected void keep() { } }",
        "class Main extends B { @Override public void keep() { } private void conceal() { } }",
        "class Main { int hidden; class Inner extends B { int f() { return hidden; } } }",
        "class Main { static void hide() { } static class Inner extends B { void f() { hide(); } } }",
    ] {
        let source = with_b(main, BASE);
        if let Err(error) = compile(&source) {
            panic!("{main}: {error}");
        }
    }
}

#[test]
fn rejects_what_packages_forbid() {
    for (main, message) in [
        (
            "class Main { b.Other o; }",
            "2:14: class `b.Other` is not public",
        ),
        (
            "class Main { int f(B b) { return b.hidden; } }",
            "2:34: field `b.B.hidden` is only visible in its package",
        ),
        (
            "class Main { int f(B b) { return b.kept; } }",
            "2:34: field `b.B.kept` is protected",
        ),
        (
            "class Main { int f(B b) { return b.secret; } }",
            "2:34: field `b.B.secret` is private",
        ),
        (
            "class Main { int f() { return B.keptStatic; } }",
            "2:31: field `b.B.keptStatic` is protected",
        ),
        (
            "class Main { void f(B b) { b.kept = 1; } }",
            "2:28: field `b.B.kept` is protected",
        ),
        (
            "class Main extends B { int f(B b) { return b.kept; } }",
            "2:44: field `b.B.kept` is protected",
        ),
        (
            "class Main extends B { int f() { return hidden; } }",
            "2:41: variable `hidden` is not defined",
        ),
        (
            "class Main extends B { int f() { return super.hidden; } }",
            "2:41: field `b.B.hidden` is only visible in its package",
        ),
        (
            "class Main { void f(B b) { b.hide(); } }",
            "2:28: class `b.B` has no accessible method that matches `hide()`",
        ),
        (
            "class Main { void f(B b) { b.keep(); } }",
            "2:28: class `b.B` has no accessible method that matches `keep()`",
        ),
        (
            "class Main extends B { void f(B b) { b.keep(); } }",
            "2:38: class `b.B` has no accessible method that matches `keep()`",
        ),
        (
            "class Main extends B { void f() { hide(); } }",
            "2:35: class `Main` has no accessible method that matches `hide()`",
        ),
        (
            "class Main { B b = new B(1); }",
            "2:20: class `b.B` has no accessible method that matches `B(int)`",
        ),
        (
            "class Main extends B { B b = new B(1); }",
            "2:30: class `b.B` has no accessible method that matches `B(int)`",
        ),
        (
            "class Main { B b = new B(1L); }",
            "2:20: class `b.B` has no accessible method that matches `B(long)`",
        ),
        (
            "class Main { B.Hidden h; }",
            "2:14: not supported yet: the class `B.Hidden`",
        ),
        (
            "class Main { B.Kept k; }",
            "2:14: not supported yet: the class `B.Kept`",
        ),
        (
            "class Main extends B { private void show() { } }",
            "2:37: method `show` cannot override the inherited one, because that one is public",
        ),
        (
            "class Main extends B { void keep() { } }",
            "2:29: method `keep` cannot override the inherited one, because that one is protected",
        ),
        (
            "class Main extends B { void hide() { } }",
            "2:29: not supported yet: a method `hide` beside the one in `b.B`, which is only visible in its package",
        ),
        (
            "interface I { default void hide() { } } class Main extends B implements I { }",
            "2:47: not supported yet: a method `hide` beside the one in `b.B`, which is only visible in its package",
        ),
    ] {
        let error = compile(&with_b(main, BASE)).err();
        assert_eq!(error.as_deref(), Some(message), "{main}");
    }
}

#[test]
fn finds_classes_like_java() {
    for (source, function) in [
        // The same package needs no import, and hides `java.util`.
        ("== M.java\nimport java.util.*; class M { int x = new List().one(); }
== List.java\nclass List { int one() { return 1; } }", "List.one()"),
        // An import of a single class hides the same package.
        ("== a/M.java\npackage a; import b.C; class M { int x = new C().inB(); }
== a/C.java\npackage a; class C { }\n== b/C.java\npackage b; public class C { public int inB() { return 1; } }", "b.C.inB()"),
        // The same package hides imports of whole packages.
        ("== a/M.java\npackage a; import b.*; class M { int x = new C().inA(); }
== a/C.java\npackage a; class C { int inA() { return 1; } }\n== b/C.java\npackage b; public class C { }", "C.inA()"),
        ("== M.java\nimport b.*; class M { int x = new List().inB(); }
== b/List.java\npackage b; public class List { public int inB() { return 1; } }", "b.List.inB()"),
        // Classes that are not public are not imported.
        ("== a/M.java\npackage a; import b.*; import c.*; class M { int x = new D().inC(); }
== b/D.java\npackage b; class D { }\n== c/D.java\npackage c; public class D { public int inC() { return 1; } }", "c.D.inC()"),
        ("== M.java\nimport x.y.Z.N; class M { int x = N.f(); }
== x/y/Z.java\npackage x.y; public class Z { public static class N { public static int f() { return 1; } } }", "x.y.Z.N.f()"),
        ("== M.java\nimport x.Z.*; class M { int x = N.f(); }
== x/Z.java\npackage x; public class Z { public static class N { public static int f() { return 1; } } }", "x.Z.N.f()"),
        ("== M.java\nimport static x.Z.f; import static x.Z.N; class M { int x = f(); N n; }
== x/Z.java\npackage x; public class Z { public static class N { } public static int f() { return 1; } }", "x.Z.f()"),
        ("== M.java\nclass M { int i = x.y.Z.f(); }
== x/y/Z.java\npackage x.y; public class Z { public static int f() { return 1; } }", "x.y.Z.f()"),
        // A file can lead to others, and back to the first one.
        ("== p/M.java\npackage p; class M { int x = q.A.f(); public static int one() { return 1; } }
== q/A.java\npackage q; public class A { public static int f() { return H.g(); } } class H { static int g() { return p.B.h(); } }
== p/B.java\npackage p; public class B { public static int h() { return M.one(); } }", "B.h()"),
        ("== M.java\nimport java.util.Map.Entry; import java.util.*; class M { int f(Map<Integer, Integer> m) {
            for (Entry<Integer, Integer> e : m.entrySet()) return e.getKey(); return 0; } }", "M.f(Map<Integer, Integer>)"),
        // `Unrelated` is not mentioned as a class, so its mistakes do not matter.
        ("== M.java\nclass M { void Unrelated() { Unrelated(); } class Own { } Own o; }
== Unrelated.java\nclass {\n== Own.java\nclass {", "M.Unrelated()"),
    ] {
        match compile(source) {
            Ok(module) => assert!(
                module.functions().iter().any(|f| f.name == function),
                "{source}\n{module}"
            ),
            Err(error) => panic!("{source}: {error}"),
        }
    }
}

#[test]
fn reports_what_is_wrong_with_imports_and_files() {
    for (source, message) in [
        (
            "== M.java\nimport org.example.Thing; class M { }",
            "1:1: cannot find the class `org.example.Thing`: no file of the program or in `libs` has it",
        ),
        (
            "== M.java\nimport static org.example.Thing.f; class M { }",
            "1:1: cannot find the class `org.example.Thing`: no file of the program or in `libs` has it",
        ),
        (
            "== M.java\nimport org.example.*; class M { }",
            "1:1: cannot find the package or class `org.example`: no file of the program or in `libs` has it",
        ),
        (
            "== M.java\nimport javax.swing.JFrame; class M { }",
            "1:1: not supported yet: `javax.swing.JFrame` of the Java library",
        ),
        (
            "== x/M.java\npackage a; import b.B; class M { }\n== b/B.java\npackage b; public class B { }",
            "1:12: cannot find the class `b.B`: the first file is not in the folder of its package, so others cannot be found",
        ),
        (
            "== M.java\nimport b.B; class M { }\n== b/B.java\npackage b; class B { }",
            "1:1: class `b.B` is not public",
        ),
        (
            "== M.java\nimport b.B.N; class M { }\n== b/B.java\npackage b; public class B { static class N { } }",
            "1:1: class `b.B.N` cannot be used here",
        ),
        (
            "== M.java\nimport b.B.N; class M { }\n== b/B.java\npackage b; public class B { }",
            "1:1: class `b.B` has no class `N`",
        ),
        (
            "== M.java\nimport b.B; class M { B b; }\n== b/B.java\npackage c; public class B { }",
            "b/B.java:1:1: this file must be in the package `b`, because of the folder it is in",
        ),
        (
            "== M.java\nclass M { B b; }\n== B.java\npackage c; public class B { }",
            "B.java:1:1: this file must not have a package, because of the folder it is in",
        ),
        (
            "== M.java\nimport b.B; class M { B b; }\n== b/B.java\npackage b; public class C { }",
            "b/B.java:1:1: this file must have a class `B`",
        ),
        (
            "== M.java\nimport b.*; import c.*; class M { D d; }\n== b/D.java\npackage b; public class D { }\n== c/D.java\npackage c; public class D { }",
            "1:35: `D` can mean `b.D` or `c.D`",
        ),
        (
            "== M.java\nimport b.*; import java.util.*; class M { List d; }\n== b/List.java\npackage b; public class List { }",
            "1:43: `List` can mean `b.List` or `java.util.List`",
        ),
        (
            "== M.java\nimport b.D; import c.D; class M { }\n== b/D.java\npackage b; public class D { }\n== c/D.java\npackage c; public class D { }",
            "1:13: `D` already means another class in this file",
        ),
        (
            "== M.java\nimport b.M; class M { }\n== b/M.java\npackage b; public class M { }",
            "1:1: `M` already means another class in this file",
        ),
        (
            "== M.java\nimport b.*; class M { D d; }\n== b/D.java\npackage b; class D { }",
            "1:23: class `b.D` is not public",
        ),
        // Mistakes in other files name them.
        (
            "== M.java\nclass M { B b; }\n== B.java\nclass B {\n  int x = true; }",
            "B.java:2:11: cannot convert boolean to int implicitly",
        ),
        (
            "== M.java\nclass M { B b; }\n== B.java\nclass B {\n  int x = ; }",
            "B.java:2:11: expected an expression, found `;`",
        ),
        (
            "== M.java\npublic private class M { }",
            "1:8: only one of `public`, `protected` and `private` is allowed",
        ),
        (
            "== M.java\nprivate class M { }",
            "1:1: this modifier is only for classes within others",
        ),
    ] {
        let error = compile(source).err();
        assert_eq!(error.as_deref(), Some(message), "{source}");
    }
}

#[test]
fn locations_name_their_file() {
    let source = "== M.java\nclass M { int x = B.half(3); }
== B.java\nclass B {\n static int half(int i) { return i / i; } }";
    let text = compile(source).unwrap().to_string();
    assert!(
        text.contains("source 0 \"M.java\"\nsource 1 \"B.java\"\n"),
        "{text}"
    );
    assert!(text.contains("loc(1:2:"), "{text}");
}

/// A program that uses the library `x`, which has the class `x.L`.
fn with_library(main: &str, library: &str) -> String {
    format!("== M.java\nimport x.*;\n{main}\n== libs/x/x/L.java\npackage x;\n{library}")
}

const PARTLY_SUPPORTED: &str = "import java.util.concurrent.Phaser; import org.absent.*; import static org.absent.T.*;
@Absent(value = {1, 2}, name = \"}\")
public class L {
    public static int good() { return 1; }
    public static int pattern(Object o) { a: { break a; } return 0; }
    public static int unknown(Phaser p) { return 1; }
    public static int unknown(@Absent String p) { return 2; }
    public static Phaser result() { return null; }
    public static int calls() { return deeper(); }
    static int deeper() { return
        new Phaser().getPhase(); }
    public Phaser field;
    public int plain = 3;
    public L() { }
    public L(Phaser p) { }
    public L(int i) { this.assertTrue(i); }
    public static class Sub extends Phaser { public static int f() { return 1; } }
    public static class SubSub extends Sub { }
    public static class Start { static Phaser p = new Phaser(); public static int f() { return 1; } }
    public static class Bounded<T extends Phaser> { }
    public interface Shape { Phaser unknown(); default int area() { return 4; } }
    public static class Square implements Shape { public Phaser unknown() { return null; } }
}
class Hidden { }";

#[test]
fn only_what_is_used_of_a_library_must_be_supported() {
    for main in [
        "class M { int x = L.good() + new L().plain; }",
        "class M { int x = L.unknown(\"text\"); }",
        "class M { int x = L.calls(); }",
        "class M { int x = new L.Square().area(); L.Shape s; }",
        "class M { L.Start s; Object o = L.class; }",
    ] {
        if let Err(error) = compile(&with_library(main, PARTLY_SUPPORTED)) {
            panic!("{main}: {error}");
        }
    }
    let file = "libs/x/x/L.java";
    for (main, message) in [
        (
            "class M {\n int x = L.pattern(1); }",
            "6:43: not supported yet: labels on statements other than loops (needed by M.java:3)",
        ),
        (
            "class M { int x = L.unknown(null, 1); }",
            "7:31: not supported yet: the class `Phaser` (needed by M.java:2)",
        ),
        (
            "class M { Object x = L.result(); }",
            "9:19: not supported yet: the class `Phaser` (needed by M.java:2)",
        ),
        (
            "class M { Object x = new L().field; }",
            "13:12: not supported yet: the class `Phaser` (needed by M.java:2)",
        ),
        (
            "class M { L x = new L(3); }",
            "17:28: class `x.L` has no method `assertTrue` (needed by M.java:2)",
        ),
        (
            "class M { L.Sub x; }",
            "18:37: not supported yet: the class `Phaser` (needed by M.java:2)",
        ),
        (
            "class M { L.SubSub x; }",
            "18:37: not supported yet: the class `Phaser` (needed by M.java:2)",
        ),
        (
            "class M { int x = L.Start.f(); }",
            "20:40: not supported yet: the class `Phaser` (needed by M.java:2)",
        ),
        (
            "class M { Object x = new L.Square().unknown(); }",
            "23:58: not supported yet: the class `Phaser` (needed by M.java:2)",
        ),
    ] {
        let error = compile(&with_library(main, PARTLY_SUPPORTED)).err();
        assert_eq!(error, Some(format!("{file}:{message}")), "{main}");
    }
}

#[test]
fn unsupported_statements_of_a_library_end_the_program() {
    let library = "import java.util.concurrent.Phaser;
public class L {
    public static int f(int i) {
        if (i > 0) { new Phaser(); }
        return i;
    }
}";
    let text = compile(&with_library("class M { int x = L.f(1); }", library)).unwrap();
    let text = text.to_string();
    let calls: Vec<_> = text
        .lines()
        .filter(|line| line.contains("call @\"$Throw.unsupported(String)\""))
        .collect();
    assert!(
        matches!(calls[..], [call] if call.ends_with("loc(1:5:26)")),
        "{text}"
    );

    // Code of the program itself has no such freedom.
    let source =
        "== M.java\nclass M { void f() { if (true) { new java.util.concurrent.Phaser(); } } }";
    let error = compile(source).err();
    assert_eq!(
        error.as_deref(),
        Some("1:38: not supported yet: the class `java.util.concurrent.Phaser`")
    );
}

#[test]
fn only_overriding_methods_can_clone() {
    let source = "== M.java
class M { protected M clone() { return this; } M f() { return new M().clone(); } }";
    if let Err(error) = compile(source) {
        panic!("{error}");
    }
    let source = "== M.java
class M { protected Object clone() throws CloneNotSupportedException { return super.clone(); } }";
    let error = compile(source).err();
    assert_eq!(
        error.as_deref(),
        Some("1:79: not supported yet: the method `Object.clone`")
    );
}

#[test]
fn libraries_are_found_in_their_folders() {
    // The program comes first, then the libraries in the order of their names.
    let source = "== M.java\nclass M { int x = p.A.f() + p.B.f(); }
== p/A.java\npackage p; public class A { public static int f() { return 1; } }
== libs/one/p/A.java\nbroken
== libs/one/p/B.java\npackage p; public class B { public static int f() { return A.f(); } }
== libs/two/p/B.java\nbroken";
    let text = compile(source).unwrap().to_string().replace("\\\\", "/");
    assert!(
        text.contains("source 1 \"p/A.java\"\nsource 2 \"libs/one/p/B.java\"\n"),
        "{text}"
    );

    for (source, message) in [
        (
            "== M.java\nclass M { x.L l; }\n== libs/x/x/L.java\npackage x; public class L { <A> L(A a) { } }",
            "libs/x/x/L.java:1:29: not supported yet: generic constructors (needed by M.java:1)",
        ),
        (
            "== M.java\nimport x.L; class M { L l; }\n== libs/x/x/L.java\npackage x; public class L { <A> L(A a) { } }",
            "libs/x/x/L.java:1:29: not supported yet: generic constructors (needed by M.java:1)",
        ),
        (
            "== M.java\nimport x.L; class M { }\n== libs/x-1.0.jar\n-",
            "1:1: cannot find the class `x.L`: no file of the program or in `libs` has it; libraries need the archive that ends with `-sources.jar`",
        ),
        (
            "== M.java\nimport x.L; class M { }\n== libs/x-1.0-sources.jar\n-",
            "1:1: cannot find the class `x.L`: no file of the program or in `libs` has it",
        ),
        (
            "== M.java\nimport x.*; class M { Hidden h; }\n== libs/x/x/L.java\npackage x; public class L { }\n== libs/x/x/Hidden.java\npackage x; class Hidden { }",
            "1:23: class `x.Hidden` is not public",
        ),
    ] {
        let error = compile(source).err();
        assert_eq!(error.as_deref(), Some(message), "{source}");
    }
}

#[test]
fn libraries_can_be_next_to_the_sources() {
    let library = "package x; public class L { public static int f() { return 1; } }";
    for folder in ["src/main/java", "project/src/main/java"] {
        let project = folder.trim_end_matches("src/main/java");
        let source = format!(
            "== {folder}/p/M.java\npackage p; class M {{ int i = x.L.f(); }}
== {project}libs/x/x/L.java\n{library}"
        );
        let text = compile(&source).unwrap().to_string().replace("\\\\", "/");
        let expected = format!("source 1 \"{project}libs/x/x/L.java\"");
        assert!(text.contains(&expected), "{text}");
    }
}

#[test]
fn annotations_have_no_effect() {
    let source = "== M.java
import java.lang.annotation.*; import a.Note;
@Note(value = \"a(\", kinds = {ElementType.METHOD}) @interface Own { int x() default 1; Class<?> y() default int.class; }
@Own(x = 2, y = int.class) @a.Note class M<@Note T> {
    @Note @Deprecated int field;
    @Own @Override public String toString() { return \"\"; }
    @java.lang.Override public int hashCode() { return 1; }
    int f(@Note final int i, final @Note(\"b\") String... s) throws @Note RuntimeException {
        @Note int x = 1; final @Note int y = 2; @Note class Local { }
        for (@Note int z : new int[0]) x = z;
        try { x++; } catch (@Note final RuntimeException e) { }
        java.util.function.IntBinaryOperator g = (@Note int p, final int q) -> p;
        java.util.List<@Note String> list = null;
        return x + y;
    }
    enum E { @Note A }
    @interface Nested { }
    @Nested int nested;
}
== a/Note.java
package a; import java.lang.annotation.*;
@Documented @Retention(RetentionPolicy.RUNTIME) @Target({ElementType.TYPE_USE})
public @interface Note { String value() default \"}\"; ElementType[] kinds() default {}; int MAX = 1; }";
    if let Err(error) = compile(source) {
        panic!("{error}");
    }
    let error = compile("== M.java\nclass M { @Misspelled int x; }").err();
    assert_eq!(
        error.as_deref(),
        Some("1:11: not supported yet: the annotation `@Misspelled`")
    );
}
