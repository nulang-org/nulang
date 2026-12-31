//! Regressions for guarantees the type system and durable runtime advertise.
//!
//! Each program runs through the real `nulang` binary in its own directory, so
//! durable state cannot leak between tests. Tests marked `#[ignore]` assert the
//! intended behaviour of a gap whose fix changes published semantics and needs
//! an RFC decision; run them with `cargo test --test soundness_regressions --
//! --ignored`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

struct Sandbox(PathBuf);

struct Outcome {
    ok: bool,
    stdout: Vec<String>,
    stderr: String,
}

impl Sandbox {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nulang_soundness_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create sandbox");
        Sandbox(dir)
    }

    /// Run `source` as a fresh process. Repeated calls share the durable store.
    fn run(&self, source: &str) -> Outcome {
        let file = self.0.join("main.nula");
        std::fs::write(&file, source).expect("write program");
        let out = Command::new(env!("CARGO_BIN_EXE_nulang"))
            .arg(&file)
            .current_dir(&self.0)
            .env_remove("NULANG_STORE_PATH")
            .env(
                "NULANG_STDLIB",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("src/stdlib"),
            )
            .output()
            .expect("run nulang");
        Outcome {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::to_owned)
                .collect(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(source: &str) -> Outcome {
    Sandbox::new().run(source)
}

#[track_caller]
fn assert_prints(out: &Outcome, expected: &[&str]) {
    assert!(out.ok, "program failed: {}", out.stderr);
    assert_eq!(out.stdout, expected, "stderr: {}", out.stderr);
}

#[track_caller]
fn assert_rejected(out: &Outcome, needle: &str) {
    assert!(!out.ok, "program was accepted; stdout: {:?}", out.stdout);
    assert!(
        out.stderr.contains(needle),
        "expected {needle:?} in: {}",
        out.stderr
    );
}

// --- 1. Durable identity ---------------------------------------------------

const DURABLE_ACCOUNT: &str = r#"
entity Acc {
    state durable balance: Int = 0
    behavior deposit(n: Int) { self.balance = self.balance + n }
    behavior get() { self.balance }
}
"#;

#[test]
fn stable_names_do_not_share_durable_state() {
    let sb = Sandbox::new();
    let alice = format!(
        "{DURABLE_ACCOUNT}let a = spawn Acc {{}} as \"alice\"\nsend a deposit(50)\nperform IO.print(ask a get())"
    );
    let bob = format!(
        "{DURABLE_ACCOUNT}let b = spawn Acc {{}} as \"bob\"\nperform IO.print(ask b get())"
    );
    assert_prints(&sb.run(&alice), &["50"]);
    assert_prints(&sb.run(&bob), &["0"]);
}

#[test]
fn stable_name_finds_its_state_regardless_of_spawn_order() {
    let sb = Sandbox::new();
    let first = format!(
        "{DURABLE_ACCOUNT}let a = spawn Acc {{}} as \"alice\"\nsend a deposit(50)\nperform IO.print(ask a get())"
    );
    let reordered = format!(
        "{DURABLE_ACCOUNT}let b = spawn Acc {{}} as \"bob\"\nlet a = spawn Acc {{}} as \"alice\"\nperform IO.print(ask b get())\nperform IO.print(ask a get())"
    );
    assert_prints(&sb.run(&first), &["50"]);
    assert_prints(&sb.run(&reordered), &["0", "50"]);
}

#[test]
fn respawning_a_live_stable_name_returns_the_same_entity() {
    let src = format!(
        "{DURABLE_ACCOUNT}let a = spawn Acc {{}} as \"alice\"\nsend a deposit(50)\nlet again = spawn Acc {{}} as \"alice\"\nperform IO.print(ask again get())"
    );
    assert_prints(&run(&src), &["50"]);
}

// --- 2. Event sourcing -----------------------------------------------------

const EVENT_SOURCED: &str = r#"
entity Acc {
    state balance: Int = 0
    state other: Int = 7
    events
        | Deposited(n: Int)
    apply
        | Deposited(n) => self.balance = self.balance + n
    behavior deposit(n: Int) { emit Deposited(n) }
    behavior get() { self.balance }
    behavior get_other() { self.other }
}
let a = spawn Acc {} as "acct"
"#;

#[test]
fn emit_changes_state_only_through_apply() {
    let src = format!(
        "{EVENT_SOURCED}send a deposit(100)\nperform IO.print(ask a get())\nperform IO.print(ask a get_other())"
    );
    assert_prints(&run(&src), &["100", "7"]);
}

#[test]
fn event_sourced_state_recovers_exactly() {
    let sb = Sandbox::new();
    let src = format!("{EVENT_SOURCED}send a deposit(100)\nperform IO.print(ask a get())");
    assert_prints(&sb.run(&src), &["100"]);
    assert_prints(&sb.run(&src), &["200"]);
}

#[test]
#[ignore = "needs RFC: event-sourced fields written without `emit` are lost on restart"]
fn event_sourced_write_without_emit_is_not_silently_lost() {
    let sb = Sandbox::new();
    let src = r#"
entity Acc {
    state balance: Int = 0
    behavior deposit(n: Int) { self.balance = self.balance + n }
    behavior get() { self.balance }
}
let a = spawn Acc {} as "acct"
send a deposit(50)
perform IO.print(ask a get())
"#;
    // Either reject the program or keep the deposit; never drop it quietly.
    let first = sb.run(src);
    if first.ok {
        assert_prints(&first, &["50"]);
        assert_prints(&sb.run(src), &["100"]);
    }
}

// --- 3. Effects ------------------------------------------------------------

const NOISY: &str = r#"
fn call(f: () -> Int) -> Int { f() }
fn noisy() -> Int { let x = perform IO.print("side effect") in 7 }
"#;

#[test]
fn pure_function_cannot_launder_effects_through_a_callback() {
    let src = format!("{NOISY}fn pure() -> Int ! {{}} {{ call(noisy) }}\npure()");
    assert_rejected(&run(&src), "IO");
}

#[test]
fn pure_function_cannot_launder_effects_through_an_aliased_callback() {
    let src = format!("{NOISY}fn pure() -> Int ! {{}} {{ let g = noisy in call(g) }}\npure()");
    assert_rejected(&run(&src), "IO");
}

#[test]
fn declared_callback_effects_are_accepted() {
    let src =
        format!("{NOISY}fn loud() -> Int ! {{IO}} {{ call(noisy) }}\nperform IO.print(loud())");
    assert_prints(&run(&src), &["side effect", "7"]);
}

#[test]
fn pure_callbacks_stay_pure() {
    let src = r#"
fn call(f: () -> Int) -> Int { f() }
fn seven() -> Int { 7 }
fn pure() -> Int ! {} { call(seven) }
perform IO.print(pure())
"#;
    assert_prints(&run(src), &["7"]);
}

// --- 4. Integers -----------------------------------------------------------

#[test]
#[ignore = "needs RFC: Int is specified as i64 but stored in 48 bits"]
fn int_is_sixty_four_bits() {
    let src = r#"
let micros: Int = 1798756440000000
perform IO.print(micros)
perform IO.print(3000000000 * 100000)
perform IO.print(9223372036854775807)
"#;
    assert_prints(
        &run(src),
        &["1798756440000000", "300000000000000", "9223372036854775807"],
    );
}

// --- 5. Types --------------------------------------------------------------

#[test]
#[ignore = "RFC 0015 schedules trapping integer division for language 2.0"]
fn integer_division_by_zero_faults() {
    let out = run("fn f(a: Int, b: Int) -> Int { a / b }\nperform IO.print(f(10, 0) + 1)");
    assert!(!out.ok, "produced {:?}", out.stdout);
}

#[test]
#[ignore = "needs RFC: out-of-bounds reads yield nil at type T"]
fn out_of_bounds_index_faults() {
    let out = run("let a: [Int] = [1, 2, 3]\nperform IO.print(a[9] + 1)");
    assert!(!out.ok, "produced {:?}", out.stdout);
}

const CELL: &str = r#"
actor Cell {
    state n: Int = 5
    behavior bump() { self.n = self.n + 1 }
    behavior get() { self.n }
    behavior set(v: Int) { self.n = v }
}
"#;

#[test]
fn unknown_behavior_through_untyped_reference_is_rejected() {
    for op in ["ask", "send"] {
        let src = format!("{CELL}fn poke(r) {{ {op} r nope() }}\nlet c = spawn Cell {{}}\npoke(c)");
        assert_rejected(&run(&src), "nope");
    }
}

#[test]
#[ignore = "needs design: untyped actor references skip argument checking"]
fn untyped_reference_cannot_corrupt_typed_state() {
    let src = format!(
        "{CELL}fn poke(r) {{ send r set(\"oops\") }}\nlet c = spawn Cell {{}}\npoke(c)\nperform IO.print(ask c get())"
    );
    let out = run(&src);
    assert!(
        !out.stdout.iter().any(|l| l == "oops"),
        "an Int field now holds a string"
    );
}

// --- 6. Ownership ----------------------------------------------------------

const SINK: &str = r#"
actor Sink { behavior take(x: &iso [Int]) { 0 } }
let s = spawn Sink {}
let d: &iso [Int] = &iso [1, 2, 3]
"#;

#[test]
fn rebinding_an_iso_moves_it() {
    let src = format!("{SINK}let e = d\nsend s take(d)\nsend s take(e)");
    assert_rejected(&run(&src), "used after being moved");
}

#[test]
fn the_new_owner_of_a_rebound_iso_can_send_it() {
    let src = format!("{SINK}let e = d\nsend s take(e)\nperform IO.print(\"ok\")");
    assert_prints(&run(&src), &["ok"]);
}

#[test]
fn actor_handles_remain_shareable_after_rebinding() {
    let src = format!(
        "{CELL}let c = spawn Cell {{}}\nlet d = c\nsend c bump()\nsend d bump()\nperform IO.print(ask c get())"
    );
    assert_prints(&run(&src), &["7"]);
}

#[test]
#[ignore = "needs signature-aware moves: passing an iso to an `&iso` parameter does not consume it"]
fn passing_an_iso_to_a_function_moves_it() {
    let src =
        format!("{SINK}fn fwd(t, x: &iso [Int]) {{ send t take(x) }}\nfwd(s, d)\nsend s take(d)");
    assert_rejected(&run(&src), "used after being moved");
}

#[test]
#[ignore = "needs field-level ownership: storing an iso in a record does not consume it"]
fn storing_an_iso_in_a_record_moves_it() {
    let src = format!("{SINK}let r = {{ v: d }}\nsend s take(d)\nsend s take(r.v)");
    assert_rejected(&run(&src), "used after being moved");
}
