//! The VM step cap as seen from the `nulang` CLI.
//!
//! Contract under test:
//! - Running a program file has no step cap by default.
//! - `NULANG_STEP_LIMIT=<n>` sets one; `--step-limit <n>` sets one and wins
//!   over the env var; `0` / `none` mean no limit.
//! - A bad `--step-limit` value is a usage error.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn nulang_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_nulang"))
}

fn write_program(tag: &str, n: u32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "nulang_cli_step_limit_{}_{}",
        tag,
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("fib.nula");
    // Recursive calls keep the interpreter busy (a hot `while` loop can be
    // taken over by the JIT, which does not count steps).
    std::fs::write(
        &path,
        format!(
            "fn fib(n: Int) -> Int {{ if n < 2 then n else fib(n - 1) + fib(n - 2) }}\n\
             perform IO.print(\"fib=\" + perform Int.to_string(fib({n})))\n"
        ),
    )
    .expect("write program");
    path
}

fn run(path: &Path, env_limit: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(nulang_exe());
    cmd.args(args).arg(path);
    cmd.env_remove("NULANG_STEP_LIMIT");
    if let Some(v) = env_limit {
        cmd.env("NULANG_STEP_LIMIT", v);
    }
    cmd.output().expect("run nulang")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn hit_limit(o: &Output) -> bool {
    let all = format!("{}{}", stdout(o), String::from_utf8_lossy(&o.stderr));
    !o.status.success() && all.contains("Step limit exceeded")
}

#[test]
fn script_runs_past_ten_million_steps_by_default() {
    // fib(31) makes about 2.7 million calls, well over 10M VM steps.
    let p = write_program("default", 31);
    let o = run(&p, None, &[]);
    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(stdout(&o).contains("fib=1346269"), "stdout: {}", stdout(&o));
}

#[test]
fn env_var_still_sets_a_cap() {
    let p = write_program("env", 20);
    assert!(hit_limit(&run(&p, Some("10000"), &[])));
    assert!(run(&p, Some("0"), &[]).status.success());
    assert!(run(&p, Some("none"), &[]).status.success());
}

#[test]
fn flag_sets_a_cap_and_wins_over_env() {
    let p = write_program("flag", 20);
    assert!(hit_limit(&run(&p, None, &["--step-limit", "10000"])));
    assert!(hit_limit(&run(
        &p,
        Some("none"),
        &["--step-limit", "10_000"]
    )));
    let o = run(&p, Some("10000"), &["--step-limit", "none"]);
    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(stdout(&o).contains("fib=6765"));
}

#[test]
fn bad_flag_value_is_a_usage_error() {
    let p = write_program("bad", 5);
    let o = run(&p, None, &["--step-limit", "lots"]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("--step-limit"));
}
