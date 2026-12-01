use super::*;
use rstest::rstest;

fn ask(line: &str) -> Value {
    serde_json::from_str(&handle_line(line).expect("an answer")).unwrap()
}

fn request(method: &str, params: Value) -> Value {
    ask(&json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string())
}

#[test]
fn health_reports_name_and_protocol() {
    let r = request("health", Value::Null);
    assert_eq!(r["id"], 7);
    assert_eq!(r["result"]["name"], "dendrite-core");
    assert_eq!(r["result"]["protocol"], PROTOCOL);
}

#[rstest]
#[case::complexity("ast.complexity", json!({"lang": "go", "source": "package p\nfunc f() {}"}), "/result/0/cyclomatic", json!(1))]
#[case::batch("ast.complexity_batch", json!({"files": [{"lang": "go", "source": "package p\nfunc f() {}"}, {"lang": "cobol", "source": ""}]}), "/result/results/0/functions/0/cyclomatic", json!(1))]
#[case::batch_error("ast.complexity_batch", json!({"files": [{"lang": "go", "source": "package p\nfunc f() {}"}, {"lang": "cobol", "source": ""}]}), "/result/results/1/error", json!("unknown language `cobol`"))]
#[case::batch_empty("ast.complexity_batch", json!({"files": []}), "/result/results", json!([]))]
#[case::java("ast.complexity", json!({"lang": "java", "source": "class A { void f(boolean a) { if (a) {} } }"}), "/result/0/cyclomatic", json!(2))]
#[case::kotlin("ast.complexity", json!({"lang": "kt", "source": "fun f(a: Boolean) {\n    if (a) { }\n}\n"}), "/result/0/cyclomatic", json!(2))]
#[case::svelte("ast.complexity", json!({"lang": "svelte", "source": "<script>\nfunction f(a) { if (a) {} }\n</script>\n"}), "/result/0/start_line", json!(2))]
#[case::fold("ast.fold_signatures", json!({"lang": "go", "source": "package p\nfunc f() { x() }\n"}), "/result/folded/0", json!("f"))]
#[case::fold_keep("ast.fold_signatures", json!({"lang": "go", "source": "package p\nfunc f() { x() }\n", "keep_symbols": ["f"]}), "/result/folded", json!([]))]
#[case::last_node("ast.last_complete_node", json!({"lang": "go", "buffer": "package p\nfunc f() {}\nfunc g("}), "/result/offset", json!(21))]
#[case::changed("ast.changed_symbols", json!({"lang": "go", "source": "package p\nfunc f() {\n}\n", "hunks": [{"start_line": 2, "end_line": 2}]}), "/result/0/symbol", json!("f"))]
#[case::defs_uses("ast.defs_uses", json!({"lang": "go", "source": "package p\nfunc f() {\n\tg()\n}\n", "ranges": [{"start_line": 2, "end_line": 4}]}), "/result/0/defines/0", json!("f"))]
#[case::defs_uses_uses("ast.defs_uses", json!({"lang": "go", "source": "package p\nfunc f() {\n\tg()\n}\n", "ranges": [{"start_line": 2, "end_line": 4}]}), "/result/0/uses/0", json!("g"))]
#[case::blake3_text("hash.blake3", json!({"data": "abc"}), "/result/hex", json!("6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"))]
#[case::blake3_b64("hash.blake3", json!({"data_b64": "YWJj"}), "/result/hex", json!("6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"))]
#[case::chunk("hash.chunk_id", json!({"path": "a", "symbol": "b", "content": "c"}), "/result/hex", json!(chunk_id("a", "b", "c")))]
#[case::tokens("tokens.count", json!({"model": "qwen", "text": "abcd"}), "/result", json!({"count": 2, "exact": false}))]
#[case::extract_tests("extract.tests", json!({"lang": "go", "source": "package p\nfunc TestX(t *testing.T) {}\n", "path": "p/x_test.go"}), "/result/chunks/0/symbol", json!("TestX"))]
#[case::extract_tests_namespace("extract.tests", json!({"lang": "go", "source": "package p\nfunc TestX(t *testing.T) {}\n", "path": "p/x_test.go"}), "/result/chunks/0/namespace", json!("test_specs"))]
#[case::component_props("ast.component_props", json!({"lang": "svelte", "source": "<script>\nlet { a = 1 } = $props();\n</script>\n"}), "/result/props/0/name", json!("a"))]
fn answers(
    #[case] method: &str,
    #[case] params: Value,
    #[case] pointer: &str,
    #[case] want: Value,
) {
    assert_eq!(request(method, params).pointer(pointer), Some(&want));
}

