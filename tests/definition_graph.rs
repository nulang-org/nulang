//! Definition-level dependency tracking: which definitions could behave
//! differently after an edit.

use nulang::definition_graph::DefinitionGraph;

fn graph(source: &str) -> DefinitionGraph {
    DefinitionGraph::from_source(source).expect("source must build a graph")
}

fn affected(before: &str, after: &str) -> Vec<String> {
    graph(before)
        .affected_definitions(&graph(after))
        .into_iter()
        .collect()
}

const BASE: &str = "
fn leaf(n: Int) -> Int = n + 1
fn mid(n: Int) -> Int = leaf(n) * 2
fn top(n: Int) -> Int = mid(n)
fn lonely(n: Int) -> Int = n - 3
";

#[test]
fn formatting_and_comments_change_nothing() {
    let reformatted = "
// a comment


fn leaf(n: Int) -> Int = n + 1   // trailing
fn mid(n: Int) -> Int = leaf( n ) * 2

fn top(n: Int) -> Int = mid(n)
fn lonely(n: Int) -> Int = n - 3
";
    assert!(affected(BASE, reformatted).is_empty());
}

#[test]
fn a_leaf_change_reaches_every_caller_and_nothing_else() {
    let after = BASE.replace("n + 1", "n + 2");
    assert_eq!(affected(BASE, &after), ["leaf", "mid", "top"]);
}

#[test]
fn adding_an_unrelated_definition_with_a_lambda_does_not_disturb_others() {
    let after = format!("fn extra(n: Int) -> Int = {{ let f = fn(x) x + 1; f(n) }}\n{BASE}");
    assert_eq!(affected(BASE, &after), ["extra"]);
}

#[test]
fn removing_a_definition_affects_its_former_callers() {
    let after = BASE.replace("fn leaf(n: Int) -> Int = n + 1\n", "");
    assert_eq!(affected(BASE, &after), ["leaf", "mid", "top"]);
}

#[test]
fn mutual_recursion_terminates_and_propagates() {
    let before = "
fn even(n: Int) -> Bool = if n == 0 then true else odd(n - 1)
fn odd(n: Int) -> Bool = if n == 0 then false else even(n - 1)
fn use_even(n: Int) -> Bool = even(n)
";
    let after = before.replace("then false", "then true");
    assert_eq!(affected(before, &after), ["even", "odd", "use_even"]);
}

#[test]
fn a_function_passed_as_a_value_is_a_dependency() {
    let before = "
fn double(n: Int) -> Int = n * 2
fn apply(f, n: Int) -> Int = f(n)
fn run() -> Int = apply(double, 4)
";
    let after = before.replace("n * 2", "n * 3");
    assert_eq!(affected(before, &after), ["double", "run"]);
}

#[test]
fn closure_and_interpolation_references_are_dependencies() {
    let before = r#"
fn helper(n: Int) -> Int = n
fn closes() -> Int = { let f = fn(x) helper(x); f(1) }
fn prints() -> String = f"value {helper(2)}"
"#;
    let after = before.replace("-> Int = n\n", "-> Int = n + 0\n");
    assert_eq!(affected(before, &after), ["closes", "helper", "prints"]);
}

#[test]
fn a_behavior_change_affects_spawners_and_senders() {
    let before = "
actor Counter {
  state count: Int = 0
  behavior bump(n: Int) { self.count = self.count + n }
}
fn starts() = spawn Counter { count = 0 }
fn pokes(c) = send c bump(1)
fn unrelated() -> Int = 1
";
    let after = before.replace("self.count + n", "self.count - n");
    assert_eq!(affected(before, &after), ["Counter", "pokes", "starts"]);
}

#[test]
fn top_level_bindings_types_and_imports_affect_everything() {
    let with_let = "let limit = 10\nfn a() -> Int = 1\nfn b() -> Int = 2\n";
    let changed_let = with_let.replace("10", "11");
    assert_eq!(affected(with_let, &changed_let), ["a", "b"]);

    let with_type = "type Color = Red | Green\nfn a() -> Int = 1\n";
    let changed_type = with_type.replace("Green", "Blue");
    assert_eq!(affected(with_type, &changed_type), ["a"]);
}

#[test]
fn unseen_code_means_nothing_can_be_skipped() {
    // An imported file or a native library can change without the source doing so.
    let imports = "import helpers\nfn a() -> Int = 1\n";
    assert_eq!(affected(imports, imports), ["a"]);
}

#[test]
fn script_expressions_depend_on_what_they_call() {
    let before = "fn a() -> Int = 1\na()\n";
    let after = before.replace("= 1", "= 2");
    assert_eq!(affected(before, &after), ["__main", "a"]);
}

#[test]
fn dependencies_are_listed() {
    let g = graph(BASE);
    assert_eq!(
        g.dependencies("mid").into_iter().collect::<Vec<_>>(),
        ["leaf"]
    );
}

#[test]
fn invalid_source_is_an_error_not_an_empty_graph() {
    assert!(DefinitionGraph::from_source("fn (").is_err());
}

#[test]
fn code_outside_definitions_that_calls_a_changed_function_affects_everything() {
    // A binding, impl method or handler is not a node, and can be reached
    // without being named, so what it calls cannot be tracked.
    let before = "fn f() -> Int = 1\nlet cached = f()\nfn g() -> Int = 2\n";
    let after = before.replace("= 1", "= 3");
    assert_eq!(affected(before, &after), ["f", "g"]);
}
