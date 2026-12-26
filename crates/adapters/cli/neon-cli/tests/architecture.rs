//! Checks that dependencies between crates point the way the architecture says.
//! See `docs/adr/0002-hexagonal-architecture.md`.

use std::fs;
use std::path::{Path, PathBuf};

/// Each layer with the layers that its crates may depend on.
const LAYERS: &[(&str, &[&str])] = &[
    ("core", &["core"]),
    ("application", &["core"]),
    ("adapters/languages", &["core", "application"]),
    ("adapters/backend", &["core", "application"]),
    (
        "adapters/cli",
        &[
            "core",
            "application",
            "adapters/languages",
            "adapters/backend",
        ],
    ),
    // Compiled programs contain the runtime, but nothing of the compiler.
    ("runtime", &["runtime"]),
];

fn crates_in(layer: &str) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let directory = root.join(layer);
    fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        .map(|entry| entry.expect("entry is readable").path())
        .filter(|path| path.join("Cargo.toml").is_file())
        .collect()
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// Reads the names in the `[dependencies]` section.
fn dependencies(path: &Path) -> Vec<String> {
    let manifest = fs::read_to_string(path.join("Cargo.toml")).expect("manifest is readable");
    manifest
        .lines()
        .skip_while(|line| line.trim() != "[dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split(['.', '=', ' ']).next())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
fn dependencies_follow_the_layers() {
    for (layer, allowed) in LAYERS {
        let allowed: Vec<String> = allowed
            .iter()
            .flat_map(|layer| crates_in(layer))
            .map(|path| name(&path))
            .collect();
        let crates = crates_in(layer);
        assert!(!crates.is_empty(), "{layer} has no crates");
        for path in crates {
            for dependency in dependencies(&path) {
                assert!(
                    allowed.contains(&dependency),
                    "{} in {layer} must not depend on {dependency}",
                    name(&path)
                );
            }
        }
    }
}

#[test]
fn nir_depends_on_nothing() {
    let nir = crates_in("core")
        .into_iter()
        .find(|path| name(path) == "neon-nir");
    assert_eq!(dependencies(&nir.unwrap()), Vec::<String>::new());
}
