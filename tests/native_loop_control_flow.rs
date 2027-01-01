//! Native (AOT) backend regressions for loops whose body branches, and for
//! builtin `perform` inside all-Int functions.
//!
//! Before the fix, `--backend native` failed CLIF verification on any
//! `while` loop whose body contained an `if/else` that assigned a loop
//! variable, which covered all three LangBench ports in
//! `tests/fixtures/langbench/`. Separately, an all-Int function was compiled
//! unboxed and passed raw integers to builtin effects, so
//! `perform Int.to_string(3)` produced "0", and arithmetic on array
//! elements was typed Int, so float products were added as integers.
//!
//! Every case runs on the bytecode VM and on the native backend and requires
//! the exact same tagged result.

#![cfg(feature = "native-codegen")]

use nulang::aot::AotModule;
use nulang::hir_lower;
use nulang::lexer::Lexer;
use nulang::mir;
use nulang::mir_codegen;
use nulang::mir_lower;
use nulang::parser::Parser;
use nulang::typechecker::TypeChecker;
use nulang::types::NuError;
use nulang::vm::{Value, VM};

fn lower(source: &str) -> Result<mir::Module, NuError> {
    let mut lexer = Lexer::new(source);
    let tokens = lexer.lex()?;
    let mut parser = Parser::new(tokens);
    let ast = parser.parse_module()?;
    let mut type_checker = TypeChecker::new();
    type_checker.check_module(&ast)?;
    let hir = hir_lower::lower_module(&ast, &type_checker.inferred_decl_types);
    mir_lower::lower_module(&hir)
}

fn run_bytecode(source: &str) -> Value {
    let mut mir = lower(source).expect("lowering should succeed");
    let module =
        mir_codegen::compile_mir(&mut mir, "native-loop-control-flow").expect("bytecode compile");
    let mut vm = VM::new();
    vm.load_module(module);
    vm.run().expect("bytecode should run")
}

fn run_native(source: &str) -> Value {
    let mir = lower(source).expect("lowering should succeed");
    let module = AotModule::compile(&mir).expect("native backend should compile");
    // SAFETY: the raw bits come from this process's own AOT codegen.
    module
        .run()
        .map(|raw| unsafe { Value::from_raw(raw) })
        .expect("native should run")
}

fn assert_parity(source: &str) -> Value {
    let bytecode = run_bytecode(source);
    let native = run_native(source);
    assert_eq!(
        bytecode.as_raw(),
        native.as_raw(),
        "bytecode ({:?}) and native ({:?}) must agree on the exact tagged result",
        bytecode,
        native
    );
    native
}

fn assert_parity_int(source: &str, expected: i64) {
    let v = assert_parity(source);
    assert_eq!(v.as_int(), Some(expected));
}

#[test]
fn if_else_inside_while_assigns_loop_variables() {
    let src = r#"
fn main() -> Int {
    var i = 0
    var evens = 0
    var odds = 0
    while i < 10 {
        let bit = i & 1
        if bit == 0 then { evens = evens + 1 } else { odds = odds + 1 }
        i = i + 1
    }
    evens * 100 + odds
}
"#;
    assert_parity_int(src, 505);
}

#[test]
fn loop_exit_flag_set_in_then_arm_counter_in_else_arm() {
    // Shape of the sieve's outer loop: the flag changes in one arm, the
    // counter in the other, and both reach the header through the join.
    let src = r#"
fn main() -> Int {
    var k = 1
    var go = true
    while go {
        if k * k > 50 then { go = false } else {
            k = k + 1
        }
    }
    k
}
"#;
    assert_parity_int(src, 8);
}

#[test]
fn then_arm_assignment_is_not_seen_by_else_arm() {
    let src = r#"
fn pick(c: Int) -> Int {
    var x = 1
    if c > 0 then { x = 2 } else { x = x + 10 }
    x
}
fn main() -> Int {
    pick(0) * 100 + pick(1)
}
"#;
    assert_parity_int(src, 1102);
}

#[test]
fn nested_loops_with_branches_in_both_levels() {
    let src = r#"
fn main() -> Int {
    var total = 0
    var i = 0
    while i < 6 {
        var j = 0
        while j < 6 {
            if j < i then { total = total + j } else { total = total + 1 }
            j = j + 1
        }
        let odd = i & 1
        if odd == 1 then { total = total * 2 } else { unit }
        i = i + 1
    }
    total
}
"#;
    assert_parity(src);
}

#[test]
fn builtin_perform_in_all_int_function_gets_tagged_args() {
    let src = r#"
fn digits_ok(n: Int) -> Int {
    let s = perform Int.to_string(n)
    if s == "3" then 1 else 0
}
fn main() -> Int {
    digits_ok(3)
}
"#;
    assert_parity_int(src, 1);
}

#[test]
fn float_products_of_array_loads_are_not_added_as_ints() {
    // `binary_type` types `bs[0] * bs[0]` as Int because it cannot see the
    // element type through the load; the native backend then added the
    // float bits with an integer add (n-body energy printed 0).
    let src = r#"
fn en(bs: [Float]) -> Float {
    bs[2] * (bs[0] * bs[0] + bs[1] * bs[1])
}
fn main() -> Int {
    let e = en([1.0, 2.0, 4.0])
    if e == 20.0 then 1 else 0
}
"#;
    assert_parity_int(src, 1);
}

fn shrink(port: &str, from: &str, to: &str) -> String {
    assert!(port.contains(from), "fixture should end with `{}`", from);
    port.replace(from, to)
}

#[test]
fn langbench_sieve_port_runs_natively() {
    let src = shrink(
        include_str!("fixtures/langbench/sieve.nula"),
        "run_sieve(100000000)",
        "run_sieve(10000)",
    );
    // pi(10000) = 1229
    assert_parity_int(&src, 1229);
}

#[test]
fn langbench_nbody_port_runs_natively() {
    let src = shrink(
        include_str!("fixtures/langbench/nbody.nula"),
        "run_nbody(20000000)",
        "run_nbody(1000)",
    );
    assert_parity(&src);
}

#[test]
fn langbench_matmul_port_runs_natively() {
    let src = shrink(
        include_str!("fixtures/langbench/matmul.nula"),
        "run_matmul(512)",
        "run_matmul(24)",
    );
    assert_parity_int(&src, 0);
}
