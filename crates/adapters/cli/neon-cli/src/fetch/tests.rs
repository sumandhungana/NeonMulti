//! Fetches from repositories in temporary folders.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::repository::Repository;
use super::{LOCK, fetch_from, file_names, parse_lock, pom, sha256};

/// A folder with a repository and a project, which is removed at the end.
struct Test {
    folder: PathBuf,
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn dependency(library: &str, more: &str) -> String {
    let names: Vec<&str> = library.split(':').collect();
    let version = names
        .get(2)
        .map(|version| format!("<version>{version}</version>"));
    format!(
        "<dependency><groupId>{}</groupId><artifactId>{}</artifactId>{}{more}</dependency>",
        names[0],
        names[1],
        version.unwrap_or_default()
    )
}

/// `dependencies`, given libraries with their names, and more elements after `|`.
fn dependencies(libraries: &[&str]) -> String {
    let list: String = libraries
        .iter()
        .map(|library| {
            let (library, more) = library.split_once('|').unwrap_or((library, ""));
            dependency(library, more)
        })
        .collect();
    format!("<dependencies>{list}</dependencies>")
}

fn managed(libraries: &[&str]) -> String {
    let list = dependencies(libraries);
    format!("<dependencyManagement>{list}</dependencyManagement>")
}

impl Test {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("neon-fetch-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(folder.join("project")).unwrap();
        Self { folder }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join("project").join(name)
    }

    fn repository(&self) -> Repository {
        Repository::new(self.folder.join("repository").to_str().unwrap())
    }

    fn add(&self, library: &str, end: &str, contents: &[u8]) {
        let names: Vec<&str> = library.split(':').collect();
        let [group, artifact, version] = names[..] else {
            panic!("{library}");
        };
        let folder = self.folder.join("repository").join(group.replace('.', "/"));
        let folder = folder.join(artifact).join(version);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{artifact}-{version}{end}")), contents).unwrap();
    }

    /// Adds only the description of a library.
    fn describe(&self, library: &str, contents: &str) {
        let names: Vec<&str> = library.split(':').collect();
        let text = format!(
            "<project><groupId>{}</groupId><artifactId>{}</artifactId><version>{}</version>{contents}</project>",
            names[0], names[1], names[2]
        );
        self.add(library, ".pom", text.as_bytes());
    }

    fn library(&self, library: &str, contents: &str) {
        self.describe(library, contents);
        self.sources(library, "A.java", b"class A { }");
    }

    fn sources(&self, library: &str, file: &str, contents: &[u8]) {
        let archive = crate::archive::tests::archive(&[(file, 0, contents, contents)]);
        self.add(library, "-sources.jar", &archive);
    }

    fn project(&self, contents: &str) {
        fs::write(
            self.path("pom.xml"),
            format!("<project>{contents}</project>"),
        )
        .unwrap();
    }

    fn fetch(&self) -> Result<String, String> {
        fetch_from(&self.path("pom.xml"), &self.repository())
    }

    /// The names of the libraries that a project needs.
    fn libraries(&self, contents: &str) -> Result<String, String> {
        self.project(contents);
        let libraries = pom::libraries(&self.path("pom.xml"), &self.repository())?;
        let names: Vec<_> = libraries
            .iter()
            .map(|library| library.coordinates.to_string())
            .collect();
        Ok(names.join(" "))
    }

