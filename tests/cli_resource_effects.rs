//! Exercise the actual CLI resource-grant boundary and filesystem/process effects.
use std::path::PathBuf;
use std::process::{Command, Output};

const SOURCE: &str = r#"
fn main() {
    let p = "roundtrip.txt"
    perform IO.print(perform FS.exists(p))
    perform FS.write(p, "first")
    perform FS.append(p, "-second")
    perform IO.print(perform Process.run("cat roundtrip.txt"))
    perform IO.print(perform FS.read(p))
    perform IO.print(perform FS.exists(p))
}
"#;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nulang-cli-resource-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).expect("create isolated fixture");
        let fixture = Self(path);
        std::fs::write(fixture.0.join("main.nula"), SOURCE).expect("write fixture");
        fixture
    }

    fn run(&self, grants: Option<&str>) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nulang"));
        command
            .current_dir(&self.0)
            .env(
                "NULANG_STDLIB",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/stdlib"),
            )
            .env("NULANG_STORE_PATH", self.0.join("store"));
        if let Some(grants) = grants {
            command.args(["--with", grants]);
        }
        command.arg("main.nula").output().expect("execute CLI")
    }

    fn assert_denied(&self, grants: Option<&str>, expected_category: &str) {
        let output = self.run(grants);
        assert_eq!(output.status.code(), Some(5));
        assert!(output.stdout.is_empty(), "denial must precede execution");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!(
                "requires resource capability '{expected_category}'"
            )),
            "unexpected diagnostic: {stderr}"
        );
        assert!(
            !self.0.join("roundtrip.txt").exists(),
            "denied program must not create a filesystem artifact"
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn explicit_fs_and_os_grants_enable_filesystem_subprocess_roundtrip() {
    let fixture = Fixture::new();
    let output = fixture.run(Some("fs,os"));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        "false\nfirst-second\nfirst-second\ntrue"
    );
    assert_eq!(
        std::fs::read(fixture.0.join("roundtrip.txt")).unwrap(),
        b"first-second"
    );
}

#[test]
fn fs_grant_does_not_authorize_process_effect_or_partial_execution() {
    Fixture::new().assert_denied(Some("fs"), "os");
}

#[test]
fn os_grant_does_not_authorize_filesystem_effect() {
    Fixture::new().assert_denied(Some("os"), "fs");
}

#[test]
fn no_resource_grants_reject_before_execution() {
    let fixture = Fixture::new();
    let output = fixture.run(None);
    assert_eq!(output.status.code(), Some(5));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The first diagnostic can be either capability; neither is granted.
    assert!(
        stderr.contains("requires resource capability 'fs'")
            || stderr.contains("requires resource capability 'os'"),
        "{stderr}"
    );
    assert!(!fixture.0.join("roundtrip.txt").exists());
}
