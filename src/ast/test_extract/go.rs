//! Go: `TestXxx`/`BenchmarkXxx`/`FuzzXxx` specs, functions that start with `t.Helper()`, table builders (functions
//! of a `_test.go` file returning `[]struct{...}`), and exported functions in helper files (`testkit/`, `harness.go`).

use tree_sitter::Node;

use super::{collapse, find_kind, is_helper_file, Found, Kind};
use crate::parse::text;

const SPEC_PREFIXES: &[&str] = &["Test", "Benchmark", "Fuzz"];

pub(super) fn find<'t>(root: Node<'t>, src: &[u8], path: &str) -> Vec<Found<'t>> {
    find_kind(root, src, path, "function_declaration", classify)
}

fn classify<'t>(node: Node<'t>, src: &[u8], path: &str) -> Option<Found<'t>> {
    let name = text(node.child_by_field_name("name")?, src);
    let body = node.child_by_field_name("body");
    let test_file = path.ends_with("_test.go");
    let kind = if test_file && is_spec_name(name) {
        Kind::Spec
    } else if body.is_some_and(|b| starts_with_helper(b, src)) {
        Kind::Helper
    } else if test_file && returns_struct_slice(node, src) {
        Kind::TableBuilder
    } else if name.starts_with(char::is_uppercase) && is_helper_file(path) {
        Kind::Helper
    } else {
        return None;
    };
    Some(Found::new(node, name, kind, body))
}

/// `TestLogin`, `Test_login`, `BenchmarkX`, `FuzzX`; not `TestMain` and not `Testify`.
fn is_spec_name(name: &str) -> bool {
    name != "TestMain"
        && SPEC_PREFIXES.iter().any(|p| {
            name.strip_prefix(p)
                .is_some_and(|rest| rest.is_empty() || !rest.starts_with(char::is_lowercase))
        })
}

/// Whether the body's first statement is `<t>.Helper()`.
fn starts_with_helper(body: Node, src: &[u8]) -> bool {
    let mut cursor = body.walk();
    let mut first = body.named_children(&mut cursor).next();
    if let Some(list) = first.filter(|n| n.kind() == "statement_list") {
        let mut inner = list.walk();
        first = list.named_children(&mut inner).next();
    }
    first.is_some_and(|stmt| collapse(text(stmt, src)).ends_with(".Helper()"))
}

fn returns_struct_slice(node: Node, src: &[u8]) -> bool {
    node.child_by_field_name("result").is_some_and(|r| {
        collapse(text(r, src))
            .replace(' ', "")
            .starts_with("[]struct{")
    })
}

/// The package name from the `package` clause.
pub(super) fn import_path(root: Node, src: &[u8]) -> String {
    let mut cursor = root.walk();
    let clause = root
        .named_children(&mut cursor)
        .find(|n| n.kind() == "package_clause");
    clause
        .and_then(|c| c.named_child(0))
        .map_or_else(String::new, |n| text(n, src).to_string())
}