    fn files(&self) -> Vec<String> {
        let entries = fs::read_dir(self.path("libs"))
            .into_iter()
            .flatten()
            .flatten();
        let mut names: Vec<_> = entries
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

#[test]
fn the_shortest_way_decides_on_versions() {
    let test = Test::new();
    test.describe(
        "g:a:1",
        &dependencies(&[
            "g:b:1",
            "g:t:1|<scope>test</scope>",
            "g:p:1|<scope>provided</scope>",
        ]),
    );
    test.describe(
        "g:b:1",
        &dependencies(&["g:c:1", "g:o:1|<optional>true</optional>", "g:a:9"]),
    );
    test.describe("g:c:1", "");
    test.describe("g:c:2", "");
    test.describe("g:d:1", &dependencies(&["g:c:2|<scope>runtime</scope>"]));
    let libraries = |list: &[&str]| test.libraries(&dependencies(list));
    assert_eq!(libraries(&["g:a:1"]).unwrap(), "g:a:1 g:b:1 g:c:1");
    assert_eq!(
        libraries(&["g:a:1", "g:d:1"]).unwrap(),
        "g:a:1 g:d:1 g:b:1 g:c:2"
    );
    assert_eq!(
        libraries(&["g:a:1", "g:c:[2]"]).unwrap(),
        "g:a:1 g:c:2 g:b:1"
    );
    assert_eq!(libraries(&["g:a:1|<scope>test</scope>"]).unwrap(), "");
    let exclude = |group, artifact| {
        let names = format!("<groupId>{group}</groupId><artifactId>{artifact}</artifactId>");
        format!("g:a:1|<exclusions><exclusion>{names}</exclusion></exclusions>")
    };
    assert_eq!(libraries(&[&exclude("g", "c")]).unwrap(), "g:a:1 g:b:1");
    assert_eq!(libraries(&[&exclude("*", "*")]).unwrap(), "g:a:1");
    // The project's own `dependencyManagement` also decides for libraries of libraries.
    let contents = dependencies(&["g:a:1", "g:d"]) + &managed(&["g:c:2", "g:d:1"]);
    assert_eq!(
        test.libraries(&contents).unwrap(),
        "g:a:1 g:d:1 g:b:1 g:c:2"
    );
}

#[test]
fn parents_properties_and_imports_apply() {
    let test = Test::new();
    test.describe("g:top:1", "<properties><v>1</v><w>0</w></properties><licenses><license><name>Free</name></license></licenses>");
    let parent = |library: &str| dependency(library, "").replace("dependency>", "parent>");
    let contents = parent("g:top:1")
        + "<properties><w>${v}</w><c.version>${w}</c.version></properties>"
        + &managed(&[
            "g:c:${c.version}",
            "g:bom:1|<type>pom</type><scope>import</scope>",
        ])
        + &dependencies(&["g:e:${project.version}"]);
    test.describe("g:parent:3", &contents);
    test.describe("g:bom:1", &managed(&["g:c:7", "g:d:4"]));
    let own = parent("g:parent:3") + "<artifactId>a</artifactId>" + &dependencies(&["g:c", "g:d"]);
    test.add(
        "g:a:3",
        ".pom",
        format!("<project>{own}</project>").as_bytes(),
    );
    for library in ["g:c:1", "g:d:4", "g:e:3"] {
        test.describe(library, "");
    }
    test.project(&dependencies(&["g:a:3"]));
    let libraries = pom::libraries(&test.path("pom.xml"), &test.repository()).unwrap();
    let names: Vec<_> = libraries
        .iter()
        .map(|library| library.coordinates.to_string())
        .collect();
    assert_eq!(names, ["g:a:3", "g:c:1", "g:d:4", "g:e:3"]);
    assert_eq!(libraries[0].licenses, ["Free"]);

    // The parent of the project itself can be on disk.
    let local = "<project><groupId>g</groupId><artifactId>local</artifactId><version>1</version><properties><x>4</x></properties></project>";
    fs::write(test.folder.join("pom.xml"), local).unwrap();
    let contents = parent("g:local:1") + &dependencies(&["g:d:${x}"]);
    assert_eq!(test.libraries(&contents).unwrap(), "g:d:4");
    let contents = parent("g:local:1").replace("</parent>", "<relativePath/></parent>");
    assert_eq!(
        test.libraries(&contents).unwrap_err(),
        "g:local:1 is not in the repository"
    );
}

#[test]
fn mistakes_name_the_library() {
    let test = Test::new();
    test.describe("g:a:1", &dependencies(&["g:none:1"]));
    test.describe(
        "g:loop:1",
        &dependency("g:loop:1", "").replace("dependency>", "parent>"),
    );
    test.describe(
        "g:grows:1",
        &(dependencies(&["g:x:${a}"]) + "<properties><a>${a}${a}${a}</a></properties>"),
    );
    test.add("g:broken:1", ".pom", b"<html></html>");
    for (library, message) in [
        (
            "g:a:1",
            "g:none:1 is not in the repository (needed by g:a:1)",
        ),
        ("g:b", "g:b has no version"),
        ("g:b:${b}", "g:b:${b}: the value of `${b}` is not known"),
        (
            "g:b:[1,2)",
            "g:b:[1,2): ranges of versions are not supported",
        ),
        (
            "g:b:1|<scope>system</scope>",
            "g:b:1: the scope `system` is not supported",
        ),
        (
            "g:b:1|<classifier>x</classifier>",
            "g:b:1: the classifier `x` is not supported",
        ),
        ("..:b:1", "..:b:1: `..` is not a valid name"),
        ("g:loop:1", "g:loop:1: too many files lead to this one"),
        (
            "g:broken:1",
            "g:broken:1: the outermost element must be `project`",
        ),
    ] {
        let result = test.libraries(&dependencies(&[library]));
        assert_eq!(result, Err(message.to_owned()), "{library}");
    }
    let grows = test.libraries(&dependencies(&["g:grows:1"])).unwrap_err();
    assert!(
        grows.contains("is not known (needed by g:grows:1)"),
        "{grows}"
    );
}

#[test]
fn files_are_downloaded_once_and_replaced_by_new_versions() {
    let test = Test::new();
    test.library(
        "g:a:1",
        "<licenses><license><name>MIT</name></license></licenses>",
    );
    test.library("g:a:2", &dependencies(&["g:b:1", "h:b:1"]));
    test.library("g:b:1", "");
    test.library("h:b:1", "");
    test.project(&dependencies(&["g:a:1"]));
    fs::create_dir(test.path("libs")).unwrap();
    fs::write(test.path("libs/own-sources.jar"), "x").unwrap();
    let last = |report: String| report.lines().last().unwrap().to_owned();
    assert_eq!(
        test.fetch().unwrap(),
        "g:a:1 (MIT)\n1 library in `libs`: 1 downloaded, 0 already there, 0 removed\n"
    );
    assert_eq!(test.files(), ["a-1-sources.jar", "own-sources.jar"]);
    let lock = fs::read_to_string(test.path(LOCK)).unwrap();
    let checksum = sha256::checksum(&fs::read(test.path("libs/a-1-sources.jar")).unwrap());
    assert_eq!(
        lock.lines().last().unwrap(),
        format!("{checksum} g:a:1 a-1-sources.jar")
    );
    assert_eq!(
        last(test.fetch().unwrap()),
        "1 library in `libs`: 0 downloaded, 1 already there, 0 removed"
    );
    assert_eq!(fs::read_to_string(test.path(LOCK)).unwrap(), lock);

    test.project(&dependencies(&["g:a:2"]));
    assert_eq!(
        last(test.fetch().unwrap()),
        "3 libraries in `libs`: 3 downloaded, 0 already there, 1 removed"
    );
    assert_eq!(
        test.files(),
        [
            "a-2-sources.jar",
            "g.b-1-sources.jar",
            "h.b-1-sources.jar",
            "own-sources.jar"
        ]
    );

    // Files that somebody changed are never overwritten or removed.
    fs::write(test.path("libs/a-2-sources.jar"), "changed").unwrap();
    let error = test.fetch().unwrap_err();
    assert!(
        error.ends_with(
            "a-2-sources.jar: this is not the published file; remove it to download that"
        ),
        "{error}"
    );
    test.project("");
    let report = test.fetch().unwrap();
    assert!(
        report.contains("a-2-sources.jar is not needed anymore, but was changed; it stays"),
        "{report}"
    );
    assert_eq!(test.files(), ["a-2-sources.jar", "own-sources.jar"]);
}

#[test]
fn downloads_must_have_the_known_checksums() {
    let test = Test::new();
    test.library("g:a:1", "");
    test.project(&dependencies(&["g:a:1"]));
    test.fetch().unwrap();
    let lock = fs::read(test.path(LOCK)).unwrap();
    fs::remove_file(test.path("libs/a-1-sources.jar")).unwrap();
    test.sources("g:a:1", "A.java", b"class Evil { }");
    let error = test.fetch().unwrap_err();
    assert!(
        error.starts_with("g:a:1: the download is not the file that `neon.lock` has"),
        "{error}"
    );
    assert!(test.files().is_empty());
    assert_eq!(fs::read(test.path(LOCK)).unwrap(), lock);
}

#[test]
fn libraries_without_sources_are_reported() {
    let test = Test::new();
    test.library("g:a:1", &dependencies(&["g:b:1"]));
    test.describe("g:b:1", "");
    test.library("g:k:1", "");
    test.sources("g:k:1", "A.kt", b"");
    test.library("g:d:1", "");
    test.add("g:d:1", "-sources.jar", b"<html>");
    test.project(&dependencies(&["g:a:1"]));
    let report = test.fetch().unwrap();
    assert!(
        report.contains("note: g:b:1, which g:a:1 needs, has no sources; left out\n"),
        "{report}"
    );
    assert_eq!(test.files(), ["a-1-sources.jar"]);
    for (library, message) in [
        (
            "g:b:1",
            "g:b:1 has no sources in the repository, so it cannot be used",
        ),
        (
            "g:k:1",
            "g:k:1 is written in Kotlin, which is not supported",
        ),
        ("g:d:1", "g:d:1: the archive is damaged"),
    ] {
        test.project(&dependencies(&[library]));
        assert_eq!(test.fetch().unwrap_err(), message);
        assert_eq!(test.files(), ["a-1-sources.jar"]);
    }
    fs::remove_file(test.path("pom.xml")).unwrap();
    assert!(test.fetch().unwrap_err().contains("pom.xml: "));
}

#[test]
fn lock_files_cannot_name_other_files() {
    let checksum = "a".repeat(64);
    let parse = |file: &str| parse_lock(&format!("# x\n\n{checksum} g:a:1 {file}\n"));
    assert_eq!(parse("a-1-sources.jar").unwrap().len(), 1);
    for file in [
        "../a-sources.jar",
        "b/a-sources.jar",
        "b\\a-sources.jar",
        "C:a-sources.jar",
        "Main.java",
        "",
        "a-sources.jar x",
    ] {
        assert_eq!(
            parse(file),
            Err("line 3: expected a checksum, a library and a file".to_owned())
        );
    }
    assert!(parse_lock("abc g:a:1 a-sources.jar").is_err());
    assert!(file_names(&[]).is_empty());
}

#[test]
fn projects_for_gradle_use_the_newest_versions() {
    let test = Test::new();
    test.library("g:a:1", &dependencies(&["g:b:1", "g:x:1"]));
    test.library("g:b:1", &dependencies(&["g:c:1.10"]));
    test.library("g:c:1.2", &dependencies(&["g:old:1"]));
    test.library("g:c:1.10", "");
    test.library("g:d:3", "");
    test.describe("g:bom:1", &managed(&["g:d:3"]));
    let script = "dependencies {\n  implementation 'g:c:1.2'\n  implementation('g:a:1') { exclude \
                  module: 'x' }\n  implementation platform('g:bom:1')\n  implementation 'g:d'\n}";
    fs::write(test.path("build.gradle"), script).unwrap();
    let report = fetch_from(&test.path("build.gradle"), &test.repository()).unwrap();
    assert!(report.ends_with("4 libraries in `libs`: 4 downloaded, 0 already there, 0 removed\n"));
    assert_eq!(
        test.files(),
        ["a-1", "b-1", "c-1.10", "d-3"].map(|name| format!("{name}-sources.jar"))
    );
}