#[rstest]
#[case::unknown_method("nope", json!({}), -32601, None)]
#[case::unknown_language("ast.complexity", json!({"lang": "cobol", "source": ""}), -32602, None)]
#[case::unknown_language_fold("ast.fold_signatures", json!({"lang": "cobol", "source": ""}), -32602, None)]
#[case::unknown_language_last("ast.last_complete_node", json!({"lang": "cobol", "buffer": ""}), -32602, None)]
#[case::unknown_language_changed("ast.changed_symbols", json!({"lang": "cobol", "source": "", "hunks": []}), -32602, None)]
#[case::unknown_language_defs_uses("ast.defs_uses", json!({"lang": "cobol", "source": "", "ranges": []}), -32602, None)]
#[case::unknown_language_props("ast.component_props", json!({"lang": "cobol", "source": ""}), -32602, None)]
#[case::missing_field_defs_uses("ast.defs_uses", json!({"lang": "go", "source": ""}), -32602, None)]
#[case::missing_field_props("ast.component_props", json!({"lang": "svelte"}), -32602, None)]
#[case::missing_path_extract("extract.tests", json!({"lang": "go", "source": ""}), -32602, None)]
#[case::unknown_language_extract("extract.tests", json!({"lang": "cobol", "source": "", "path": "x"}), -32602, None)]
#[case::missing_field("ast.complexity", json!({"lang": "go"}), -32602, None)]
#[case::missing_path_functions("bin.functions", json!({}), -32602, None)]
#[case::no_such_file_functions("bin.functions", json!({"path": "/no/such/dir/x.exe"}), -32602, Some("not_pe"))]
#[case::negative_offset_functions("bin.functions", json!({"path": "x", "offset": -1}), -32602, None)]
#[case::missing_path_inspect("bin.inspect", json!({}), -32602, None)]
#[case::no_such_file_inspect("bin.inspect", json!({"path": "/no/such/dir/x"}), -32602, Some("unreadable"))]
#[case::missing_path_pe("pe.parse", json!({}), -32602, None)]
#[case::no_such_file_pe("pe.parse", json!({"path": "/no/such/dir/x.exe"}), -32602, Some("not_pe"))]
#[case::missing_files_batch("ast.complexity_batch", json!({}), -32602, None)]
#[case::missing_field_fold("ast.fold_signatures", json!({"lang": "go"}), -32602, None)]
#[case::missing_field_last("ast.last_complete_node", json!({"lang": "go"}), -32602, None)]
#[case::missing_field_changed("ast.changed_symbols", json!({"lang": "go", "source": ""}), -32602, None)]
#[case::missing_field_changed_source("ast.changed_symbols", json!({"lang": "go", "hunks": []}), -32602, None)]
#[case::missing_lang_complexity("ast.complexity", json!({"source": ""}), -32602, None)]
#[case::missing_lang_fold("ast.fold_signatures", json!({"source": ""}), -32602, None)]
#[case::missing_lang_last("ast.last_complete_node", json!({"buffer": ""}), -32602, None)]
#[case::missing_lang_changed("ast.changed_symbols", json!({"source": "", "hunks": []}), -32602, None)]
#[case::missing_lang_defs_uses("ast.defs_uses", json!({"source": "", "ranges": []}), -32602, None)]
#[case::missing_lang_props("ast.component_props", json!({"source": ""}), -32602, None)]
#[case::both_hash_inputs("hash.blake3", json!({"data": "a", "data_b64": "YQ=="}), -32602, None)]
#[case::no_hash_input("hash.blake3", json!({}), -32602, None)]
#[case::bad_base64("hash.blake3", json!({"data_b64": "!!"}), -32602, None)]
#[case::chunk_id_missing_params("hash.chunk_id", json!({}), -32602, None)]
#[case::tokens_missing_params("tokens.count", json!({}), -32602, None)]
#[case::nothing_complete("ast.last_complete_node", json!({"lang": "go", "buffer": ""}), -32000, Some("no_complete_node"))]
fn fails(
    #[case] method: &str,
    #[case] params: Value,
    #[case] code: i64,
    #[case] kind: Option<&str>,
) {
    let r = request(method, params);
    assert_eq!(r["error"]["code"], code);
    assert_eq!(r["error"]["data"]["kind"].as_str(), kind);
}

