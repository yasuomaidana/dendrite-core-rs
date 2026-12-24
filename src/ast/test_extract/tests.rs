use rstest::rstest;
use serde_json::{json, Value};

use super::*;

const RUST_SPEC: &str = r#"
use rstest::{fixture, rstest};

/// A logged-in user.
/// Shared by every login test.
#[fixture]
pub fn user() -> User { User::new() }

#[rstest]
#[case(1)]
fn logs_in(user: User, #[case] n: u8) { assert!(user.ok(n)); }

#[test]
fn plain() {}

// not a doc: a blank line follows

#[rstest_bdd_macros::given("a user named {name}")]
fn a_user_named(name: String) {}

#[when("they log in")]
fn they_log_in() {}

#[then("they see the dashboard")]
fn they_see_the_dashboard() {}

fn private_helper() {}
"#;

const RUST_HELPER: &str =
    "/** Builds a client. */\npub fn client() -> Client { Client }\nfn hidden() {}\n";

const GO_TEST: &str = r#"package auth

// TestLogin checks the happy path.
func TestLogin(t *testing.T) {}

func TestMain(m *testing.M) {}

func Testify() {}

func BenchmarkLogin(b *testing.B) {}

func FuzzLogin(f *testing.F) {}

// newUser builds a user for a test.
func newUser(t *testing.T) User {
	t.Helper()
	return User{}
}

func loginCases() []struct{ name string } {
	return nil
}

func plain() {}
"#;

const GO_TESTKIT: &str = "package testkit\n\nfunc StartServer(t *testing.T) string { return \"\" }\n\nfunc hidden() {}\n";

const TS_FIXTURES: &str = r#"
import { test as base, Page } from '@playwright/test';

/** Pages every test needs. */
export const test = base.extend<{ loginPage: LoginPage }>({
  loginPage: async ({ page }, use) => { await use(new LoginPage(page)); },
});

export class LoginPage {
  constructor(private readonly page: Page) {}
  async login() {}
}

class Pager { readonly page: PageObject; }

class Plain {}

const other = base.use({});
"#;

const TS_HELPERS: &str = r#"
// Logs in through the API.
export async function loginViaApi(page: Page): Promise<void> {}

export const seedUser = async (name: string) => {};

function internal() {}

const local = () => {};

export const notAFunction = 3;
"#;

const TS_SPEC: &str = r#"
import { test } from './fixtures';

test('logs in', async ({ loginPage }) => {});
it("shows the dashboard", () => {});
test.describe('group', () => {});
test(`template ${x}`, () => {});
expect(1).toBe(1);
"#;

/// symbol, kind, namespace of every chunk, in source order.
fn summary(lang: Lang, source: &str, path: &str) -> Vec<(String, Kind, Namespace)> {
    extract_tests(lang, source, path)
        .into_iter()
        .map(|c| (c.symbol, c.kind, c.namespace))
        .collect()
}

fn s(symbol: &str, kind: Kind, ns: Namespace) -> (String, Kind, Namespace) {
    (symbol.to_string(), kind, ns)
}

#[rstest]
#[case::rust_spec(Lang::Rust, RUST_SPEC, "tests/login.rs", vec![
    s("user", Kind::Fixture, Namespace::TestHelpers),
    s("logs_in", Kind::Spec, Namespace::TestSpecs),
    s("plain", Kind::Spec, Namespace::TestSpecs),
    s("a_user_named", Kind::StepDef, Namespace::TestHelpers),
    s("they_log_in", Kind::StepDef, Namespace::TestHelpers),
    s("they_see_the_dashboard", Kind::StepDef, Namespace::TestHelpers),
])]
#[case::rust_helper_dir(Lang::Rust, RUST_HELPER, "tests/common/mod.rs", vec![s("client", Kind::Helper, Namespace::TestHelpers)])]
#[case::rust_outside_helper_dir(Lang::Rust, RUST_HELPER, "src/client.rs", vec![])]
#[case::go_test(Lang::Go, GO_TEST, "pkg/auth/login_test.go", vec![
    s("TestLogin", Kind::Spec, Namespace::TestSpecs),
    s("BenchmarkLogin", Kind::Spec, Namespace::TestSpecs),
    s("FuzzLogin", Kind::Spec, Namespace::TestSpecs),
    s("newUser", Kind::Helper, Namespace::TestHelpers),
    s("loginCases", Kind::TableBuilder, Namespace::TestHelpers),
])]
#[case::go_not_a_test_file(Lang::Go, GO_TEST, "pkg/auth/login.go", vec![s("newUser", Kind::Helper, Namespace::TestHelpers)])]
#[case::go_testkit(Lang::Go, GO_TESTKIT, "pkg/testkit/server.go", vec![s("StartServer", Kind::Helper, Namespace::TestHelpers)])]
#[case::ts_fixtures(Lang::TypeScript, TS_FIXTURES, "e2e/fixtures.ts", vec![
    s("test", Kind::Fixture, Namespace::E2eFixtures),
    s("LoginPage", Kind::PageObject, Namespace::E2eFixtures),
])]
#[case::ts_helpers(Lang::TypeScript, TS_HELPERS, "e2e/auth.helper.ts", vec![
    s("loginViaApi", Kind::Helper, Namespace::TestHelpers),
    s("seedUser", Kind::Helper, Namespace::TestHelpers),
])]
#[case::ts_helper_dir(Lang::Tsx, TS_HELPERS, "src/helpers/auth.tsx", vec![
    s("loginViaApi", Kind::Helper, Namespace::TestHelpers),
    s("seedUser", Kind::Helper, Namespace::TestHelpers),
])]
#[case::ts_harness(Lang::TypeScript, TS_HELPERS, "src/lib/Harness.ts", vec![
    s("loginViaApi", Kind::Helper, Namespace::TestHelpers),
    s("seedUser", Kind::Helper, Namespace::TestHelpers),
])]
#[case::ts_svelte_test_utils(Lang::TypeScript, TS_HELPERS, "src/lib/render.test-utils.svelte.ts", vec![
    s("loginViaApi", Kind::Helper, Namespace::TestHelpers),
    s("seedUser", Kind::Helper, Namespace::TestHelpers),
])]
#[case::ts_harness_spec(Lang::TypeScript, TS_HELPERS, "src/lib/Harness.spec.ts", vec![])]
#[case::go_harness(Lang::Go, GO_TESTKIT, "pkg/server/harness.go", vec![s("StartServer", Kind::Helper, Namespace::TestHelpers)])]
#[case::rust_harness(Lang::Rust, RUST_HELPER, "src/harness.rs", vec![s("client", Kind::Helper, Namespace::TestHelpers)])]
#[case::ts_not_a_helper_file(Lang::TypeScript, TS_HELPERS, "src/auth.ts", vec![])]
#[case::ts_spec(Lang::TypeScript, TS_SPEC, "e2e/login.spec.ts", vec![
    s("logs in", Kind::Spec, Namespace::TestSpecs),
    s("shows the dashboard", Kind::Spec, Namespace::TestSpecs),
])]
#[case::js_spec(Lang::JavaScript, TS_SPEC, "test/login.test.js", vec![
    s("logs in", Kind::Spec, Namespace::TestSpecs),
    s("shows the dashboard", Kind::Spec, Namespace::TestSpecs),
])]
#[case::ts_spec_outside_spec_file(Lang::TypeScript, TS_SPEC, "e2e/setup.ts", vec![])]
#[case::unsupported_language(Lang::Python, "def test_x():\n    pass\n", "tests/test_x.py", vec![])]
fn classifies(
    #[case] lang: Lang,
    #[case] source: &str,
    #[case] path: &str,
    #[case] want: Vec<(String, Kind, Namespace)>,
) {
    assert_eq!(summary(lang, source, path), want);
}

