//! Compiles programs, runs them and checks what they do.
//!
//! These tests need `clang` and the runtime library, so they only run on request:
//!
//! ```sh
//! cargo build --workspace
//! cargo test -p neon-cli --test execution -- --ignored
//! ```
//!
//! The `.out` file next to each program is what `java` or `go run` printed for it.

use std::fs;
use std::io::Write;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;

/// Runs a command, but no more of them at once than there are processors. Each one starts
/// `clang`, and a hundred of these can exhaust the system.
fn run(command: &mut Command) -> Output {
    static RUNNING: Mutex<usize> = Mutex::new(0);
    static FINISHED: Condvar = Condvar::new();
    let limit = thread::available_parallelism().map_or(1, NonZero::get);
    let lock = || RUNNING.lock().unwrap_or_else(PoisonError::into_inner);

    let mut running = FINISHED
        .wait_while(lock(), |running| *running >= limit)
        .unwrap_or_else(PoisonError::into_inner);
    *running += 1;
    drop(running);
    let output = command.output();
    *lock() -= 1;
    FINISHED.notify_one();
    output.expect("neon starts")
}

fn neon(arguments: &[&str]) -> Output {
    run(Command::new(env!("CARGO_BIN_EXE_neon")).args(arguments))
}

/// Runs source code that is not worth a file of its own.
fn run_source(name: &str, source: &str) -> Output {
    // Programs in the same folder could use each other's classes.
    let folder = Path::new(name).file_stem().expect("the file has a name");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(folder);
    fs::create_dir_all(&folder).expect("folder can be created");
    let path = folder.join(name);
    fs::write(&path, source).expect("source can be written");
    neon(&["run", path.to_str().expect("path is Unicode")])
}

fn run_java(name: &str, body: &str) -> Output {
    let source = format!("class {name} {{ {body} }}");
    run_source(&format!("{name}.java"), &source)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_print_the_expected_output() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let programs: Vec<PathBuf> = fs::read_dir(directory)
        .expect("programs exist")
        .map(|entry| entry.expect("entry is readable").path())
        .filter(|path| path.extension().is_some_and(|extension| extension != "out"))
        .collect();
    assert!(!programs.is_empty());
    thread::scope(|scope| {
        for program in &programs {
            scope.spawn(move || {
                let expected = fs::read(program.with_extension("out")).expect("output exists");
                let output = neon(&["run", program.to_str().expect("path is Unicode")]);
                let errors = text(&output.stderr);
                assert!(output.status.success(), "{}: {errors}", program.display());
                assert_eq!(
                    text(&output.stdout),
                    text(&expected),
                    "{}",
                    program.display()
                );
            });
        }
    });
}

/// The program has files in several packages, and ends with an exception that passes through
/// three of them. It can be named from any folder. `java` printed the output.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_can_have_several_packages() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projects/shop");
    let expected = |name: &str| fs::read(folder.join(name)).expect("output exists");
    for (current, path, setting) in [
        (".", "shop/Main.java", "NEON_GC_CHECK"),
        ("shop", "Main.java", "NEON_GC_INTERVAL"),
        ("shop/store", "../Main.java", "NEON_TURNS"),
    ] {
        let output = run(Command::new(env!("CARGO_BIN_EXE_neon"))
            .args(["run", path])
            .current_dir(folder.join(current))
            .env(setting, "1"));
        assert_eq!(output.status.code(), Some(1), "{path}");
        assert_eq!(text(&output.stdout), text(&expected("expected.out")));
        assert_eq!(text(&output.stderr), text(&expected("expected.err")));
    }
}

/// The program uses minimal-json, whose source code is in `libs` as it was published on Maven
/// Central.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_can_use_libraries() {
    run_with_library("json");
}

/// The program uses org.json, with the archive in `libs` that was published on Maven Central.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_can_use_archives() {
    run_with_library("orgjson");
}