#[rstest]
#[case::not_json("{nope", Value::Null, -32700)]
#[case::no_method(r#"{"jsonrpc":"2.0","id":3}"#, json!(3), -32600)]
#[case::non_string_method(r#"{"jsonrpc":"2.0","id":4,"method":42}"#, json!(4), -32600)]
fn malformed_requests(#[case] line: &str, #[case] id: Value, #[case] code: i64) {
    let r = ask(line);
    assert_eq!(
        (r["id"].clone(), r["error"]["code"].clone()),
        (id, json!(code))
    );
}

#[test]
fn notifications_get_no_answer() {
    assert_eq!(handle_line(r#"{"jsonrpc":"2.0","method":"health"}"#), None);
    assert_eq!(handle_line(r#"{}"#), None);
    assert_eq!(handle_line("123"), None);
    assert_eq!(handle_line("[]"), None);
    assert_eq!(handle_line("true"), None);
}

#[test]
fn serve_answers_each_line_and_skips_blanks() {
    let input = "{\"id\":1,\"method\":\"health\"}\n\n{\"method\":\"health\"}\n   \n{\"id\":2,\"method\":\"nope\"}\n";
    let mut out = Vec::new();
    serve(input.as_bytes(), &mut out).unwrap();
    let lines: Vec<_> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("\"result\"") && lines[1].contains("-32601"));

    let mut empty_out = Vec::new();
    assert!(serve("".as_bytes(), &mut empty_out).is_ok());
    assert!(empty_out.is_empty());
}

/// An output that refuses writes (`write_ok` false) or accepts them and then fails to flush.
struct Failing {
    write_ok: bool,
}

impl Write for Failing {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.write_ok {
            Ok(buf.len())
        } else {
            Err(std::io::Error::other("closed"))
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("flush failed"))
    }
}

#[rstest]
#[case::version(&["dendrite-core", "--version"], "", 0, concat!("dendrite-core ", env!("CARGO_PKG_VERSION")))]
#[case::serves(&["dendrite-core"], "{\"id\":1,\"method\":\"health\"}\n", 0, "")]
#[case::other_arg(&["dendrite-core", "--unknown"], "{\"id\":1,\"method\":\"health\"}\n", 0, "")]
#[case::empty_args(&[], "{\"id\":1,\"method\":\"health\"}\n", 0, "")]
fn run_modes(#[case] args: &[&str], #[case] input: &str, #[case] code: i32, #[case] stderr: &str) {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(run(&args, input.as_bytes(), &mut out, &mut err), code);
    assert_eq!(String::from_utf8(err).unwrap().trim(), stderr);
}

#[rstest]
#[case::null_id(r#"{"jsonrpc":"2.0","id":null,"method":"health"}"#, Value::Null)]
#[case::string_id(r#"{"jsonrpc":"2.0","id":"abc","method":"health"}"#, json!("abc"))]
fn answers_with_matching_id_type(#[case] line: &str, #[case] want_id: Value) {
    let r = ask(line);
    assert_eq!(r["id"], want_id);
}

#[test]
fn run_version_handles_failing_error_stream() {
    let args = vec!["dendrite-core".to_string(), "--version".to_string()];
    assert_eq!(
        run(
            &args,
            "".as_bytes(),
            Vec::new(),
            Failing { write_ok: false }
        ),
        0
    );
}

#[rstest]
#[case::unreadable_input(&[0xff, b'\n'][..], true, "stream did not contain valid UTF-8")]
#[case::failing_write(&b"{\"id\":1,\"method\":\"health\"}\n"[..], false, "closed")]
#[case::failing_flush(&b"{\"id\":1,\"method\":\"health\"}\n"[..], true, "flush failed")]
fn run_reports_io_failures(#[case] input: &[u8], #[case] write_ok: bool, #[case] message: &str) {
    let args = vec!["dendrite-core".to_string()];
    let mut err = Vec::new();
    assert_eq!(run(&args, input, Failing { write_ok }, &mut err), 1);
    assert!(String::from_utf8(err).unwrap().contains(message));
}

#[rstest]
#[case::failing_write(false, "closed")]
#[case::failing_flush(true, "flush failed")]
fn serve_returns_io_error_on_bad_writer(#[case] write_ok: bool, #[case] message: &str) {
    let input = &b"{\"id\":1,\"method\":\"health\"}\n"[..];
    let err = serve(input, Failing { write_ok }).unwrap_err();
    assert!(err.to_string().contains(message));
}

/// When every line is a notification or blank, `serve` never writes and must return `Ok(())` even
/// with a writer that would fail on flush — covering the `Ok(())` tail in every instantiation.
#[rstest]
#[case::notification("{\"jsonrpc\":\"2.0\",\"method\":\"health\"}\n")]
#[case::blank("   \n")]
fn serve_returns_ok_when_no_response_is_written(#[case] input: &str) {
    serve(input.as_bytes(), Failing { write_ok: true }).unwrap();
}

/// Drive the `run` error-reporting arm (the `writeln!(errors, "dendrite-core: {e}")` line)
/// through `run`'s own monomorphisation by giving it a writer that fails on flush.
#[rstest]
#[case::failing_flush(true, "flush failed")]
#[case::failing_write(false, "closed")]
fn run_stderr_error_arm_via_run_monomorphisation(#[case] write_ok: bool, #[case] message: &str) {
    let args = vec!["dendrite-core".to_string()];
    let input = b"{\"id\":1,\"method\":\"health\"}\n".as_ref();
    let mut err = Vec::new();
    let code = run(&args, input, Failing { write_ok }, &mut err);
    assert_eq!(code, 1);
    assert!(String::from_utf8(err).unwrap().contains(message));
}

#[test]
fn more_than_the_hunk_cap_is_refused() {
    let hunks: Vec<Value> = (0..=MAX_HUNKS)
        .map(|_| json!({"start_line": 1, "end_line": 1}))
        .collect();
    let r = request(
        "ast.changed_symbols",
        json!({"lang": "go", "source": "package p\n", "hunks": hunks}),
    );
    assert_eq!(r["error"]["code"], -32602);
}

#[test]
fn a_hunk_past_the_end_of_the_file_is_skipped_over_rpc() {
    let r = request(
        "ast.changed_symbols",
        json!({"lang": "go", "source": "package p\n", "hunks": [{"start_line": 10000000, "end_line": u64::MAX}]}),
    );
    assert_eq!(r["result"], json!([]));
}

/// An expected prop; it is optional exactly when it has a default.
fn prop(name: &str, ty: Option<&str>, default: Option<&str>, line: usize) -> Value {
    let mut p = json!({"name": name, "optional": default.is_some(), "rest": false, "line": line});
    if let Some(t) = ty {
        p["type"] = json!(t);
    }
    if let Some(d) = default {
        p["default"] = json!(d);
    }
    p
}

#[rstest]
#[case::svelte_runes(
    "svelte",
    "<script lang=\"ts\">\nlet { a = 1, b: alias = 2, c = { x: { y: 3 } }, ...rest } = $props();\n</script>\n",
    vec![
        prop("a", None, Some("1"), 2),
        prop("b", None, Some("2"), 2),
        prop("c", None, Some("{ x: { y: 3 } }"), 2),
        json!({"name": "rest", "optional": false, "rest": true, "line": 2}),
    ]
)]
#[case::svelte_legacy(
    "svelte",
    "<script lang=\"ts\">\nexport let a = 1;\nexport let b: string;\n</script>\n",
    vec![prop("a", None, Some("1"), 2), prop("b", Some("string"), None, 3)]
)]
#[case::tsx_callback(
    "tsx",
    "interface Props {\n  title: string;\n  onClick: (e: { x: number }) => void;\n}\nexport function Button({ title, onClick }: Props) { return null; }",
    vec![
        prop("title", Some("string"), None, 5),
        prop("onClick", Some("(e: { x: number }) => void"), None, 5),
    ]
)]
fn component_props_rpc(#[case] lang: &str, #[case] source: &str, #[case] want: Vec<Value>) {
    let want_props = json!(want);
    let r = request(
        "ast.component_props",
        json!({"lang": lang, "source": source}),
    );
    assert_eq!(r["result"]["props"], want_props);
}

