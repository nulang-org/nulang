//! Regressions for guarantees the type system and durable runtime advertise.
//!
//! Each program runs through the real `nulang` binary in its own directory, so
//! durable state cannot leak between tests.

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
        self.run_with(&[], source)
    }

    fn run_with(&self, args: &[&str], source: &str) -> Outcome {
        let file = self.0.join("main.nula");
        std::fs::write(&file, source).expect("write program");
        let out = Command::new(env!("CARGO_BIN_EXE_nulang"))
            .args(args)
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
fn event_sourced_write_outside_apply_is_rejected() {
    for state in ["state balance", "state event_sourced balance"] {
        let src = format!(
            "entity Acc {{\n{state}: Int = 0\nbehavior deposit(n: Int) {{ self.balance = self.balance + n }}\n}}\n1"
        );
        assert_rejected(&run(&src), "event-sourced field 'balance'");
    }
}

#[test]
fn durable_and_local_state_can_still_be_assigned() {
    let src = r#"
entity Acc {
    state durable balance: Int = 0
    state local calls: Int = 0
    behavior deposit(n: Int) { self.balance = self.balance + n; self.calls = self.calls + 1; self.calls }
}
let a = spawn Acc {} as "acct"
perform IO.print(ask a deposit(5))
"#;
    assert_prints(&run(src), &["1"]);
}

#[test]
fn unnamed_durable_spawn_warns_and_can_be_denied() {
    let unnamed = format!("{DURABLE_ACCOUNT}let a = spawn Acc {{}}\n1");
    let out = run(&unnamed);
    assert!(out.ok && out.stderr.contains("W0201"), "{}", out.stderr);
    assert!(!Sandbox::new().run_with(&["--deny-warnings"], &unnamed).ok);

    let named = format!("{DURABLE_ACCOUNT}let a = spawn Acc {{}} as \"alice\"\n1");
    assert!(!run(&named).stderr.contains("W0201"));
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

#[track_caller]
fn assert_wide_int_rejected(source: &str) {
    let out = run(source);
    assert!(!out.ok, "program was accepted; stdout: {:?}", out.stdout);
    assert!(out.stdout.is_empty(), "printed: {:?}", out.stdout);
    assert!(out.stderr.contains("140737488355327"), "{}", out.stderr);
}

// The spec says `Int` is i64, but values are stored in 48 bits. Until that
// changes, a value that does not fit must be rejected rather than truncated.
#[test]
fn ints_wider_than_48_bits_are_rejected() {
    for src in [
        "perform IO.print(1798756440000000)",
        "perform IO.print(9223372036854775807)",
        "perform IO.print(3000000000 * 100000)",
    ] {
        assert_wide_int_rejected(src);
    }
}

// --- 5. Types --------------------------------------------------------------

#[test]
fn integer_operations_without_a_result_fault() {
    for (expr, message) in [
        ("f(10, 0)", "division by zero"),
        ("10 / 0", "division by zero"),
        ("10 % 0", "division by zero"),
        ("140737488355327 + 1", "integer overflow"),
        ("0 - 140737488355327 - 2", "integer overflow"),
        ("3000000000 * 100000", "integer overflow"),
        ("2 ** 47", "integer overflow"),
        ("2 ** (0 - 1)", "negative exponent"),
        ("[1, 2, 3][9]", "index out of bounds"),
        ("[1, 2, 3][0 - 1]", "index out of bounds"),
    ] {
        let out = run(&format!(
            "fn f(a: Int, b: Int) -> Int {{ a / b }}\nperform IO.print({expr})"
        ));
        assert_rejected(&out, message);
        assert!(out.stdout.is_empty(), "{expr} printed {:?}", out.stdout);
    }
}

#[test]
fn unexecuted_faults_do_not_affect_the_program() {
    let src = "perform IO.print(if false then 1 / 0 else 7)";
    assert_prints(&run(src), &["7"]);
}

#[test]
fn array_store_out_of_bounds_faults() {
    let src = "let a: [Int] = [1, 2, 3]\na[9] = 4\nperform IO.print(\"unreachable\")";
    let out = run(src);
    assert_rejected(&out, "index out of bounds");
    assert!(out.stdout.is_empty());
}

/// The fault must be raised inside JIT-compiled code, at the iteration where it
/// happens, and stop the program there.
#[test]
fn hot_loops_fault_like_cold_code() {
    let cases = [
        // (loop body, message, last value stored before the fault)
        ("x = 100000 / (50000 - i)", "division by zero"),
        ("x = 100000 % (50000 - i)", "division by zero"),
        ("x = x + 10000000000", "integer overflow"),
        ("x = x - 10000000000", "integer overflow"),
        ("x = (i + 1) * 5000000000", "integer overflow"),
        ("x = a[if i < 50000 then 1 else 5]", "index out of bounds"),
        ("a[if i < 50000 then 1 else 5] = i", "index out of bounds"),
    ];
    for (body, message) in cases {
        let src = format!(
            "fn go(a: [Int]) -> Int {{\nvar x = 0\nvar i = 0\nwhile i < 100000 {{\n{body}\ni = i + 1\n}}\nx\n}}\nperform IO.print(\"start\")\nperform IO.print(go([1, 2, 3]))"
        );
        let out = run(&src);
        assert_rejected(&out, message);
        assert_eq!(out.stdout, ["start"], "{body}");
    }
}

#[test]
fn hot_loops_compute_the_same_values() {
    let src = r#"
fn go(a: [Int]) -> Int {
    var x = 0
    var i = 0
    while i < 100000 {
        x = (x + i * 3 - i / 7 + i % 11 + a[i % 3]) % 1000003
        i = i + 1
    }
    x
}
perform IO.print(go([1, 2, 3]))
"#;
    let mut x: i64 = 0;
    for i in 0..100_000i64 {
        x = (x + i * 3 - i / 7 + i % 11 + [1, 2, 3][(i % 3) as usize]) % 1_000_003;
    }
    assert_prints(&run(src), &[&x.to_string()]);
}

/// Arithmetic on untyped parameters may mean string or float arithmetic; the JIT
/// used to assume the results were ints once the loop became hot.
#[test]
fn hot_untyped_arithmetic_keeps_its_runtime_type() {
    for (body, args, expected) in [
        ("let t = a + b\nr = t + t", r#""ab", "c""#, "abcabc"),
        ("let t = a * b\nr = t - t * t", "0.5, 3.0", "-0.75"),
        ("let t = a * b\nr = t - t * t", "2, 3", "-30"),
    ] {
        let src = format!(
            "fn go(a, b) {{\nvar i = 0\nvar r = a\nwhile i < 60000 {{\n{body}\ni = i + 1\n}}\nr\n}}\nperform IO.print(go({args}))"
        );
        assert_prints(&run(&src), &[expected]);
    }
}

#[test]
fn unrepresentable_literals_and_conversions_are_not_truncated() {
    assert_rejected(
        &run("perform IO.print(9223372036854775807)"),
        "outside the supported Int range",
    );
    let src = r#"
perform IO.print(perform String.to_int("9223372036854775807"))
perform IO.print(perform Float.to_int(1.0e18))
"#;
    assert_prints(&run(src), &["0", "140737488355327"]);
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
fn untyped_reference_cannot_corrupt_typed_state() {
    let src = format!(
        "{CELL}fn poke(r) {{ send r set(\"oops\") }}\nlet c = spawn Cell {{}}\npoke(c)\nperform IO.print(ask c get())"
    );
    let out = run(&src);
    assert_rejected(&out, "Type mismatch");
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
fn passing_an_iso_to_a_function_moves_it() {
    let src =
        format!("{SINK}fn fwd(t, x: &iso [Int]) {{ send t take(x) }}\nfwd(s, d)\nsend s take(d)");
    assert_rejected(&run(&src), "used after being moved");
}

#[test]
fn storing_an_iso_in_a_record_moves_it() {
    let src = format!("{SINK}let r = {{ v: d }}\nsend s take(d)\nsend s take(r.v)");
    assert_rejected(&run(&src), "used after being moved");
}

#[test]
fn iso_moves_into_every_new_owner() {
    for (setup, second_use) in [
        ("let r = (d, 1)", "send s take(d)"),
        ("let r = [d]", "send s take(d)"),
        ("let r = Some(d)", "send s take(d)"),
        ("let r = { v: d }", "let again = { v: d }"),
        ("var r = &iso [0]\nr = d", "send s take(d)"),
    ] {
        let src = format!("{SINK}{setup}\n{second_use}");
        assert_rejected(&run(&src), "used after being moved");
    }
}

#[test]
fn borrowing_an_iso_does_not_move_it() {
    let src = format!(
        "{SINK}fn size(x: &box [Int]) -> Int {{ 3 }}\nlet n = size(d)\nsend s take(d)\nperform IO.print(n)"
    );
    let out = run(&src);
    assert!(
        !out.stderr.contains("used after being moved"),
        "{}",
        out.stderr
    );
}

#[test]
fn scalars_read_out_of_an_iso_can_be_copied() {
    for src in [
        "let r = &iso { n: 1 } in let n = r.n in let copy = n in perform IO.print(n + copy)",
        "let r = &iso { n: 0 } in let n = r.n + 1 in let copy = n in perform IO.print(n + copy)",
    ] {
        assert_prints(&run(src), &["2"]);
    }
}

#[test]
fn native_faults_stop_the_program() {
    let overflow = "fn f(x: Int) -> Int { x + 1 }\nfn main() { let y = f(140737488355327)";
    let divide = "fn f(x: Int) -> Int { x / 0 }\nfn main() { let y = f(1)";
    let store = "fn main() { let y = 1\n let a = [1]\n a[4] = 2";
    let closure =
        "fn call(g: (Int) -> Int) -> Int { g(1) }\nfn main() { let y = call(fn(x: Int) { x / 0 })";
    for body in [overflow, divide, store, closure] {
        let src = format!("{body}\n perform IO.print(7)\n y }}");
        let out = Sandbox::new().run_with(&["--backend", "native"], &src);
        assert!(!out.ok, "must fault: {src}");
        assert!(
            out.stdout.is_empty(),
            "ran on after the fault: {src}\n{:?}",
            out.stdout
        );
    }
}