/// A new folder needs only a program and a `pom.xml`. The repository is a folder as well, so this
/// does not use the network.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_can_use_fetched_libraries() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projects/orgjson");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fetched");
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("folder can be removed");
    }
    let library = folder.join("repository/org/json/json/20240303");
    fs::create_dir_all(&library).expect("folder can be created");
    let archive = "json-20240303-sources.jar";
    fs::copy(project.join("libs").join(archive), library.join(archive)).expect("archive exists");
    let names =
        "<groupId>org.json</groupId><artifactId>json</artifactId><version>20240303</version>";
    let write = |path: PathBuf, text: String| fs::write(path, text).expect("file can be written");
    let pom = format!("<project>{names}</project>");
    write(library.join("json-20240303.pom"), pom);
    let pom = format!("<dependencies><dependency>{names}</dependency></dependencies>");
    write(folder.join("pom.xml"), format!("<project>{pom}</project>"));
    fs::copy(project.join("Main.java"), folder.join("Main.java")).expect("program exists");

    let neon = |arguments: &[&str]| {
        run(Command::new(env!("CARGO_BIN_EXE_neon"))
            .args(arguments)
            .current_dir(&folder)
            .env("NEON_REPOSITORY", folder.join("repository")))
    };
    let output = neon(&["fetch"]);
    assert_eq!(text(&output.stderr), "");
    assert_eq!(
        text(&output.stdout),
        "org.json:json:20240303 (unknown license)\n\
         1 library in `libs`: 1 downloaded, 0 already there, 0 removed\n"
    );
    let expected = fs::read(project.join("expected.out")).expect("output exists");
    assert_eq!(text(&neon(&["run", "Main.java"]).stdout), text(&expected));
}

/// Runs a program for which `java` printed the output. It ends with an exception from the library.
fn run_with_library(project: &str) {
    let projects = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projects");
    let folder = projects.join(project);
    let expected = |name: &str| fs::read(folder.join(name)).expect("output exists");
    for (setting, value) in [
        ("NEON_GC_CHECK", "97"),
        ("NEON_GC_INTERVAL", "1"),
        ("NEON_TURNS", "1"),
    ] {
        let output = run(Command::new(env!("CARGO_BIN_EXE_neon"))
            .args(["run", "Main.java"])
            .current_dir(&folder)
            .env(setting, value));
        assert_eq!(text(&output.stderr), text(&expected("expected.err")));
        assert_eq!(text(&output.stdout), text(&expected("expected.out")));
        assert_eq!(output.status.code(), Some(1));
    }
}

/// Overwrites every object that the garbage collector could free, and runs all programs again.
/// If the compiler forgot to mention a reference, they do something else or end with an error.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_never_use_objects_that_could_be_freed() {
    run_all_with("NEON_GC_CHECK");
}

/// Frees memory and uses it again as often as possible.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_do_the_same_when_memory_is_always_reused() {
    run_all_with("NEON_GC_INTERVAL");
}

/// The program creates objects until there is no memory left, so it must only run with a limit.
/// `java` printed the output with `-Xmx200m`.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_can_handle_that_there_is_no_memory() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let program = tests.join("limited/OutOfMemory.java");
    let expected = fs::read(program.with_extension("out")).expect("output exists");
    for interval in ["0", "1"] {
        let output = run(Command::new(env!("CARGO_BIN_EXE_neon"))
            .args(["run", program.to_str().expect("path is Unicode")])
            .env("NEON_MAX_HEAP_MB", "200")
            .env("NEON_GC_INTERVAL", interval));
        assert_eq!(text(&output.stdout), text(&expected));
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            text(&output.stderr),
            "Exception in thread \"main\" java.lang.OutOfMemoryError: at the end\n\
             \tat OutOfMemory.main(OutOfMemory.java:25)\n"
        );
    }
}