#[rstest]
#[case::rust_fixture(
    Lang::Rust,
    RUST_SPEC,
    "tests/login.rs",
    "user",
    ("#[fixture] pub fn user() -> User", "A logged-in user.\nShared by every login test.", "login"),
    (7, 7)
)]
#[case::rust_attribute_doc_gap(
    Lang::Rust,
    RUST_SPEC,
    "tests/login.rs",
    "a_user_named",
    ("#[rstest_bdd_macros::given(\"a user named {name}\")] fn a_user_named(name: String)", "", "login"),
    (19, 19)
)]
#[case::rust_block_doc(
    Lang::Rust,
    RUST_HELPER,
    "tests/common/mod.rs",
    "client",
    ("pub fn client() -> Client", "Builds a client.", "common"),
    (2, 2)
)]
#[case::go_spec(
    Lang::Go,
    GO_TEST,
    "pkg/auth/login_test.go",
    "TestLogin",
    ("func TestLogin(t *testing.T)", "TestLogin checks the happy path.", "auth"),
    (4, 4)
)]
#[case::go_helper(
    Lang::Go,
    GO_TEST,
    "pkg/auth/login_test.go",
    "newUser",
    ("func newUser(t *testing.T) User", "newUser builds a user for a test.", "auth"),
    (15, 18)
)]
#[case::ts_fixture(
    Lang::TypeScript,
    TS_FIXTURES,
    "e2e/fixtures/index.ts",
    "test",
    ("export const test = base.extend<{ loginPage: LoginPage }>", "Pages every test needs.", "e2e/fixtures"),
    (5, 7)
)]
#[case::ts_page_object(
    Lang::TypeScript,
    TS_FIXTURES,
    "e2e/fixtures.ts",
    "LoginPage",
    ("export class LoginPage", "", "e2e/fixtures"),
    (9, 12)
)]
#[case::ts_spec(
    Lang::TypeScript,
    TS_SPEC,
    "e2e/login.spec.ts",
    "logs in",
    ("test(\"logs in\")", "", "e2e/login.spec"),
    (4, 4)
)]
/// `want` is (signature, doc, import path); `lines` is (first, last).
fn describes(
    #[case] lang: Lang,
    #[case] source: &str,
    #[case] path: &str,
    #[case] symbol: &str,
    #[case] want: (&str, &str, &str),
    #[case] lines: (usize, usize),
) {
    let chunk = extract_tests(lang, source, path)
        .into_iter()
        .find(|c| c.symbol == symbol)
        .expect("the symbol is extracted");
    let got = (
        chunk.signature.as_str(),
        chunk.doc.as_str(),
        chunk.import_path.as_str(),
    );
    assert_eq!(got, want);
    assert_eq!(
        (chunk.line_start, chunk.line_end, chunk.file.as_str()),
        (lines.0, lines.1, path)
    );
}

