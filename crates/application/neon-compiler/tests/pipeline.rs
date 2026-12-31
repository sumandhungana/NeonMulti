//! Tests the pipeline with stand-ins for every adapter, which is what the ports
//! make possible.

use std::path::Path;
use std::sync::Mutex;

use neon_compiler::ports::{
    AdapterError, CodeGenerator, Event, Frontend, FrontendError, Language, Linker, NoFiles,
    Observer, Source,
};
use neon_compiler::{CompileError, Compiler, Tracer};
use neon_nir::{Function, Module, Signature, parse_module};

/// A language whose programs name their only function.
struct Toy;

impl Frontend for Toy {
    fn language(&self) -> Language {
        Language {
            name: "Toy",
            extensions: &["toy", "ty"],
        }
    }

    fn compile(&self, source: &Source<'_>, tracer: &Tracer<'_>) -> Result<Module, FrontendError> {
        tracer.stage("read", || match source.text()? {
            "error" => Err(FrontendError::At {
                file: None,
                line: 1,
                column: 2,
                message: "bad".to_owned(),
            }),
            "panic" => panic!("expected by the test"),
            "invalid" => {
                let mut module = Module::new("toy");
                module.add_function(Function::new("f", Signature::new([], None)));
                Ok(module)
            }
            name => {
                let text = format!("module m\nfunction @{name}() -> void {{\nb:\nreturn\n}}");
                Ok(parse_module(&text).expect("text is valid"))
            }
        })
    }
}

struct Generator;

impl CodeGenerator for Generator {
    fn name(&self) -> &'static str {
        "generate"
    }

    fn generate(&self, module: &Module) -> Result<String, AdapterError> {
        Ok(format!("code of {}", module.name))
    }
}

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

impl Recorder {
    fn record(&self, text: String) {
        self.0.lock().unwrap().push(text);
    }
}

impl Observer for Recorder {
    fn notify(&self, event: &Event<'_>) {
        self.record(match event {
            Event::Language { language, .. } => format!("language {}", language.name),
            Event::Stage { name, .. } => format!("stage {name}"),
            _ => "other".to_owned(),
        });
    }
}

struct FakeLinker<'a>(&'a Recorder);

impl Linker for FakeLinker<'_> {
    fn name(&self) -> &'static str {
        "link"
    }

    fn link(&self, code: &str, output: &Path) -> Result<(), AdapterError> {
        self.0.record(format!("{} <- {code}", output.display()));
        Ok(())
    }
}

fn build(path: &str, text: &str) -> (Result<(), CompileError>, Vec<String>) {
    let recorder = Recorder::default();
    let result = Compiler {
        frontends: &[Box::new(Toy)],
        generator: &Generator,
        linker: &FakeLinker(&recorder),
        observer: &recorder,
    }
    .build(
        &Source {
            path: Path::new(path),
            contents: text.as_bytes(),
            files: &NoFiles,
        },
        Path::new("out"),
    );
    (result, recorder.0.into_inner().unwrap())
}

#[test]
fn runs_the_stages_in_order() {
    let (result, events) = build("a.ty", "main");
    assert!(result.is_ok());
    assert_eq!(
        events,
        [
            "language Toy",
            "stage read",
            "stage verify",
            "stage generate",
            "out <- code of m",
            "stage link"
        ]
    );
}

#[test]
fn stops_at_the_first_error() {
    let message = |path, text| build(path, text).0.unwrap_err().to_string();
    assert_eq!(
        message("a.c", "main"),
        "a.c: unknown language; supported file types: .toy, .ty"
    );
    assert_eq!(message("a.toy", "error"), "a.toy:1:2: bad");
    assert_eq!(
        message("a.toy", "f"),
        "a.toy: the program has no entry point"
    );
    assert!(message("a.toy", "invalid").starts_with("internal compiler error"));
    assert!(message("a.toy", "panic").starts_with("internal compiler error"));
    assert_eq!(build("a.toy", "error").1.len(), 2);
}