/// Compiles a program for several runs.
fn build(program: &Path) -> PathBuf {
    let name = program.file_stem().expect("programs have names");
    let executable = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let executable = executable.with_extension("exe");
    let path = |path: &Path| path.to_str().expect("path is Unicode").to_owned();
    let output = neon(&["build", &path(program), "-o", &path(&executable)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    executable
}

/// Lets threads take turns in many different orders, all of which can be repeated.
#[test]
#[ignore = "needs clang and the runtime library"]
fn threads_can_run_in_any_order() {
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    for name in ["Threads", "Locks", "Executors1", "Concurrent"] {
        let program = programs.join(name).with_extension("java");
        let expected = fs::read(program.with_extension("out")).expect("output exists");
        let executable = build(&program);
        thread::scope(|scope| {
            for seed in 1..=20 {
                let (executable, expected) = (&executable, &expected);
                scope.spawn(move || {
                    let interval = if seed % 4 == 0 { "101" } else { "0" };
                    let output = run(Command::new(executable)
                        .env("NEON_TURNS", seed.to_string())
                        .env("NEON_GC_INTERVAL", interval));
                    let output = text(&output.stdout);
                    assert_eq!(output, text(expected), "{name}, seed {seed}");
                });
            }
        });
    }
}

/// The same for goroutines.
#[test]
#[ignore = "needs clang and the runtime library"]
fn goroutines_can_run_in_any_order() {
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    for name in ["GoGoroutines", "GoChannels", "GoSelect"] {
        let program = programs.join(name).with_extension("go");
        let expected = fs::read(program.with_extension("out")).expect("output exists");
        let executable = build(&program);
        thread::scope(|scope| {
            for seed in 1..=20 {
                let (executable, expected) = (&executable, &expected);
                scope.spawn(move || {
                    let interval = if seed % 4 == 0 { "101" } else { "0" };
                    let output = run(Command::new(executable)
                        .env("NEON_TURNS", seed.to_string())
                        .env("NEON_GC_INTERVAL", interval));
                    assert_eq!(text(&output.stdout), text(expected), "{name}, seed {seed}");
                    assert_eq!(output.status.code(), Some(0), "{name}, seed {seed}");
                });
            }
        });
    }
}

/// Runs all Go programs next to a goroutine that creates objects all the time. Two that rely
/// on time are left out, since the other goroutine can take any amount of it.
#[test]
#[ignore = "needs clang and the runtime library"]
fn go_programs_do_the_same_next_to_another_goroutine() {
    const OTHER: &str = "
func main() {
	go func() {
		var kept [][]string
		for i := 0; ; i++ {
			kept = append(kept, []string{string(rune('a' + i%26))})
			if len(kept) == 10 {
				kept = nil
			}
		}
	}()
	originalMain()
}
";
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("goroutines");
    fs::create_dir_all(&folder).expect("folder can be created");
    let check = |program: &Path| {
        let name = program.file_name().expect("programs have names");
        // Other tests build the program itself at the same time.
        let name = format!("NextTo{}", name.to_str().expect("name is Unicode"));
        let source = fs::read_to_string(program).expect("program is readable");
        let main = "func main() {";
        assert_eq!(source.matches(main).count(), 1, "{}", program.display());
        let copy = folder.join(name);
        let source = source.replace(main, "func originalMain() {") + OTHER;
        fs::write(&copy, source).expect("copy can be written");
        let expected = fs::read(program.with_extension("out")).expect("output exists");
        let executable = build(&copy);
        for (seed, interval) in [("1", "7"), ("2", "997")] {
            let output = run(Command::new(&executable)
                .env("NEON_TURNS", seed)
                .env("NEON_GC_INTERVAL", interval));
            let errors = text(&output.stderr);
            assert!(output.status.success(), "{}: {errors}", program.display());
            assert_eq!(
                text(&output.stdout),
                text(&expected),
                "{}",
                program.display()
            );
        }
    };
    let programs: Vec<PathBuf> = fs::read_dir(programs)
        .expect("programs exist")
        .map(|entry| entry.expect("entry is readable").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "go"))
        .filter(|path| {
            path.file_stem()
                .is_some_and(|name| name != "GoGoroutines" && name != "GoChannels")
        })
        .collect();
    thread::scope(|scope| {
        for program in &programs {
            scope.spawn(|| check(program));
        }
    });
}

/// `go` printed the same, followed by what the goroutines were doing. It mentions the size of the
/// stack when that is full.
#[test]
#[ignore = "needs clang and the runtime library"]
fn goroutines_can_end_programs() {
    const DEADLOCK: &str = "fatal error: all goroutines are asleep - deadlock!\n";
    for (index, (code, printed, message)) in [
        (
            "go func() { panic(\"in goroutine\") }(); select {}",
            "",
            "panic: in goroutine\n",
        ),
        (
            "defer fmt.Println(\"no\"); go func() { defer fmt.Println(\"yes\"); var m map[int]int; m[1] = 1 }(); time.Sleep(time.Hour)",
            "yes\n",
            "panic: assignment to entry in nil map\n",
        ),
        (
            "go func() { defer func() { panic(fmt.Sprint(\"again \", recover())) }(); panic(\"one\") }(); select {}",
            "",
            "panic: one [recovered]\n\tpanic: again one\n",
        ),
        ("select {}", "", DEADLOCK),
        ("var c chan int; <-c", "", DEADLOCK),
        ("var c chan int; for range c { }", "", DEADLOCK),
        ("c := make(chan int, 1); c <- 1; c <- 1", "", DEADLOCK),
        (
            "c := make(chan int); go func() { <-c }(); select { case v := <-c: fmt.Println(v) }",
            "",
            DEADLOCK,
        ),
        (
            "c := make(chan int); go func() { c <- 1 }(); fmt.Println(<-c); close(c); close(c)",
            "1\n",
            "panic: close of closed channel\n",
        ),
        (
            "c := make(chan int); go func() { close(c) }(); select { case c <- 1: }",
            "",
            "panic: send on closed channel\n",
        ),
        (
            "n := -1; c := make(chan int, n); close(c)",
            "",
            "panic: makechan: size out of range\n",
        ),
        ("go func() { select {} }(); select {}", "", DEADLOCK),
        (
            "go func() { time.Sleep(1000); fmt.Println(\"late\") }(); select {}",
            "late\n",
            DEADLOCK,
        ),
        (
            "var f func(); go f(); select {}",
            "",
            "fatal error: go of nil func value\n",
        ),
        (
            "go deep(1, nil); select {}",
            "",
            "fatal error: stack overflow\n",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let source = format!(
            "package main\nimport (\"fmt\"; \"time\")\n\
             func deep(n int, s []int) int {{ t := append(s, n); return deep(n+1, t[:1]) + len(t) }}\n\
             func main() {{ fmt.Println(\"before\"); time.Sleep(1)\n{code} }}\n"
        );
        let output = run_source(&format!("Goroutine{index}.go"), &source);
        assert_eq!(text(&output.stderr), message, "{code}");
        assert_eq!(text(&output.stdout), format!("before\n{printed}"), "{code}");
        assert_eq!(output.status.code(), Some(2), "{code}");
    }
}

/// Finds mistakes in programs with threads, and the same ones each time.
#[test]
#[ignore = "needs clang and the runtime library"]
fn seeds_repeat_mistakes_with_threads() {
    let results = |name: &str, source: &str| {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.java"));
        fs::write(&path, source).expect("source can be written");
        let executable = build(&path);
        let results = (1..=8).map(|seed| {
            let result = || {
                let output = run(Command::new(&executable).env("NEON_TURNS", seed.to_string()));
                text(&output.stdout) + &text(&output.stderr)
            };
            let first = result();
            assert_eq!(first, result(), "{name}, seed {seed}");
            first
        });
        results.collect::<Vec<_>>()
    };
    // Two threads change a variable without a lock.
    let race = results(
        "Race",
        "class Race { static int n;
            static void add() { int old = n; for (int i = 0; i < 3; i++) { } n = old + 1; }
            static void addAll() { for (int i = 0; i < 1000; i++) add(); }
            public static void main(String[] args) throws InterruptedException {
                Thread other = new Thread(Race::addAll); other.start(); addAll(); other.join();
                System.out.print(n); } }",
    );
    assert!(race.iter().any(|sum| sum != "2000"), "{race:?}");
    // They take two locks in different orders.
    let deadlock = results(
        "Deadlock",
        "class Deadlock { static void both(Object a, Object b) {
                synchronized (a) { Thread.yield(); for (int i = 0; i < 9999; i++) { }
                    synchronized (b) { } } }
            public static void main(String[] args) throws InterruptedException {
                Object a = new Object(), b = new Object();
                Thread other = new Thread(() -> both(a, b)); other.start(); both(b, a);
                other.join(); System.out.print(\"done\"); } }",
    );
    let found = "deadlock: all threads wait for each other\n";
    assert!(deadlock.iter().any(|end| end == found), "{deadlock:?}");
    assert!(deadlock.iter().all(|end| end == found || end == "done"));
}

/// Runs all programs next to another thread, which creates objects all the time. Turns can change
/// in every loop, and every allocation collects garbage.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_do_the_same_next_to_another_thread() {
    const OTHER: &str = r#"
class $Name {
    static int count;
    public static void main(String[] args) throws Throwable {
        Thread other = new Thread(() -> {
            Object kept = null;
            while (true) {
                for (int i = 0; i < 10; i++) kept = new Object[] {kept, "text" + count++};
                kept = null;
                try { Thread.sleep(count / 10 % 60); } catch (InterruptedException e) { return; }
            }
        }, "other");
        other.setDaemon(true);
        other.start();
        $Program.original(args);
    }
}
"#;
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("threads");
    let check = |program: &Path| {
        let name = program.file_stem().expect("programs have names");
        let name = name.to_str().expect("name is Unicode");
        let source = fs::read_to_string(program).expect("program is readable");
        let main = "static void main(";
        assert_eq!(source.matches(main).count(), 1, "{name}");
        // The first class with this method starts, which is the one at the end.
        let source = source.replace(main, "static void original(");
        let other = OTHER.replace("$Name", "NextTo").replace("$Program", name);
        // Programs in the same folder could use each other's classes.
        let folder = folder.join(name);
        fs::create_dir_all(&folder).expect("folder can be created");
        let copy = folder.join(format!("{name}.java"));
        fs::write(&copy, source + &other).expect("copy can be written");
        let is_large = name == "Maps" || name == "ObjectValues";
        let expected = fs::read(program.with_extension("out")).expect("output exists");
        for (seed, interval) in [("1", "1"), ("2", "997")] {
            let interval = if is_large { "997" } else { interval };
            let output = run(Command::new(env!("CARGO_BIN_EXE_neon"))
                .args(["run", copy.to_str().expect("path is Unicode")])
                .env("NEON_TURNS", seed)
                .env("NEON_GC_INTERVAL", interval)
                .stdin(Stdio::null()));
            let errors = text(&output.stderr);
            assert!(output.status.success(), "{name}: {errors}");
            assert_eq!(text(&output.stdout), text(&expected), "{name}");
        }
    };
    let programs: Vec<PathBuf> = fs::read_dir(programs)
        .expect("programs exist")
        .map(|entry| entry.expect("entry is readable").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "java")
        })
        .collect();
    thread::scope(|scope| {
        for program in &programs {
            scope.spawn(|| check(program));
        }
    });
}