#[test]
fn pe_parse_reads_the_file_it_is_given() {
    let path =
        crate::pe::fixture::write_temp("rpc", &crate::pe::fixture::build(&Default::default()));
    let r = request("pe.parse", json!({"path": path.to_str().unwrap()}));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(r.pointer("/result/machine"), Some(&json!("x86_64")));
}

#[test]
fn bin_functions_lists_the_functions_of_the_file_it_is_given() {
    let fixture = crate::pe::fixture::Spec {
        code: vec![0x31, 0xC0, 0xC3],
        ..Default::default()
    };
    let path =
        crate::pe::fixture::write_temp("rpc-functions", &crate::pe::fixture::build(&fixture));
    let r = request("bin.functions", json!({"path": path.to_str().unwrap()}));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(r.pointer("/result/format"), Some(&json!("pe")));
    assert_eq!(
        r.pointer("/result/functions/0/start"),
        Some(&json!("0x1000"))
    );
    assert_eq!(r.pointer("/result/functions/0/cyclomatic"), Some(&json!(1)));
}

#[test]
fn bin_inspect_describes_an_unknown_file_as_data_and_not_as_an_error() {
    let path =
        crate::pe::fixture::write_temp("rpc-inspect", b"see https://example.test/x for details");
    let r = request("bin.inspect", json!({"path": path.to_str().unwrap()}));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(r.pointer("/error"), None);
    assert_eq!(r.pointer("/result/kind"), Some(&json!("data")));
    assert_eq!(r.pointer("/result/format"), Some(&json!("unknown")));
    assert_eq!(r.pointer("/result/truncated"), Some(&json!(false)));
    assert_eq!(
        r.pointer("/result/strings/0"),
        Some(&json!("see https://example.test/x for details"))
    );
}

