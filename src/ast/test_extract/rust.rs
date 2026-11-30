//! Rust: `#[fixture]` fixtures, rstest-bdd `#[given]`/`#[when]`/`#[then]` step definitions, `#[rstest]` and
//! `#[test]` specs, and public functions in helper directories (`tests/common/`, `testkit/`, ...).

use tree_sitter::Node;

use super::{collapse, find_kind, in_helper_dir, Found, Kind};
use crate::parse::text;

pub(super) fn find<'t>(root: Node<'t>, src: &[u8], path: &str) -> Vec<Found<'t>> {
    find_kind(root, src, path, "function_item", classify)
}

fn classify<'t>(node: Node<'t>, src: &[u8], path: &str) -> Option<Found<'t>> {
    let name = text(node.child_by_field_name("name")?, src);
    let attrs = attributes(node, src);
    let has = |names: &[&str]| attrs.iter().any(|(a, _)| names.contains(&a.as_str()));
    let kind = if has(&["fixture"]) {
        Kind::Fixture
    } else if has(&["given", "when", "then"]) {
        Kind::StepDef
    } else if has(&["rstest", "test"]) {
        Kind::Spec
    } else if is_pub(node) && in_helper_dir(path) {
        Kind::Helper
    } else {
        return None;
    };
    let body = node.child_by_field_name("body");
    let header = &src[node.start_byte()..body.map_or(node.end_byte(), |b| b.start_byte())];
    let mut f = Found::new(node, name, kind, body);
    // The attributes carry what binding matches on: the step text of #[given("...")], #[case] rows.
    let attrs: Vec<&str> = attrs.iter().rev().map(|(_, t)| t.as_str()).collect();
    f.signature = Some(collapse(&format!(
        "{} {}",
        attrs.join(" "),
        String::from_utf8_lossy(header)
    )));
    Some(f)
}

/// The attributes right above `node`, nearest first: the name (last path segment, so `rstest_bdd_macros::given`
/// is `given`) and the whole attribute.
fn attributes(node: Node, src: &[u8]) -> Vec<(String, String)> {
    let mut names = Vec::new();
    let mut cur = node.prev_named_sibling();
    while let Some(n) =
        cur.filter(|n| n.kind() == "attribute_item" || n.kind().ends_with("comment"))
    {
        if n.kind() == "attribute_item" {
            let whole = text(n, src);
            let attr = whole.trim_start_matches("#[").trim_end_matches(']');
            let path = attr.split('(').next().unwrap_or(attr);
            let name = path.rsplit("::").next().unwrap_or(path).trim();
            names.push((name.to_string(), whole.to_string()));
        }
        cur = n.prev_named_sibling();
    }
    names
}

fn is_pub(node: Node) -> bool {
    let mut cursor = node.walk();
    let public = node
        .named_children(&mut cursor)
        .any(|c| c.kind() == "visibility_modifier");
    public
}

/// The module path of a file: `src/a/b.rs` is `crate::a::b`, `tests/common/mod.rs` is `common`.
pub(super) fn import_path(path: &str) -> String {
    let path = path.trim_end_matches(".rs");
    let (prefix, rest) = match path.rsplit_once("src/") {
        Some((_, rest)) => ("crate", rest),
        None => ("", path.strip_prefix("tests/").unwrap_or(path)),
    };
    let segments = rest
        .split('/')
        .filter(|s| !matches!(*s, "mod" | "lib" | "main" | ""));
    std::iter::once(prefix)
        .filter(|p| !p.is_empty())
        .chain(segments)
        .collect::<Vec<_>>()
        .join("::")
}