/// Runs all programs with a setting of the garbage collector for each allocation.
fn run_all_with(setting: &str) {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let programs = ["programs", "failures"].map(|folder| tests.join(folder));
    let programs: Vec<PathBuf> = programs
        .iter()
        .flat_map(|folder| fs::read_dir(folder).expect("programs exist"))
        .map(|entry| entry.expect("entry is readable").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "java" || extension == "go")
        })
        .collect();
    let check = |program: &PathBuf| {
        let name = program.file_stem().expect("programs have names");
        // These keep many objects, all of which are visited each time.
        let is_large = name == "Maps" || name == "ObjectValues";
        let output = run(Command::new(env!("CARGO_BIN_EXE_neon"))
            .args(["run", program.to_str().expect("path is Unicode")])
            .env(setting, if is_large { "997" } else { "1" })
            .stdin(Stdio::null()));
        for (extension, actual) in [("out", &output.stdout), ("err", &output.stderr)] {
            if let Ok(expected) = fs::read(program.with_extension(extension)) {
                assert_eq!(text(actual), text(&expected), "{}", program.display());
            }
        }
        assert!(!text(&output.stderr).contains("broken memory"));
    };
    thread::scope(|scope| {
        for program in &programs {
            scope.spawn(|| check(program));
        }
    });
}

