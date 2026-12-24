//! Early exits (`return`, and `?`, which desugars to `return`) must satisfy the
//! enclosing function's result type. Without this check a failed computation
//! leaves an `Int` function as an `Error` value and is silently misread.

use nulang::lexer::Lexer;
use nulang::parser::Parser;
use nulang::typechecker::TypeChecker;

const PRELUDE: &str = r#"
type Result[T, E] = Ok(T) | Error(E)
fn half(n: Int) -> Int ! String = if n % 2 == 0 then Ok(n / 2) else Error("odd")
"#;

fn check(body: &str) -> Result<(), String> {
    let source = format!("{PRELUDE}\n{body}\n");
    let tokens = Lexer::new(&source).lex().map_err(|e| format!("lex: {e}"))?;
    let ast = Parser::new(tokens)
        .parse_module()
        .map_err(|e| format!("parse: {e}"))?;
    TypeChecker::new()
        .check_module(&ast)
        .map(|_| ())
        .map_err(|e| format!("type: {e}"))
}

fn assert_rejected(body: &str) {
    match check(body) {
        Err(e) => assert!(e.starts_with("type:"), "wrong failure stage: {e}"),
        Ok(()) => panic!("accepted an ill-typed early exit:\n{body}"),
    }
}

fn assert_accepted(body: &str) {
    if let Err(e) = check(body) {
        panic!("rejected a well-typed program: {e}\n{body}");
    }
}

#[test]
fn return_must_match_declared_type() {
    assert_rejected(r#"fn f(n: Int) -> Int = { if n > 0 then { return "nope" } else { n }; n }"#);
}

#[test]
fn bare_return_must_match_declared_type() {
    assert_rejected("fn f(n: Int) -> Int = { if n > 0 then { return } else { n }; n }");
}

#[test]
fn try_operator_requires_result_returning_function() {
    assert_rejected("fn plain(n: Int) -> Int = { let h = half(n)?; h + 1 }");
}

#[test]
fn return_must_match_inferred_type() {
    assert_rejected(r#"fn f(n: Int) = { if n > 0 then { return "nope" } else { n }; n }"#);
}

#[test]
fn returns_must_agree_with_each_other() {
    assert_rejected(r#"fn f(n: Int) = { if n > 0 then { return 1 } else { n }; return "two" }"#);
}

#[test]
fn lambda_return_is_checked_against_the_lambda() {
    assert_rejected(
        r#"fn f() -> Int = { let g = fn(n: Int) { if n > 0 then { return "s" } else { n }; n }; g(1) }"#,
    );
}

#[test]
fn well_typed_early_return_is_accepted() {
    assert_accepted("fn f(n: Int) -> Int = { if n > 0 then { return 1 } else { n }; n }");
}

#[test]
fn well_typed_try_operator_is_accepted() {
    assert_accepted("fn q(n: Int) -> Int ! String = { let h = half(n)?; half(h) }");
}

#[test]
fn always_returning_function_takes_the_returned_type() {
    assert_accepted("fn f(n: Int) -> Int = { return n }\nfn g() -> Int = f(1) + 1");
    assert_rejected("fn f(n: Int) = { return n }\nfn g() -> String = f(1)");
}

#[test]
fn lambda_return_does_not_constrain_the_enclosing_function() {
    assert_accepted(
        r#"fn f() -> Int = { let g = fn(n: Int) { if n > 0 then { return "s" } else { "t" }; "u" }; g(1); 2 }"#,
    );
}

#[test]
fn top_level_try_still_surfaces_the_error_as_program_result() {
    assert_accepted("half(4)?");
}

#[test]
fn actor_behavior_returns_must_agree_with_its_result() {
    assert_rejected(
        r#"actor A { behavior f(n: Int) { if n > 0 then { return "s" } else { n }; n } }"#,
    );
}

#[test]
fn early_return_cannot_skip_a_postcondition() {
    assert_rejected(
        "fn f(x: Int) -> Int\n    ensures result > 0\n{\n    if x > 0 then { return 0 - 1 } else { x };\n    1\n}",
    );
}

#[test]
fn try_operator_cannot_skip_a_postcondition() {
    assert_rejected(
        "fn f(n: Int) -> Int ! String\n    ensures n > 0\n{\n    let h = half(n)?;\n    Ok(h)\n}",
    );
}

#[test]
fn postcondition_without_early_exit_is_still_accepted() {
    assert_accepted("fn f(x: Int) -> Int\n    ensures result > x\n{\n    x + 1\n}");
}

#[test]
fn unit_annotation_matches_unit_value() {
    assert_accepted(
        "fn check(x: Int) -> Result[Int, ()] = if x < 0 then Error(()) else Ok(x)\ncheck(1)",
    );
    assert_accepted(
        "fn check(x: Int) -> Result[Int, ()] = { if x < 0 then { return Error(()) } else { x }; Ok(x) }",
    );
}

/// Pinned by conformance `generics_04`: a function that never produces a value
/// normally does not constrain its bare type parameter.
#[test]
fn exit_only_generic_function_does_not_constrain_its_type_parameter() {
    assert_accepted(r#"fn absurd[T]() -> T { return "boom" }"#);
}

#[test]
fn generic_function_with_a_normal_result_checks_early_exits() {
    assert_rejected(r#"fn f[T](x: T, c: Bool) -> T { if c then { return "s" } else { c }; x }"#);
    assert_accepted("fn f[T](x: T, c: Bool) -> T { if c then { return x } else { c }; x }");
}
