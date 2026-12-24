//! TypeScript and JavaScript: Playwright fixtures (`base.extend(...)`), page objects (classes holding a
//! `page: Page`), exported helpers in helper files and directories, and `test('...')`/`it('...')` specs.

use tree_sitter::Node;

use super::{is_helper_file, visit, Found, Kind, Namespace};
use crate::parse::text;

const SPEC_CALLEES: &[&str] = &["test", "it"];
pub(super) const SPEC_SUFFIXES: &[&str] = &[".spec.", ".test."];
const HELPER_SUFFIXES: &[&str] = &[".helper.", ".helpers."];

pub(super) fn find<'t>(root: Node<'t>, src: &[u8], path: &str) -> Vec<Found<'t>> {
    let helpers = is_helper_file(path) || HELPER_SUFFIXES.iter().any(|s| path.contains(s));
    let specs = SPEC_SUFFIXES.iter().any(|s| path.contains(s));
    let mut out = Vec::new();
    visit(root, &mut |node| {
        let found = match node.kind() {
            "class_declaration" => page_object(node, src),
            "function_declaration" if helpers => {
                exported_helper(node, node.child_by_field_name("body"), src)
            }
            "variable_declarator" => declarator(node, src, helpers),
            "call_expression" if specs => spec(node, src),
            _ => None,
        };
        out.extend(found);
    });
    out
}

/// A class with a `page: Page` field or constructor parameter.
fn page_object<'t>(node: Node<'t>, src: &[u8]) -> Option<Found<'t>> {
    let squashed: String = text(node, src)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let holds_page = squashed.match_indices("page:Page").any(|(i, m)| {
        !squashed[i + m.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
    });
    if !holds_page {
        return None;
    }
    let name = text(node.child_by_field_name("name")?, src);
    Some(Found::new(
        outer(node),
        name,
        Kind::PageObject,
        node.child_by_field_name("body"),
    ))
}

/// `const test = base.extend(...)` is a Playwright fixture; an exported arrow or function expression in a helper
/// file is a helper.
fn declarator<'t>(node: Node<'t>, src: &[u8], helpers: bool) -> Option<Found<'t>> {
    let value = node.child_by_field_name("value")?;
    let name = text(node.child_by_field_name("name")?, src);
    match value.kind() {
        "call_expression" if is_extend(value, src) => {
            let mut f = Found::new(
                outer(node),
                name,
                Kind::Fixture,
                value.child_by_field_name("arguments"),
            );
            f.namespace = Namespace::E2eFixtures;
            Some(f)
        }
        "arrow_function" | "function_expression" | "function" if helpers => {
            exported_helper(node, value.child_by_field_name("body"), src)
        }
        _ => None,
    }
}

fn is_extend(call: Node, src: &[u8]) -> bool {
    call.child_by_field_name("function")
        .and_then(|f| f.child_by_field_name("property"))
        .is_some_and(|p| text(p, src) == "extend")
}

/// `node` as a helper when it is exported.
fn exported_helper<'t>(node: Node<'t>, body: Option<Node<'t>>, src: &[u8]) -> Option<Found<'t>> {
    let anchor = outer(node);
    if anchor.kind() != "export_statement" {
        return None;
    }
    let name = text(node.child_by_field_name("name")?, src);
    Some(Found::new(anchor, name, Kind::Helper, body))
}

/// `test('title', ...)` or `it('title', ...)`: a spec named by its title.
fn spec<'t>(node: Node<'t>, src: &[u8]) -> Option<Found<'t>> {
    let callee = text(node.child_by_field_name("function")?, src);
    if !SPEC_CALLEES.contains(&callee) {
        return None;
    }
    let title_node = node.child_by_field_name("arguments")?.named_child(0)?;
    if title_node.kind() != "string" {
        return None;
    }
    let title = text(title_node, src);
    let title = &title[1..title.len() - 1];
    let mut f = Found::new(node, title, Kind::Spec, None);
    f.signature = Some(format!("{callee}({title:?})"));
    Some(f)
}

/// The statement that holds a declaration: the `export` around it, or the `const`/`let` of a declarator.
fn outer(node: Node) -> Node {
    let mut node = node;
    while let Some(parent) = node.parent().filter(|p| {
        matches!(
            p.kind(),
            "lexical_declaration" | "variable_declaration" | "export_statement"
        )
    }) {
        node = parent;
    }
    node
}

/// The module path without extension or a trailing `/index`.
pub(super) fn import_path(path: &str) -> String {
    let stem = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
    stem.strip_suffix("/index").unwrap_or(stem).to_string()
}