#[test]
#[ignore = "needs clang and the runtime library"]
fn division_by_zero_ends_java_programs_like_an_exception() {
    let output = run_java(
        "ByZero",
        "static int zero() { return 0; }
         public static void main(String[] args) {
             System.out.print(\"before\");
             System.out.println(\"never \" + 1 % zero());
         }",
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "before");
    assert_eq!(
        text(&output.stderr),
        "Exception in thread \"main\" java.lang.ArithmeticException: / by zero\n\
         \tat ByZero.main(ByZero.java:4)\n"
    );
}

/// The messages are those of `java`, except that it lists its own methods and adds details to a
/// `NullPointerException` and a `ClassCastException`.
#[test]
#[ignore = "needs clang and the runtime library"]
fn failures_end_java_programs_like_exceptions() {
    let failures = [
        (
            "int[] a = new int[3]; a[args.length + 3] = 1;",
            "ArrayIndexOutOfBoundsException: Index 3 out of bounds for length 3",
        ),
        (
            "int[] a = new int[3]; a[args.length - 1]++;",
            "ArrayIndexOutOfBoundsException: Index -1 out of bounds for length 3",
        ),
        (
            "int[] a = new int[args.length - 1];",
            "NegativeArraySizeException: -1",
        ),
        ("int[] a = null; a[1] = 1;", "NullPointerException"),
        ("String s = null; s.length();", "NullPointerException"),
        (
            "StringBuilder b = null; b.append(1);",
            "NullPointerException",
        ),
        (
            "new StringBuilder(\"ab\").deleteCharAt(2);",
            "StringIndexOutOfBoundsException: Index 2 out of bounds for length 2",
        ),
        (
            "\"abc\".charAt(3);",
            "StringIndexOutOfBoundsException: Index 3 out of bounds for length 3",
        ),
        (
            "\"abc\".substring(2, 1);",
            "StringIndexOutOfBoundsException: Range [2, 1) out of bounds for length 3",
        ),
        (
            "Integer.parseInt(\"x1\");",
            "NumberFormatException: For input string: \"x1\"",
        ),
        (
            "int[] a = {1}; a[5] = 1 / args.length;",
            "ArithmeticException: / by zero",
        ),
    ];
    thread::scope(|scope| {
        for (index, (code, message)) in failures.into_iter().enumerate() {
            scope.spawn(move || {
                let body = format!("public static void main(String[] args) {{ {code} }}");
                let name = format!("Failure{index}");
                let output = run_java(&name, &body);
                assert_eq!(output.status.code(), Some(1), "{code}");
                let expected = format!(
                    "Exception in thread \"main\" java.lang.{message}\n\tat {name}.main({name}.java:1)\n"
                );
                assert_eq!(text(&output.stderr), expected, "{code}");
            });
        }
    });
}

/// The messages are those of `java`, with the same exception as above.
#[test]
#[ignore = "needs clang and the runtime library"]
fn misused_enums_end_java_programs_like_exceptions() {
    let failures = [
        (
            "Level.valueOf(\"MID\");",
            "IllegalArgumentException: No enum constant some.where.Enum0.Level.MID",
        ),
        ("Level.valueOf(null);", "NullPointerException: Name is null"),
        (
            "Level l = null; switch (l) { default: }",
            "NullPointerException",
        ),
    ];
    thread::scope(|scope| {
        for (index, (code, message)) in failures.into_iter().enumerate() {
            scope.spawn(move || {
                let name = format!("Enum{index}");
                let source = format!(
                    "package some.where; class {name} {{ enum Level {{ LOW, HIGH }}
                     public static void main(String[] args) {{ {code} }} }}"
                );
                let output = run_source(&format!("{name}.java"), &source);
                assert_eq!(output.status.code(), Some(1), "{code}");
                let caller = if code.contains("valueOf") {
                    format!("\tat some.where.{name}$Level.valueOf({name}.java:1)\n")
                } else {
                    String::new()
                };
                let expected = format!(
                    "Exception in thread \"main\" java.lang.{message}\n{caller}\
                     \tat some.where.{name}.main({name}.java:2)\n"
                );
                assert_eq!(text(&output.stderr), expected, "{code}");
            });
        }
    });
}

