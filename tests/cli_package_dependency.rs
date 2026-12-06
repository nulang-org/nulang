//! Exercise actual package subprocesses against a disposable local dependency.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "nulang-package-path-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for dir in ["app/src", "app/tests", "util/src", "store"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for (name, text) in [
            ("app/Nulang.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nutil = { path = \"../util\" }\n"),
            ("util/Nulang.toml", "[package]\nname = \"util\"\nversion = \"0.1.0\"\n"),
            ("util/src/lib.nula", "pub fn answer() -> Int = 42\n"),
            ("app/src/main.nula", "import @nulang/util\nfn main() { perform IO.print(answer()) }\n"),
            ("app/tests/dependency.nula", "import @nulang/util\nfn main() { perform Test.assert_eq(answer(), 42) }\n"),
        ] {
            std::fs::write(root.join(name), text).unwrap();
        }
        Self(root)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_nulang"))
            .arg("nula")
            .args(args)
            .current_dir(self.0.join("app"))
            .env_remove("NULANG_MODULE_PATH")
            .env(
                "NULANG_STDLIB",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("src/stdlib"),
            )
            .env("NULANG_STORE_PATH", self.0.join("store"))
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
#[test]
fn local_dependency_build_and_run() {
    let f = Fixture::new();
    ok(f.run(&["build"]));
    assert_eq!(ok(f.run(&["run"])).trim(), "42");
}
#[test]
fn local_dependency_json_build() {
    let f = Fixture::new();
    let output = ok(f.run(&["build", "--json"]));
    assert!(output.contains("\"ok\":true"), "{output}");
    assert!(f.0.join("app/.nula/dist/app.nbc").is_file());
}
#[test]
fn local_dependency_human_test() {
    let f = Fixture::new();
    let output = ok(f.run(&["test"]));
    assert!(output.contains("tests/dependency.nula ... ok"), "{output}");
}
#[test]
fn local_dependency_json_test() {
    let f = Fixture::new();
    let output = ok(f.run(&["test", "--json"]));
    assert!(
        output.contains("\"ok\":true")
            && output.contains("\"name\":\"tests/dependency.nula\"")
            && output.contains("\"status\":\"ok\""),
        "{output}"
    );
}

fn lock_field(lockfile: &str, key: &str) -> String {
    let prefix = format!("{key} = ");
    lockfile
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .expect("lockfile must contain requested field")
        .to_owned()
}

#[test]
fn nested_dependency_mutation_changes_strong_source_identity_not_legacy_hash() {
    let f = Fixture::new();
    ok(f.run(&["build"]));
    let path = f.0.join("app/Nulang.lock");
    let before = std::fs::read_to_string(&path).unwrap();
    let legacy = lock_field(&before, "content_hash");
    let source = lock_field(&before, "source_id");
    ok(f.run(&["build"]));
    assert_eq!(before, std::fs::read_to_string(&path).unwrap());
    std::fs::write(
        f.0.join("util/src/lib.nula"),
        "pub fn answer() -> Int = 43\n",
    )
    .unwrap();
    ok(f.run(&["build"]));
    let after = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        legacy,
        lock_field(&after, "content_hash"),
        "legacy pin semantics are frozen"
    );
    assert_ne!(
        source,
        lock_field(&after, "source_id"),
        "canonical source identity must track nested source edits"
    );
    assert_eq!(ok(f.run(&["run"])).trim(), "43");
    ok(f.run(&["build"]));
    assert_eq!(after, std::fs::read_to_string(&path).unwrap());
}
