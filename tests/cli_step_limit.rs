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

/// `nulang -v` with no program, on a terminal, opens the interactive REPL.
/// That REPL keeps the 10M-step safety net, like plain `nulang` and
/// `--repl`; only program runs drop it. Needs a real terminal, so this runs
/// the REPL under util-linux `script` and is skipped where that is missing.
#[cfg(target_os = "linux")]
#[test]
fn repl_opened_with_options_keeps_the_step_cap() {
    use std::io::{Read, Write};
    use std::process::Stdio;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    let has_script = Command::new("script")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !has_script {
        eprintln!("skipping: util-linux `script` is not installed");
        return;
    }

    // An array in the loop body keeps the loop in the interpreter, which
    // counts steps (see write_program for why a plain loop would not do).
    let spin = "fn spin(n: Int) -> Int { var i = 0; \
                while true { let a = [i, 1]; i = a[0] + a[1] }; i }";
    let cmd = format!("{} -v", nulang_exe().display());
    let mut child = Command::new("script")
        .args(["-qec", &cmd, "/dev/null"])
        .env_remove("NULANG_STEP_LIMIT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start script");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut out = child.stdout.take().expect("stdout");
    let seen = Arc::new(Mutex::new(String::new()));
    let sink = Arc::clone(&seen);
    let reader = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = out.read(&mut buf) {
            if n == 0 {
                break;
            }
            sink.lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    });

    std::thread::sleep(Duration::from_secs(1));
    writeln!(stdin, "{spin}").expect("send fn");
    std::thread::sleep(Duration::from_millis(500));
    writeln!(stdin, "spin(1)").expect("send call");

    // Without the cap `spin(1)` never returns; allow plenty of time for a
    // slow debug build to run 10M steps.
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut capped = false;
    while Instant::now() < deadline {
        if seen.lock().unwrap().contains("Step limit exceeded") {
            capped = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = writeln!(stdin, ":quit");
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    let text = seen.lock().unwrap().clone();
    assert!(
        capped,
        "REPL opened with -v ran a runaway loop with no step cap; output:\n{text}"
    );
}