#[rstest]
#[case::src_module("src/auth/login.rs", "crate::auth::login")]
#[case::src_mod_file("src/auth/mod.rs", "crate::auth")]
#[case::crate_root("crates/x/src/lib.rs", "crate")]
#[case::tests_common("tests/common/mod.rs", "common")]
#[case::test_file("tests/login.rs", "login")]
#[case::other("benches/bind.rs", "benches::bind")]
fn rust_import_paths(#[case] path: &str, #[case] want: &str) {
    assert_eq!(rust::import_path(path), want);
}

#[rstest]
#[case::plain("src/a/b.ts", "src/a/b")]
#[case::index("src/a/index.tsx", "src/a")]
#[case::no_extension("Makefile", "Makefile")]
fn ts_import_paths(#[case] path: &str, #[case] want: &str) {
    assert_eq!(ts::import_path(path), want);
}

#[rstest]
#[case::no_package_clause("func f() {}\n", "")]
#[case::package("package auth\n", "auth")]
fn go_import_paths(#[case] source: &str, #[case] want: &str) {
    let tree = parse(Lang::Go, source);
    assert_eq!(go::import_path(tree.root_node(), source.as_bytes()), want);
}

#[rstest]
#[case::root("testkit/server.go", true)]
#[case::nested("pkg/testkit/server.go", true)]
#[case::tests_common("tests/common/mod.rs", true)]
#[case::lookalike("pkg/mytestkit/server.go", false)]
#[case::source("pkg/auth/login.go", false)]
#[case::harness("src/loginHarness.ts", true)]
#[case::test_utils("src/render.test-utils.svelte.ts", true)]
#[case::test_utils_camel("testUtils.ts", true)]
#[case::test_helpers("src/test-helpers.js", true)]
#[case::testing("src/Testing.tsx", true)]
#[case::harness_directory_only("src/harness/login.ts", false)]
#[case::harness_spec("src/Harness.spec.ts", false)]
#[case::test_utils_test("src/test-utils.Test.ts", false)]
#[case::spec_in_helper_dir("helpers/auth.spec.ts", true)]
fn helper_files(#[case] path: &str, #[case] want: bool) {
    assert_eq!(is_helper_file(path), want);
}

#[rstest]
#[case::line_doc("/// One.\n/// Two.", "One.\nTwo.")]
#[case::block_doc("/**\n * One.\n * Two.\n */", "One.\nTwo.")]
#[case::inner_doc("//! Module.", "Module.")]
#[case::empty("//", "")]
fn strips_comment_markers(#[case] comment: &str, #[case] want: &str) {
    assert_eq!(strip_comment(comment), want);
}

/// The serialized chunk carries exactly the fields and enum values `proto/test_extract.json` declares.
#[test]
fn matches_the_published_contract() {
    let schema: Value =
        serde_json::from_str(include_str!("../../../proto/test_extract.json")).unwrap();
    let def = &schema["$defs"]["test_chunk"];
    let chunk =
        serde_json::to_value(&extract_tests(Lang::Rust, RUST_SPEC, "tests/login.rs")[0]).unwrap();
    let mut keys: Vec<&str> = chunk
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let mut required: Vec<&str> = def["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    keys.sort_unstable();
    required.sort_unstable();
    assert_eq!(keys, required);
    let kinds = [
        Kind::Fixture,
        Kind::StepDef,
        Kind::Helper,
        Kind::PageObject,
        Kind::Spec,
        Kind::TableBuilder,
    ];
    let namespaces = [
        Namespace::TestHelpers,
        Namespace::TestSpecs,
        Namespace::E2eFixtures,
    ];
    assert_eq!(def["properties"]["kind"]["enum"], json!(kinds));
    assert_eq!(def["properties"]["namespace"]["enum"], json!(namespaces));
    assert_eq!(schema["title"], "extract.tests");
}