/// The `.err` file next to each program is what `java` printed to standard error for its
/// compiled classes, without the lines for `Thread.run`, since neon leaves out the library.
#[test]
#[ignore = "needs clang and the runtime library"]
fn stack_traces_are_those_of_java() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/failures");
    for name in ["Trace", "Init", "LambdaTrace", "NestTrace", "ThreadTrace"] {
        let program = directory.join(format!("{name}.java"));
        let expected = fs::read(program.with_extension("err")).expect("output exists");
        let output = neon(&["run", program.to_str().expect("path is Unicode")]);
        assert_eq!(output.status.code(), Some(1), "{name}");
        assert_eq!(text(&output.stderr), text(&expected), "{name}");
    }
}

#[test]
#[ignore = "needs clang and the runtime library"]
fn arguments_reach_the_program() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("Echo.java");
    let source = "class Echo { public static void main(String[] args) {
        for (String a : args) System.out.print(a + \"|\"); } }";
    fs::write(&path, source).expect("source can be written");
    let path = path.to_str().expect("path is Unicode");
    let output = neon(&["run", path, "a b", "--trace", "", "\u{e9}\u{1f600}\"", "-o"]);
    assert_eq!(text(&output.stdout), "a b|--trace||\u{e9}\u{1f600}\"|-o|");
}

#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_read_their_input() {
    let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/failures/Ask.java");
    let mut child = Command::new(env!("CARGO_BIN_EXE_neon"))
        .args(["run", program.to_str().expect("path is Unicode")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("neon starts");
    let mut input = child.stdin.take().expect("input is open");
    input
        .write_all(b"Neon User\n3 1 2\r\n3\nl1\n\nl3\n-\nx y\nz")
        .expect("input is read");
    drop(input);
    let output = child.wait_with_output().expect("program ends");
    // As printed by `java`.
    let expected = "Name? Numbers? Neon User 6\n[l1]\n[]\n[l3]\nx|y|z|false\n";
    assert_eq!(text(&output.stdout), expected);
    let errors = text(&output.stderr);
    assert!(
        errors.starts_with("Exception in thread \"main\" java.util.NoSuchElementException\n"),
        "{errors}"
    );
}

/// The project has packages in the folders of Maven, and is named by its folder or a build file.
/// `java` printed the output.
#[test]
#[ignore = "needs clang and the runtime library"]
fn projects_run_by_their_folder_or_build_file() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projects/crud");
    let expected = fs::read(project.join("expected.out")).expect("output exists");
    for arguments in [&["run"][..], &["run", "."], &["run", "build.gradle"]] {
        let input = fs::File::open(project.join("input.txt")).expect("input exists");
        let output = run(Command::new(env!("CARGO_BIN_EXE_neon"))
            .args(arguments)
            .current_dir(&project)
            .stdin(input));
        assert_eq!(text(&output.stderr), "", "{arguments:?}");
        assert_eq!(text(&output.stdout), text(&expected), "{arguments:?}");
    }
}

/// The archive contains compiled classes. `build.sh` next to it created it, and saved what `java`
/// printed.
#[test]
#[ignore = "needs clang and the runtime library"]
fn archives_with_compiled_classes_run() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projects/bytecode");
    let expected = |name: &str| fs::read(project.join(name)).expect("output exists");
    for setting in ["NEON_GC_CHECK", "NEON_GC_INTERVAL"] {
        let output = run(Command::new(env!("CARGO_BIN_EXE_neon"))
            .args(["run", "calc.jar"])
            .current_dir(&project)
            .env(setting, "1"));
        assert_eq!(text(&output.stderr), text(&expected("expected.err")));
        assert_eq!(text(&output.stdout), text(&expected("expected.out")));
        assert_eq!(output.status.code(), Some(1));
    }
}

