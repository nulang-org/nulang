//! The same queued saga must not silently succeed when an ask flushes it.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "nulang-saga-mailbox-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn run(&self, tail: &str) -> Output {
        let source = format!(
            r#"
workflow Saga {{
    step reserve {{
        {{
            self.comp_order = 0
            self.step_index = self.step_index + 1
        }}
    }} compensate {{ self.comp_order = self.comp_order * 10 + 1 }}
    step charge {{ self.step_index = self.step_index + 1 }} compensate {{
        self.comp_order = self.comp_order * 10 + 2
    }}
    step ship {{
        let m: Maybe[Int] = None in
        match m {{ | Some(x) => x }}
    }}
    step observe {{ self.comp_order }}
    step advance {{ self.comp_order = self.comp_order * 10 + 3 }}
}}
type Maybe[V] = Some(V) | None
actor Dummy {{ behavior noop() {{ 0 }} }}
fn main() {{
    let w = spawn Saga {{}}
    send w reserve()
    send w charge()
    send w ship()
    {tail}
}}
"#
        );
        std::fs::write(self.0.join("main.nula"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_nulang"))
            .arg("main.nula")
            .current_dir(&self.0)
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
fn assert_failure(output: Output, expected: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout={stdout}, stderr={stderr}"
    );
    assert_eq!(stdout.trim(), expected);
    assert!(
        stderr.contains("workflow step 'ship' failed")
            && stderr.contains("non-exhaustive match.raise"),
        "{stderr}"
    );
}
#[test]
fn scheduler_reports_failed_saga() {
    assert_failure(Fixture::new().run("perform IO.print(\"queued\")"), "queued");
}
#[test]
fn ask_flush_reports_failed_saga_and_reverse_compensation() {
    assert_failure(
        Fixture::new().run("perform IO.print(ask w observe())"),
        "21",
    );
}
#[test]
fn ask_flush_executes_subsequent_queued_work_after_compensation() {
    assert_failure(
        Fixture::new().run("send w advance()\nperform IO.print(ask w observe())"),
        "213",
    );
}
