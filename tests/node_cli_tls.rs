//! `nulang node` must refuse to start when TLS was asked for but cannot be
//! set up. It must never fall back to the unauthenticated plaintext transport.
#![cfg(feature = "tcp")]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Run `nulang node` with `args`, returning its stderr once it exits with an
/// error. A node that starts instead is killed and fails the test.
fn node_startup_error(args: &[&str]) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nulang"))
        .args(["node", "--listen", "127.0.0.1:0"])
        .args(args)
        .stderr(Stdio::piped())
        .spawn()
        .expect("run nulang node");
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().expect("poll node").is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let output = child.wait_with_output().expect("collect node output");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(9), "node must not run: {stderr}");
    stderr
}

#[test]
fn unreadable_tls_files_are_an_error() {
    let missing = "/nonexistent/node.pem";
    let stderr = node_startup_error(&[
        "--tls-cert",
        missing,
        "--tls-key",
        missing,
        "--tls-ca",
        missing,
    ]);
    assert!(stderr.contains("cannot read TLS file"), "{stderr}");
}

#[test]
fn incomplete_tls_options_are_an_error() {
    let stderr = node_startup_error(&["--tls-cert", "/nonexistent/node.pem"]);
    assert!(stderr.contains("--tls-key"), "{stderr}");
}
