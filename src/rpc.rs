//! JSON-RPC 2.0 over lines: one request per line in, one response per line out. Logs go to stderr.

use std::io::{BufRead, Write};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::batch::{complexity_batch, default_workers, BatchFile};
use crate::complexity::complexity;
use crate::defs_uses::defs_uses;
use crate::error::CoreError;
use crate::fold::fold_signatures;
use crate::hash::{blake3_hex, chunk_id};
use crate::inspect::inspect_path;
use crate::lang::Lang;
use crate::last_node::last_complete_node;
use crate::pe::functions::functions_file;
use crate::pe::parse_file;
use crate::props::component_props;
use crate::symbols::{changed_symbols, Hunk};
use crate::test_extract::extract_tests;
use crate::tokens;

/// The protocol version; a client refuses a different major version.
pub const PROTOCOL: &str = "1.7.0";

/// The most hunks one `ast.changed_symbols` request may carry; more is refused with -32602.
pub const MAX_HUNKS: usize = 10_000;

type Handler = fn(Value) -> Result<Value, CoreError>;

const METHODS: &[(&str, Handler)] = &[
    ("health", health),
    ("ast.complexity", ast_complexity),
    ("ast.complexity_batch", ast_complexity_batch),
    ("ast.component_props", ast_component_props),
    ("ast.fold_signatures", ast_fold),
    ("ast.last_complete_node", ast_last_node),
    ("ast.changed_symbols", ast_changed),
    ("ast.defs_uses", ast_defs_uses),
    ("extract.tests", extract_tests_rpc),
    ("pe.parse", pe_parse),
    ("bin.functions", bin_functions),
    ("bin.inspect", bin_inspect),
    ("hash.blake3", hash_blake3),
    ("hash.chunk_id", hash_chunk_id),
    ("tokens.count", tokens_count),
];

#[derive(Deserialize)]
struct SourceParams {
    source: String,
}

#[derive(Deserialize)]
struct BatchParams {
    files: Vec<BatchFile>,
}

#[derive(Deserialize)]
struct FoldParams {
    source: String,
    #[serde(default)]
    keep_symbols: Vec<String>,
}

#[derive(Deserialize)]
struct BufferParams {
    buffer: String,
}

#[derive(Deserialize)]
struct ChangedParams {
    source: String,
    hunks: Vec<Hunk>,
}

#[derive(Deserialize)]
struct DefsUsesParams {
    source: String,
    ranges: Vec<Hunk>,
}

#[derive(Deserialize)]
struct ExtractParams {
    source: String,
    path: String,
}

#[derive(Deserialize)]
struct PeParams {
    path: String,
}

#[derive(Deserialize)]
struct FunctionsParams {
    path: String,
    /// Where the page starts in the list of functions.
    #[serde(default)]
    offset: usize,
    /// Only functions of at least this cyclomatic complexity are listed.
    #[serde(default)]
    min_cyclomatic: u32,
}

#[derive(Deserialize)]
struct HashParams {
    data: Option<String>,
    data_b64: Option<String>,
}

#[derive(Deserialize)]
struct ChunkParams {
    path: String,
    symbol: String,
    content: String,
}

#[derive(Deserialize)]
struct TokensParams {
    model: String,
    text: String,
}

/// Decodes the params, runs `f` and encodes its result.
fn call<P: DeserializeOwned, R: Serialize>(
    params: Value,
    f: impl FnOnce(P) -> Result<R, CoreError>,
) -> Result<Value, CoreError> {
    let parsed =
        serde_json::from_value(params).map_err(|e| CoreError::InvalidParams(e.to_string()))?;
    Ok(serde_json::to_value(f(parsed)?).expect("results are plain data"))
}

fn health(_: Value) -> Result<Value, CoreError> {
    Ok(json!({"name": "dendrite-core", "version": env!("CARGO_PKG_VERSION"), "protocol": PROTOCOL}))
}

/// Like [`call`], for a method that works on one language, named by the `lang` param. The language is read
/// first and the rest decoded from the same value; flattening it into the params would copy the source.
fn call_lang<P: DeserializeOwned, R: Serialize>(
    params: Value,
    f: impl FnOnce(Lang, P) -> Result<R, CoreError>,
) -> Result<Value, CoreError> {
    let lang = match params.get("lang") {
        Some(Value::String(id)) => Lang::from_id(id)?,
        _ => return Err(CoreError::InvalidParams("missing field `lang`".into())),
    };
    call(params, |p: P| f(lang, p))
}

fn ast_complexity(params: Value) -> Result<Value, CoreError> {
    call_lang(params, |lang, p: SourceParams| {
        Ok(complexity(lang, &p.source))
    })
}

/// `ast.complexity` over many files at once, on all cores; the answers come back in request order.
fn ast_complexity_batch(params: Value) -> Result<Value, CoreError> {
    call(params, |p: BatchParams| {
        let workers = default_workers(p.files.len());
        Ok(json!({"results": complexity_batch(&p.files, workers)}))
    })
}

fn ast_component_props(params: Value) -> Result<Value, CoreError> {
    call_lang(params, |lang, p: SourceParams| {
        Ok(json!({"props": component_props(lang, &p.source)}))
    })
}