/// The programs of the other tests do the same if they are compiled to bytecode first. The archives
/// have those that need nothing unsupported.
#[test]
#[ignore = "needs clang and the runtime library"]
fn programs_do_the_same_from_bytecode() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let folder = tests.join("projects/bytecode/programs");
    let archives: Vec<PathBuf> = fs::read_dir(&folder)
        .expect("archives exist")
        .map(|entry| entry.expect("entry is readable").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "jar"))
        .collect();
    assert!(archives.len() >= 20, "{}", archives.len());
    let read = |folder: &Path, name: &str, extension: &str| {
        let bytes = fs::read(folder.join(name).with_extension(extension)).ok();
        bytes.map(|bytes| text(&bytes))
    };
    thread::scope(|scope| {
        for archive in &archives {
            let (tests, folder) = (&tests, &folder);
            scope.spawn(move || {
                let name = archive.file_stem().and_then(|name| name.to_str());
                let name = name.expect("names are Unicode");
                let output = neon(&["run", archive.to_str().expect("path is Unicode")]);
                let errors = read(&tests.join("failures"), name, "err");
                assert_eq!(text(&output.stderr), errors.unwrap_or_default(), "{name}");
                let expected = read(&tests.join("programs"), name, "out");
                if let Some(expected) = expected.or_else(|| read(folder, name, "out")) {
                    assert_eq!(text(&output.stdout), expected, "{name}");
                }
            });
        }
    });
}

#[test]
#[ignore = "needs clang and the runtime library"]
fn division_by_zero_traps_in_nir() {
    let source = "module m
function @divide(%a: i32) -> i32 {
entry:
    %b = sub %a, %a
    %c = sdiv %a, %b
    return %c
}
function @main() -> i32 {
entry:
    %one = const.i32 1
    %x = call @divide(%one)
    return %x
}
";
    assert!(!run_source("trap.nir", source).status.success());
}

/// `go` also lists what the goroutines were doing, with addresses that differ between runs.
#[test]
#[ignore = "needs clang and the runtime library"]
fn panics_end_go_programs() {
    for (name, code, message) in [
        ("PanicDivide", "1 / zero", "integer divide by zero"),
        (
            "PanicRest",
            "uint8(1) % uint8(zero)",
            "integer divide by zero",
        ),
        ("PanicShift", "1 << (zero - 1)", "negative shift amount"),
        (
            "PanicIndex",
            "list[zero+5]",
            "index out of range [5] with length 3",
        ),
        ("PanicNegative", "list[zero-1]", "index out of range [-1]"),
        (
            "PanicText",
            "\"abc\"[zero+3]",
            "index out of range [3] with length 3",
        ),
        (
            "PanicArray",
            "array[uint64(zero)-1]",
            "index out of range [18446744073709551615] with length 3",
        ),
        (
            "PanicHigh",
            "list[:zero+5]",
            "slice bounds out of range [:5] with capacity 4",
        ),
        (
            "PanicArrayHigh",
            "array[:zero+4]",
            "slice bounds out of range [:4] with length 3",
        ),
        (
            "PanicLow",
            "list[zero+4:]",
            "slice bounds out of range [4:3]",
        ),
        (
            "PanicLimit",
            "list[:2:zero+5]",
            "slice bounds out of range [::5] with capacity 4",
        ),
        (
            "PanicMiddle",
            "list[:zero+3:2]",
            "slice bounds out of range [:3:2]",
        ),
        (
            "PanicFirst",
            "list[zero+3:2:3]",
            "slice bounds out of range [3:2:]",
        ),
        (
            "PanicMake",
            "make([]int, zero-1)",
            "makeslice: len out of range",
        ),
        (
            "PanicCapacity",
            "make([]int, 2, zero)",
            "makeslice: cap out of range",
        ),
        (
            "PanicField",
            "(*struct{ a, b int })(nil).b",
            "invalid memory address or nil pointer dereference",
        ),
        (
            "PanicPointer",
            "*(*int)(nil)",
            "invalid memory address or nil pointer dereference",
        ),
        (
            "PanicFunction",
            "(func() int)(nil)()",
            "invalid memory address or nil pointer dereference",
        ),
        (
            "PanicElement",
            "[]struct{ a int }{{1}}[zero+1].a",
            "index out of range [1] with length 1",
        ),
    ] {
        let source = format!(
            "package main\nimport \"fmt\"\nfunc main() {{\n\tzero := 0\n\
             \tarray := [3]int{{}}\n\tlist := make([]int, 3, 4)\n\t_, _, _ = zero, list, array\n\
             \tfmt.Println(\"before\")\n\tfmt.Println(\"never\", {code})\n}}\n"
        );
        let output = run_source(&format!("{name}.go"), &source);
        assert_eq!(output.status.code(), Some(2), "{code}");
        assert_eq!(text(&output.stdout), "before\n", "{code}");
        let expected = format!("panic: runtime error: {message}\n");
        assert_eq!(text(&output.stderr), expected, "{code}");
    }
}