#[test]
fn bin_inspect_lists_a_directory_and_a_zip() {
    let dir = crate::pe::fixture::temp_path("rpc-inspect-dir");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.rs"), "fn main() {}").unwrap();
    let r = request("bin.inspect", json!({"path": dir.to_str().unwrap()}));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(r.pointer("/result/format"), Some(&json!("source-tree")));
    assert_eq!(r.pointer("/result/files/0/path"), Some(&json!("main.rs")));
    let zipped = crate::pe::fixture::write_temp(
        "rpc-inspect-zip",
        &crate::inspect::package::fixture::zip(&[("a.txt", 3)], false),
    );
    let r = request("bin.inspect", json!({"path": zipped.to_str().unwrap()}));
    std::fs::remove_file(&zipped).unwrap();
    assert_eq!(r.pointer("/result/format"), Some(&json!("zip")));
    assert_eq!(r.pointer("/result/files/0/size"), Some(&json!(3)));
}

#[test]
fn bin_inspect_reads_a_pe_image_like_pe_parse_does() {
    let fixture = crate::pe::fixture::Spec::default();
    let path =
        crate::pe::fixture::write_temp("rpc-inspect-pe", &crate::pe::fixture::build(&fixture));
    let (inspect, parse) = (
        request("bin.inspect", json!({"path": path.to_str().unwrap()})),
        request("pe.parse", json!({"path": path.to_str().unwrap()})),
    );
    std::fs::remove_file(&path).unwrap();
    assert_eq!(inspect.pointer("/result/format"), Some(&json!("pe")));
    assert_eq!(
        inspect.pointer("/result/entry"),
        parse.pointer("/result/entry_point")
    );
    assert_eq!(
        inspect.pointer("/result/base"),
        parse.pointer("/result/image_base")
    );
}

#[test]
fn an_older_sidecar_method_is_still_unknown_to_health() {
    let r = request("health", json!({}));
    assert_eq!(r.pointer("/result/protocol"), Some(&json!("1.7.0")));
}