fn ast_fold(params: Value) -> Result<Value, CoreError> {
    call_lang(params, |lang, p: FoldParams| {
        Ok(fold_signatures(lang, &p.source, &p.keep_symbols))
    })
}

fn ast_last_node(params: Value) -> Result<Value, CoreError> {
    call_lang(params, |lang, p: BufferParams| {
        last_complete_node(lang, &p.buffer).map(|offset| json!({"offset": offset}))
    })
}

fn ast_changed(params: Value) -> Result<Value, CoreError> {
    call_lang(params, |lang, p: ChangedParams| {
        if p.hunks.len() > MAX_HUNKS {
            return Err(CoreError::InvalidParams(format!(
                "at most {MAX_HUNKS} hunks per request, got {}",
                p.hunks.len()
            )));
        }
        Ok(changed_symbols(lang, &p.source, &p.hunks))
    })
}

fn ast_defs_uses(params: Value) -> Result<Value, CoreError> {
    call_lang(params, |lang, p: DefsUsesParams| {
        Ok(defs_uses(lang, &p.source, &p.ranges))
    })
}

/// `extract.tests`: the test helpers, fixtures, page objects, step definitions and specs of one file
/// (`proto/test_extract.json`).
fn extract_tests_rpc(params: Value) -> Result<Value, CoreError> {
    call_lang(params, |lang, p: ExtractParams| {
        Ok(json!({"chunks": extract_tests(lang, &p.source, &p.path)}))
    })
}

/// `pe.parse`: the one method that reads a file, named by `path`.
fn pe_parse(params: Value) -> Result<Value, CoreError> {
    call(params, |p: PeParams| parse_file(&p.path))
}

/// The functions of an executable image, a page at a time; PE is the only format read so far.
fn bin_functions(params: Value) -> Result<Value, CoreError> {
    call(params, |p: FunctionsParams| {
        functions_file(&p.path, p.offset, p.min_cyclomatic)
    })
}

/// What any file is, in one shape: PE, ELF and Mach-O images, or unknown data.
fn bin_inspect(params: Value) -> Result<Value, CoreError> {
    call(params, |p: PeParams| inspect_path(&p.path))
}

fn hash_blake3(params: Value) -> Result<Value, CoreError> {
    call(params, |p: HashParams| {
        let bytes = match (p.data, p.data_b64) {
            (Some(data), None) => data.into_bytes(),
            (None, Some(b64)) => STANDARD
                .decode(b64)
                .map_err(|e| CoreError::InvalidParams(e.to_string()))?,
            _ => {
                return Err(CoreError::InvalidParams(
                    "give exactly one of data and data_b64".into(),
                ))
            }
        };
        Ok(json!({"hex": blake3_hex(&bytes)}))
    })
}

fn hash_chunk_id(params: Value) -> Result<Value, CoreError> {
    call(params, |p: ChunkParams| {
        Ok(json!({"hex": chunk_id(&p.path, &p.symbol, &p.content)}))
    })
}

fn tokens_count(params: Value) -> Result<Value, CoreError> {
    call(params, |p: TokensParams| {
        Ok(tokens::count(&p.model, &p.text))
    })
}

fn dispatch(method: &str, params: Value) -> Result<Value, CoreError> {
    let handler = METHODS
        .iter()
        .find(|(name, _)| *name == method)
        .map(|(_, handler)| handler)
        .ok_or_else(|| CoreError::MethodNotFound(method.to_string()))?;
    handler(params)
}

fn failure(id: Value, code: i64, message: &str, kind: &str) -> String {
    let mut error = json!({"code": code, "message": message});
    if !kind.is_empty() {
        error["data"] = json!({"kind": kind});
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
}

/// Answers one request line. A notification (no `id`) gets no answer.
pub fn handle_line(line: &str) -> Option<String> {
    let mut request: Value = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(e) => return Some(failure(Value::Null, -32700, &e.to_string(), "")),
    };
    let id = request.get("id")?.clone();
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return Some(failure(id, -32600, "invalid request: no method", ""));
    };
    let method = method.to_string();
    // The params can hold megabytes of source: move them out of the request instead of copying them.
    let params = request.get_mut("params").map_or(Value::Null, Value::take);
    Some(match dispatch(&method, params) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
        Err(e) => failure(id, e.code(), &e.to_string(), e.kind()),
    })
}

/// Serves requests until `input` ends.
pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if let Some(answer) = handle_line(&line).filter(|_| !line.trim().is_empty()) {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The program: `--version` prints the version, no argument serves stdin to stdout. Returns the exit code.
pub fn run(
    args: &[String],
    input: impl BufRead,
    output: impl Write,
    mut errors: impl Write,
) -> i32 {
    if args.get(1).is_some_and(|a| a == "--version") {
        let _ = writeln!(errors, "dendrite-core {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    match serve(input, output) {
        Ok(()) => 0,
        Err(e) => {
            let _ = writeln!(errors, "dendrite-core: {e}");
            1
        }
    }
}

#[cfg(test)]
#[path = "rpc_tests.rs"]
mod tests;
