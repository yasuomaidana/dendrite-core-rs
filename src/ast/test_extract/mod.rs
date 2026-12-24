//! Test-helper extraction (`extract.tests`): the fixtures, step definitions, helpers, page objects, table
//! builders and specs a source file declares, as chunks for the rag-rs test namespaces. The contract is
//! `proto/test_extract.json`. Each language has a small classifier; this module turns what they find into
//! [`TestChunk`]s (signature, doc comment, lines, import path).

mod go;
mod rust;
#[cfg(test)]
mod tests;
mod ts;

use serde::Serialize;
use tree_sitter::Node;

use crate::lang::Lang;
use crate::parse::{parse, text};

/// What a chunk is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Fixture,
    StepDef,
    Helper,
    PageObject,
    Spec,
    TableBuilder,
}

/// The rag-rs namespace a chunk is indexed into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Namespace {
    TestHelpers,
    TestSpecs,
    E2eFixtures,
}

impl Namespace {
    /// Specs go to `test_specs`, page objects to `e2e_fixtures`, the rest to `test_helpers`.
    fn of(kind: Kind) -> Namespace {
        match kind {
            Kind::Spec => Namespace::TestSpecs,
            Kind::PageObject => Namespace::E2eFixtures,
            _ => Namespace::TestHelpers,
        }
    }
}

/// One test helper, fixture, page object, step definition or spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TestChunk {
    pub symbol: String,
    pub kind: Kind,
    pub signature: String,
    pub doc: String,
    pub import_path: String,
    pub file: String,
    pub line_start: usize,
    pub line_end: usize,
    pub lang: String,
    pub namespace: Namespace,
}

/// A language classifier: the declarations of a parsed file worth a chunk.
type Finder = for<'t> fn(Node<'t>, &[u8], &str) -> Vec<Found<'t>>;

/// A declaration a language classifier kept.
pub(crate) struct Found<'t> {
    /// The declaration, including an enclosing `export`: its lines, and the comment above it is its doc.
    node: Node<'t>,
    /// Where the signature stops (the body); the whole node when there is none.
    body: Option<Node<'t>>,
    symbol: String,
    kind: Kind,
    namespace: Namespace,
    /// A signature that is not a prefix of the node (spec titles).
    signature: Option<String>,
}

impl<'t> Found<'t> {
    fn new(node: Node<'t>, symbol: &str, kind: Kind, body: Option<Node<'t>>) -> Self {
        Found {
            node,
            body,
            symbol: symbol.to_string(),
            kind,
            namespace: Namespace::of(kind),
            signature: None,
        }
    }
}

/// The test chunks `source` declares. `path` is the repository-relative path: it decides helper files
/// and the import path. Languages without a classifier yield nothing.
pub fn extract_tests(lang: Lang, source: &str, path: &str) -> Vec<TestChunk> {
    let (id, find): (&str, Finder) = match lang {
        Lang::Rust => ("rust", rust::find),
        Lang::Go => ("go", go::find),
        Lang::TypeScript => ("typescript", ts::find),
        Lang::Tsx => ("tsx", ts::find),
        Lang::JavaScript => ("javascript", ts::find),
        _ => return Vec::new(),
    };
    let tree = parse(lang, source);
    let root = tree.root_node();
    let src = source.as_bytes();
    let import_path = match lang {
        Lang::Rust => rust::import_path(path),
        Lang::Go => go::import_path(root, src),
        _ => ts::import_path(path),
    };
    find(root, src, path)
        .into_iter()
        .map(|f| TestChunk {
            signature: f.signature.clone().unwrap_or_else(|| signature(&f, src)),
            doc: doc(f.node, src),
            line_start: f.node.start_position().row + 1,
            line_end: f.node.end_position().row + 1,
            symbol: f.symbol,
            kind: f.kind,
            namespace: f.namespace,
            import_path: import_path.clone(),
            file: path.to_string(),
            lang: id.to_string(),
        })
        .collect()
}

/// Calls `f` on `node` and every named node below it, in source order.
pub(crate) fn visit<'t>(node: Node<'t>, f: &mut impl FnMut(Node<'t>)) {
    f(node);
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit(child, f);
    }
}

/// The declarations of kind `kind` that `classify` keeps, in source order.
pub(crate) fn find_kind<'t>(
    root: Node<'t>,
    src: &[u8],
    path: &str,
    kind: &str,
    classify: fn(Node<'t>, &[u8], &str) -> Option<Found<'t>>,
) -> Vec<Found<'t>> {
    let mut out = Vec::new();
    visit(root, &mut |node| {
        if node.kind() == kind {
            out.extend(classify(node, src, path));
        }
    });
    out
}

/// Directories whose public functions are test helpers whatever their shape.
const HELPER_DIRS: &[&str] = &[
    "tests/common/",
    "tests/support/",
    "testkit/",
    "testutil/",
    "test_utils/",
    "helpers/",
    "fixtures/",
];

/// What the lowercased name of a test-support module contains.
const HELPER_NAMES: &[&str] = &[
    "harness",
    "test-utils",
    "testutils",
    "test-helpers",
    "testing",
];

/// Whether the public functions of `path` are test helpers: it lies in a helper directory, at the root or below
/// another directory, or its file name is that of a test-support module.
pub(crate) fn is_helper_file(path: &str) -> bool {
    HELPER_DIRS
        .iter()
        .any(|dir| path.starts_with(dir) || path.contains(&format!("/{dir}")))
        || is_support_name(path)
}

/// Whether the file name, in any case, is that of a test-support module and not of its own spec.
fn is_support_name(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let has = |marks: &[&str]| marks.iter().any(|m| name.contains(m));
    has(HELPER_NAMES) && !has(ts::SPEC_SUFFIXES)
}

/// The declaration up to its body, whitespace collapsed.
fn signature(f: &Found, src: &[u8]) -> String {
    let end = f.body.map_or(f.node.end_byte(), |b| b.start_byte());
    collapse(std::str::from_utf8(&src[f.node.start_byte()..end]).unwrap_or(""))
}

/// Collapses every run of whitespace to one space and trims the ends.
pub(crate) fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The comments right above `node` (attributes in between are skipped), markers stripped, joined by lines.
fn doc(node: Node, src: &[u8]) -> String {
    let mut lines = Vec::new();
    let mut next_row = node.start_position().row;
    let mut cur = node.prev_sibling();
    while let Some(n) = cur {
        let attribute = n.kind() == "attribute_item";
        if !attribute && (!n.kind().contains("comment") || n.end_position().row + 1 < next_row) {
            break;
        }
        if !attribute {
            lines.push(strip_comment(text(n, src)));
        }
        next_row = n.start_position().row;
        cur = n.prev_sibling();
    }
    lines.reverse();
    lines.retain(|l| !l.is_empty());
    lines.join("\n")
}

/// A comment without its markers (`///`, `//`, `/** */`, leading `*`), one line per source line.
fn strip_comment(comment: &str) -> String {
    comment
        .lines()
        .map(|line| {
            let line = line.trim().trim_end_matches("*/");
            let line = ["///", "//!", "//", "/**", "/*", "*"]
                .iter()
                .find_map(|m| line.strip_prefix(m))
                .unwrap_or(line);
            line.trim()
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