/// Programs with and without `defer` treat panics differently, but report them in the same way.
#[test]
#[ignore = "needs clang and the runtime library"]
fn uncaught_panics_describe_their_values() {
    for (index, (code, message)) in [
        ("panic(\"a\\nb\")", "a\n\tb"),
        ("panic(S(\"x\"))", "main.S(\"x\")"),
        ("panic(-1.5)", "-1.5"),
        ("panic(fmt.Errorf(\"e %d\", 1))", "e 1"),
        (
            "panic(nil)",
            "runtime error: panic called with nil argument",
        ),
        (
            "var a any = S(\"s\"); fmt.Println(a.(int))",
            "interface conversion: interface {} is main.S, not int",
        ),
        (
            "var a, b any = []int{}, []int{}; fmt.Println(a == b)",
            "runtime error: comparing uncomparable type []int",
        ),
        (
            "fmt.Println([]int{1}[one])",
            "runtime error: index out of range [1] with length 1",
        ),
        ("defer func() { panic(2) }(); panic(1)", "1\n\tpanic: 2"),
        (
            "defer func() { recover(); panic(2) }(); panic(1)",
            "1 [recovered]\n\tpanic: 2",
        ),
        (
            "defer func() { panic(recover()) }(); panic(1)",
            "1 [recovered, repanicked]",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for unused in ["", "func unused() { defer fmt.Println() }"] {
            let source = format!(
                "package main\nimport \"fmt\"\ntype S string\n{unused}\nfunc main() {{\n\
                 \tone := 1\n\t_ = one\n\tfmt.Println(\"before\")\n\t{code}\n}}\n"
            );
            let name = format!("Uncaught{index}{}.go", unused.len());
            let output = run_source(&name, &source);
            assert_eq!(
                text(&output.stderr),
                format!("panic: {message}\n"),
                "{code}"
            );
            assert_eq!(text(&output.stdout), "before\n", "{code}");
            assert_eq!(output.status.code(), Some(2), "{code}");
        }
    }
}

#[test]
#[ignore = "needs clang and the runtime library"]
fn exit_codes_are_passed_on() {
    let source = "module m\nfunction @main() -> i32 {\nb:\n%c = const.i32 42\nreturn %c\n}\n";
    assert_eq!(run_source("exit.nir", source).status.code(), Some(42));
}

#[test]
fn errors_name_the_file_and_position() {
    let output = run_java("Broken", "\n  Process field;");
    assert_eq!(output.status.code(), Some(1));
    let errors = text(&output.stderr);
    assert!(errors.starts_with("error: "), "{errors}");
    assert!(
        errors.ends_with("Broken.java:2:3: not supported yet: the class `Process`\n"),
        "{errors}"
    );
}

#[test]
fn programs_without_main_are_rejected() {
    let output = run_java("NoMain", "static void main() {}");
    assert!(text(&output.stderr).contains("no entry point"));
}

/// The main thread's stack alone would not be enough for this.
#[test]
fn deeply_nested_programs_compile() {
    for (name, code) in [
        ("DeepSum", "i = ".to_owned() + &"1 + i + ".repeat(95) + "1;"),
        ("DeepSign", "i = ".to_owned() + &"- ".repeat(190) + "i;"),
        (
            "DeepChoice",
            "i = ".to_owned() + &"b ? 1 : ".repeat(180) + "1;",
        ),
    ] {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.java"));
        let source = format!("class {name} {{ static void f(int i, boolean b) {{ {code} }} }}");
        fs::write(&path, source).expect("source can be written");
        let output = neon(&["emit", "nir", path.to_str().expect("path is Unicode")]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
    }
    let shifts = "1<<n + ".repeat(190);
    let source = format!(
        "package main\nfunc main() {{\n\tn := 1\n\t{}n = {shifts}1{}\n}}\n",
        "{".repeat(190),
        "}".repeat(190)
    );
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("DeepShift.go");
    fs::write(&path, source).expect("source can be written");
    let output = neon(&["emit", "nir", path.to_str().expect("path is Unicode")]);
    assert!(output.status.success(), "{}", text(&output.stderr));
}
