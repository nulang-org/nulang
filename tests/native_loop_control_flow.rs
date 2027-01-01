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
//! The LangBench ports in that folder (sieve, nbody, matmul, fft,
//! raytrace, sha256, blake3, binary_trees) run here at reduced sizes; at full size
//! each prints the exact `RESULT=` line in hbench's
//! `benchmarks/expected.json`.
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

#[test]
fn langbench_fft_port_runs_natively() {
    let src = shrink(
        include_str!("fixtures/langbench/fft.nula"),
        "run_fft(262144, 12)",
        "run_fft(256, 2)",
    );
    assert_parity(&src);
}

#[test]
fn langbench_raytrace_port_runs_natively() {
    // Records (vectors, hit records) and an array of sphere records.
    let src = shrink(
        include_str!("fixtures/langbench/raytrace.nula"),
        "run_raytrace(512, 512)",
        "run_raytrace(16, 12)",
    );
    assert_parity(&src);
}

#[test]
fn langbench_sha256_port_runs_natively() {
    // 3 x 1000 bytes exercises the partial-block buffering path too.
    // Python: hashlib.sha256(chunk * 3) starts 54bebf60.
    let src = shrink(
        include_str!("fixtures/langbench/sha256.nula"),
        "run_sha256(1048576, 128)",
        "run_sha256(1000, 3)",
    );
    assert_parity_int(&src, 0x54be_bf60);
}

#[test]
fn langbench_blake3_port_runs_natively() {
    // 8 KiB = 8 chunks, so the chaining-value stack merges down to a root.
    // gcc -O2 of bench.c shrunk the same way prints a digest starting
    // 13133f9b, whose first little-endian word is 0x9b3f1313.
    let src = shrink(
        include_str!("fixtures/langbench/blake3.nula"),
        "run_blake3(1048576, 128)",
        "run_blake3(8192, 1)",
    );
    assert_parity_int(&src, 0x9b3f_1313);
}

#[test]
fn langbench_binary_trees_port_runs_natively() {
    // Recursive variant built from the function's own recursive calls.
    // Depths 4 and 6: 64 trees of 31 nodes plus 16 trees of 127 nodes.
    let src = shrink(
        include_str!("fixtures/langbench/binary_trees.nula"),
        "run_trees(4, 16)",
        "run_trees(4, 6)",
    );
    assert_parity_int(&src, 64 * 31 + 16 * 127);
}

// ---------------------------------------------------------------------------
// Inline fast paths for values of unknown type (array elements). Each case
// mixes in values the fast path must hand to the runtime helper.
// ---------------------------------------------------------------------------

#[test]
fn int_array_arithmetic_wraps_like_bytecode() {
    // Int elements take the inline int path, including 48-bit wraparound.
    let src = r#"
fn main() -> Int {
    let xs = [3, 7, 140737488355327]
    let a = xs[0] * xs[1]
    let c = xs[2] + xs[0]
    let e = xs[2] * xs[2]
    let f = xs[0] - xs[2]
    a + c + e + f
}
"#;
    assert_parity(src);
}

#[test]
fn float_array_overflow_and_nan_match_bytecode() {
    // A finite product can overflow to infinity inline; infinity operands
    // then take the helper, which produces the canonical NaN.
    let src = r#"
fn main() -> Int {
    let xs = [1.0e308, 10.0, 0.0]
    xs[2] = xs[0] * xs[1]
    let d = xs[2] - xs[2]
    let big = xs[2] > 1.0e308
    let nan = d == d
    if big then { if nan then 2 else 1 } else 0
}
"#;
    assert_parity(src);
}

#[test]
fn array_store_fast_path_keeps_pointer_elements_refcounted() {
    // Storing nested arrays (heap pointers) and overwriting them must go
    // through the refcounting helper.
    let src = r#"
fn main() -> Int {
    let inner = [1, 2, 3]
    let xs = [[0], [0], [0]]
    xs[0] = inner
    xs[1] = [7, 8]
    let got = xs[0]
    let first = got[2]
    xs[0] = [9]
    let back = xs[1]
    let now = xs[0]
    first * 100 + back[1] + now[0]
}
"#;
    assert_parity_int(src, 317);
}

#[test]
fn out_of_bounds_array_access_falls_back_to_helper() {
    let src = r#"
fn main() -> Int {
    let xs = [1.5, 2.5]
    xs[5] = 3.0
    let v = xs[7]
    if v == nil then 1 else 0
}
"#;
    assert_parity(src);
}

// Array locals with a single definition get their header read once, where
// they are defined; these cover the places that definition can sit.

#[test]
fn array_param_accessed_in_branching_loop_matches_bytecode() {
    let src = r#"
fn fill(xs: [Int], n: Int) -> Int {
    var i = 0
    var acc = 0
    while i < n {
        if i < 4 then { xs[i] = i * 3 } else { acc = acc + 1 }
        acc = acc + xs[i % 4]
        i = i + 1
    }
    let over = xs[10]
    if over == nil then acc else 0 - 1
}
fn main() -> Int {
    fill([0, 0, 0, 0], 9)
}
"#;
    assert_parity(src);
}

#[test]
fn array_defined_inside_loop_body_is_reread_each_iteration() {
    let src = r#"
fn main() -> Int {
    let m = [[1, 2, 3], [4, 5], [6]]
    var i = 0
    var total = 0
    while i < 3 {
        let row = m[i]
        var j = 0
        while j < 3 {
            let v = row[j]
            if v == nil then { total = total + 100 } else {
                row[j] = v + 1
                total = total + row[j]
            }
            j = j + 1
        }
        i = i + 1
    }
    total
}
"#;
    assert_parity(src);
}

#[test]
fn array_defined_in_one_branch_is_not_used_from_the_other() {
    let src = r#"
fn pick(flag: Int) -> Int {
    var out = 0
    if flag > 0 then {
        let a = [10, 20, 30]
        out = a[1] + a[2]
    } else {
        let b = [7, 8]
        out = b[0] + b[1]
    }
    out
}
fn main() -> Int {
    pick(1) * 1000 + pick(0)
}
"#;
    assert_parity_int(src, 50015);
}

#[test]
fn float_hinted_arithmetic_keeps_nil_and_int_semantics() {
    let src = r#"
fn main() -> Int {
    let xs = [1.5, 2.25, 4.0]
    let a = xs[0] + xs[1]
    let b = xs[2] * xs[1] - xs[0]
    let missing = xs[9]
    let c = missing + 1.0
    let d = a + b + c
    if d > 0.0 then 1 else 0
}
"#;
    assert_parity(src);
}
