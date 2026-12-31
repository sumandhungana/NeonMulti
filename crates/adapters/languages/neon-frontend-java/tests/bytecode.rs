//! Tests programs in archives with compiled classes. The class files come from `classes`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::thread;

use neon_compiler::Tracer;
use neon_compiler::ports::{AdapterError, Files, Frontend, FrontendError, Silent, Source};
use neon_frontend_java::Java;
use neon_nir::Module;

/// The files in the archive `app.jar`.
#[derive(Debug, Clone)]
struct Archive(BTreeMap<String, Vec<u8>>);

fn normal(path: &Path) -> String {
    path.to_str().expect("path is Unicode").replace('\\', "/")
}

impl Files for Archive {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AdapterError> {
        let path = normal(path);
        let name = path.strip_prefix("app.jar/");
        let bytes = name.and_then(|name| self.0.get(name)).cloned();
        bytes.ok_or_else(|| format!("{path}: missing").into())
    }

    fn list(&self, folder: &Path) -> Vec<String> {
        let folder = normal(folder) + "/";
        let paths = self.0.keys().map(|path| format!("app.jar/{path}"));
        let names = paths.filter_map(|path| {
            let rest = path.strip_prefix(&folder)?;
            rest.split('/').next().map(str::to_owned)
        });
        names.collect()
    }
}

fn class_file(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/classes");
    fs::read(folder.join(format!("{name}.class"))).expect("the class file exists")
}

impl Archive {
    fn new(manifest: &str, classes: &[&str]) -> Self {
        let mut files = BTreeMap::from([("META-INF/MANIFEST.MF".to_owned(), manifest.into())]);
        for name in classes {
            files.insert(format!("{name}.class"), class_file(name));
        }
        Self(files)
    }

    fn compile(&self) -> Result<Module, String> {
        let source = Source {
            path: Path::new("app.jar"),
            contents: b"PK",
            files: self,
        };
        let module =
            Java.compile(&source, &Tracer::new(&Silent))
                .map_err(|error| match &error {
                    FrontendError::At {
                        file: Some(file), ..
                    } => format!("{}:{error}", normal(file)),
                    _ => error.to_string(),
                })?;
        neon_nir::verify_module(&module).unwrap_or_else(|errors| panic!("{errors}\n{module}"));
        Ok(module)
    }

    fn error(&self) -> String {
        let error = self.compile().expect_err("the program is not valid");
        error.replace('\\', "/")
    }
}

#[test]
fn only_what_runs_is_compiled() {
    let module = Archive::new("Main-Class: Small\n", &["Small", "Partly"]).compile();
    let module = module.unwrap_or_else(|error| panic!("{error}"));
    let has = |name: &str| {
        let mut functions = module.functions().iter();
        functions.any(|function| function.name.starts_with(name))
    };
    assert!(has("main") && has("Small.count(int, long)") && has("Partly.supported(int)"));
    // Nothing creates an object.
    assert!(!has("Small.<init>"));
}

#[test]
fn objects_have_their_methods_and_constructors() {
    let module = Archive::new("Main-Class: Objects\n", &["Objects"]).compile();
    let module = module.unwrap_or_else(|error| panic!("{error}"));
    for name in ["Objects.<init>(String, int)", "Objects.get(Object, int)"] {
        let mut functions = module.functions().iter();
        assert!(functions.any(|function| function.name == name), "{name}");
    }
}

#[test]
fn unsupported_code_that_the_program_needs_is_an_error() {
    let creates = Archive::new("Main-Class: Creates\n", &["Creates"]);
    assert_eq!(
        creates.error(),
        "app.jar/Creates.class:45:1: not supported yet: `invokedynamic` (lambda expressions \
         and joined text) in bytecode"
    );
    // Without anything that it can do, a method of another class is no better.
    let relies = Archive::new("Main-Class: Relies\n", &["Relies", "Never"]);
    assert_eq!(
        relies.error(),
        "app.jar/Never.class:57:1: not supported yet: `invokedynamic` (lambda expressions and \
         joined text) in bytecode (needed by app.jar/Relies.class:51)"
    );
}

#[test]
fn archives_name_the_class_to_start() {
    let error = |manifest: &str| Archive::new(manifest, &["Small"]).error();
    assert_eq!(
        error("Manifest-Version: 1.0\n"),
        " the archive does not say which class it starts with (`Main-Class`)"
    );
    assert_eq!(
        error("Main-Class: a.Other\n"),
        " the archive does not have the class `a.Other` it starts with"
    );
    assert_eq!(
        error("Main-Class: C:/Small\n"),
        " the archive does not have the class `C:.Small` it starts with"
    );
    assert_eq!(
        Archive::new("Main-Class: Relies\n", &["Relies"]).error(),
        "app.jar/Relies.class:51:1: the archive has no class `Never`"
    );
}

#[test]
fn archives_can_have_code_for_newer_versions() {
    let mut archive = Archive::new("Main-Class: Small\nMulti-Release: true\n", &["Partly"]);
    let mut add = |path: &str, bytes: Vec<u8>| archive.0.insert(path.to_owned(), bytes);
    add("Small.class", b"old".to_vec());
    add("META-INF/versions/9/Small.class", b"newer".to_vec());
    add("META-INF/versions/17/Small.class", class_file("Small"));
    add("META-INF/versions/22/Small.class", b"too new".to_vec());
    archive.compile().unwrap_or_else(|error| panic!("{error}"));
    let manifest = b"Main-Class: Small\n".to_vec();
    archive
        .0
        .insert("META-INF/MANIFEST.MF".to_owned(), manifest);
    assert_eq!(
        archive.error(),
        "app.jar/Small.class:1:1: the class file is damaged: it does not begin like one"
    );
}

/// Whatever is wrong with a class file, it leads to an error or to valid NIR. `NEON_DAMAGES` sets
/// how many files to try instead of a few.
#[test]
fn damaged_class_files_are_no_danger() {
    for (name, classes) in [
        ("Small", &["Small", "Partly"][..]),
        ("Objects", &["Objects"]),
    ] {
        damage(name, classes);
    }
}

fn damage(name: &str, classes: &[&str]) {
    let original = Archive::new(&format!("Main-Class: {name}\n"), classes);
    let file = &format!("{name}.class");
    let bytes = &original.0[file];
    let count = std::env::var("NEON_DAMAGES");
    let count = count.map_or(240, |count| count.parse().expect("a number"));
    let threads = thread::available_parallelism().map_or(1, usize::from);
    let damage = |number: usize| {
        let mut bytes = bytes.clone();
        // A fixed sequence without a visible pattern.
        let random = (number as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 16;
        let index = usize::try_from(random >> 8).unwrap_or(0) % bytes.len();
        match random % 6 {
            0 => bytes.truncate(index),
            1 => bytes[index] = 0xff,
            2 => bytes[index] = 0,
            3 => bytes[index] = bytes[index].wrapping_add(1),
            4 => bytes[index] = bytes[index].wrapping_sub(1),
            _ => bytes[index] ^= 1 << (random >> 3 & 7),
        }
        bytes
    };
    let (original, damage) = (&original, &damage);
    thread::scope(|scope| {
        for first in 0..threads {
            scope.spawn(move || {
                for number in (first..count).step_by(threads) {
                    let mut archive = original.clone();
                    archive.0.insert(file.clone(), damage(number));
                    // An invalid module or a panic fails the test.
                    let _ = archive.compile();
                }
            });
        }
    });
}
