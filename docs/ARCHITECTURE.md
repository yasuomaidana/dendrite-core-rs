# dendrite-core-rs Architecture

`dendrite-core-rs` provides deterministic, syntax-aware source analysis:

- signature folding
- last-complete-node detection for truncation splicing
- mapping diff hunks to the symbols they change
- cyclomatic and cognitive complexity
- BLAKE3 chunk hashing
- token counting
- reachability slicing and an intermediate semantic representation (ISR)

It ships the `dendrite-core` binary (JSON-RPC 2.0 over stdio) and the `dendrite_core` library. It does no LLM calls, file writing or orchestration. Every operation is a pure function of its inputs.

## 1. Parsing layer

- tree-sitter with compiled-in grammars: Go, Rust, TypeScript/TSX, JavaScript, Python, Java, Kotlin, Svelte, C, C++. Each operation receives the language ID explicitly, so it never guesses from content. A language is a row in a table, not code: `ast::lang` holds its grammar and its node tables (`Spec`: which node kinds branch, loop, nest, name a call's callee, are a default arm, hold a function's body), and every operation reads those tables. A language that embeds another (a Svelte component's `<script>`) says so in its `embedded` table, and the operations then run on those regions as the language they name, with the lines of the file (`ast::embedded`).
- One `Parser` per language per thread (tree-sitter parsers are `!Sync`), pooled per thread.
- Per-language node tables map grammar node kinds to the concepts every operation uses: *declaration*, *function body*, *branch*, *loop*, *boolean operator*, *doc comment*, *type declaration*. Supporting a new language means adding a grammar and a table, not new algorithms.

## 2. Operations

### 2.1 `ast.fold_signatures`
Input: `{lang, source, keep_symbols: [name]}`. Output: `{source, folded: [name], tokens_before, tokens_after}`.

Every function or method body whose symbol is not in `keep_symbols` is replaced with `{ /* pruned */ }`, or the language's equivalent (`...` for Python, with indentation preserved). Kept unchanged:

- type declarations, struct fields, interface and trait contracts,
- method receivers and generic parameters,
- doc comments, imports, constants.

Kept symbols keep their bodies verbatim. Typical prompt reduction is 50–80%. The output must parse without `ERROR` nodes.

### 2.2 `ast.last_complete_node`
Input: `{lang, buffer}`. Output: `{offset}` or the error `no_complete_node`.

Used to splice truncated LLM output. It parses the partial buffer and returns the end byte of the last top-level or block-level node that contains no `ERROR` or `MISSING` descendant. The caller keeps `buffer[..offset]`, discards the dangling tail, and asks for a continuation anchored on the preceding lines.

### 2.3 `ast.changed_symbols`
Input: `{lang, source, hunks: [{start_line, end_line}]}`. Output: `[{hunk, symbol, kind, start_line, end_line}]`.

Maps each hunk's line range to the innermost enclosing declaration. Hunks outside any declaration map to the file scope.

### 2.4 `ast.complexity`
Input: `{lang, source}`. Output: `[{symbol, start_line, end_line, cyclomatic, cognitive}]`.

- **Cyclomatic (McCabe):** 1 + the number of decision points: `if`, `else if`, each `case`/match arm except the default, `for`/`while`/`loop`, `catch`, `&&`, `||`, ternary, `?` early returns (Rust).
- **Cognitive (SonarSource rules):**
  - +1 for each break in linear flow (`if`, `else if`, `else`, `switch`, loops, `catch`, `goto`/labelled break, recursion).
  - +nesting depth for nested structures.
  - +1 for each run of like boolean operators.

Gate thresholds used by quality tooling: cyclomatic ≤ 10, cognitive ≤ 15.

### 2.5 `hash.blake3`
Input: `{data}` (UTF-8) or `{data_b64}`. Output: `{hex}`.

Chunk identity (`hash.chunk_id`, input `{path, symbol, content}`) is `blake3(path 0x00 symbol 0x00 content)`: the NUL bytes keep `("a","bc")` and `("ab","c")` apart. Every implementation must produce byte-identical digests. Parity is enforced by shared test vectors in `tests/vectors/blake3.json`.

### 2.6 `tokens.count`
Input: `{model, text}`. Output: `{count, exact}`.

- `exact = true` when a local tokenizer for the model family is available (HuggingFace `tokenizers` files for open-weight models: Qwen, Llama, Mistral, Gemma). **Not implemented yet**: no tokenizer files are bundled, so every count is currently an estimate.
- Otherwise `exact = false`, with `ceil(chars / 4 × 1.15)`. Callers then keep the safety margin or ask the provider's own counting endpoint.

### 2.7 `cfg.slice`
Input: `{lang, sources: [{path, source}], entries: [symbol], direction: "forward"|"backward", depth?}`. Output: `{symbols: [{path, symbol, start_line, end_line}], edges}`.

Builds an intra-project call graph from tree-sitter definitions and call sites (name-resolved within imports and the same package or module). Then it walks forward (callees) or backward (callers) from the entry symbols. The result is the minimal source slice that answers "what does this feature touch". Only source-level slicing is in scope.

### 2.8 `isr.extract`
Input: `{lang, source}`. Output: an ISR document listing types (fields, variants, generics), functions (parameters, return and error types, side effects), control-flow summaries and concurrency primitives.

The ISR is language-neutral JSON used for translation verification and structural comparison. Code generation from the ISR is not part of this repository.

### 2.9 `ast.defs_uses`
Input: `{lang, source, ranges: [{start_line, end_line}]}`. Output: `[{range, defines: [name], uses: [name]}]`.

For each line range of a source file, reports which symbols are defined in the range and which identifiers are used:
- **defines:** names of declarations (functions, methods, types, structs, enums, traits, consts, statics, package-level vars) whose name node lies inside the range.
- **uses:** identifier, type-identifier, and field-identifier references inside the range that are not the name of a declaration in that same range, excluding language keywords and literals.

Both lists are de-duplicated and sorted. Ranges are 1-based and inclusive. Output entries correspond 1:1 to the input ranges in the same order.

`uses` is an over-approximation on purpose: names that are local to the range (parameters, variables declared inside it) and built-in type names are included, because telling them apart needs scope resolution. A caller that builds a dependency graph from it (dendrite-git-rs) gets, at worst, an extra edge that keeps two hunks together; it never misses a real reference.

### 2.10 `ast.component_props`
Input: `{lang, source}`. Output: `{props: [{name, type?, optional, default?, rest, line}]}`.

Extracts the props of UI components from their parse trees for Svelte 5 (`$props()`), Svelte legacy (`export let`), and React function components in TypeScript, TSX, and JavaScript:
- **name:** the prop's name; for renamed properties (`{ a: alias }`), the external name callers pass (`a`).
- **type:** the declared type as written, when available.
- **optional:** true for `name?: T` and for props with a default value.
- **default:** the default value text as written, when present.
- **rest:** true for `...rest` parameter collecting remaining properties.
- **line:** 1-based line number where the prop is declared in the source.

Props declared in destructured parameters and in type annotations/interfaces (`interface Props`, `type Props = {...}`) are merged. Declared types are resolved by name, including intersections (`Base & {...}`) and generics (`Props<T>`, resolved through the name); a cycle of aliases ends instead of looping. For `const Button: FC<Props> = ({ a }) => ...` the type comes from the annotation when the parameter has none. `jsx` is an alias of `javascript`.

### 2.11 `pe.parse`
Input: `{path}` (absolute, or relative to the working directory of the sidecar). Output:
`{machine, subsystem, pe32_plus, entry_point, image_base, sections: [{name, virtual_address, virtual_size, raw_size, flags}], imports: [{dll, functions}], exports, truncated}`.

The one method that reads a file instead of a string from the request; it reads a regular file of at most 256 MiB and nothing else (no FIFO, no directory). PE32 and PE32+ images are read with the bounds-checked parser of the `object` crate, so a damaged or hostile file is an error, never a panic, a hang or an unbounded allocation.
- **Addresses** (`entry_point`, `image_base`, `virtual_address`) are hex strings (`0x140001000`), so 64-bit values survive JSON. `entry_point` is the image base plus the entry RVA; a section's `virtual_address` is an RVA.
- **machine:** `x86`, `x86_64`, `arm`, `arm64`, or the code in hex. **subsystem:** `native`, `gui`, `console`, `posix`, `windows_ce`, `efi_application`, `efi_boot_driver`, `efi_runtime_driver`, `xbox`, or the code in hex.
- **flags:** any of `code`, `initialized_data`, `uninitialized_data`, `execute`, `read`, `write`, `shared`, `discardable`, in that order.
- **imports:** the functions of each DLL in table order; an import by ordinal is `#<ordinal>`. Delay-load imports are not read.
- **exports:** names in ordinal order; an export without a name is `#<ordinal>`, an unused ordinal slot is skipped, a forwarder is listed by its name.
- **Caps** keep the answer small (about 3,000 tokens at most): DLLs, imported functions and exports share one budget of 500 names, spent in that order, so a huge import table can leave no room for exports; a name is cut to 256 bytes; at most 96 sections are listed; an export table of more than 65,536 entries is not read. Whenever a cap cuts something, `truncated` is `true`.
- **A damaged import or export table** does not fail the call: the answer holds what was read before the damage.
- **Errors:** a file that cannot be read, is not a regular file, is larger than 256 MiB, is shorter than a DOS header, has no `MZ` or `PE\0\0` signature, or whose headers or section table point outside the file is `-32602` with `data.kind` `not_pe`.

### 2.12 `bin.functions`
Input: `{path, offset?, min_cyclomatic?}`. Output: `{format, arch, total, offset, next_offset, truncated, functions: [{start, end, size, name, cyclomatic, address, rva, blocks, instructions, partial}]}`.

Lists the functions of an executable image with their cyclomatic complexity, a page at a time. The method name is format-neutral on purpose: `format` says which reader answered, and only `pe` (PE32 and PE32+ on x86 and x86-64) is implemented; an ELF or Mach-O image is `-32602` with `data.kind` `unsupported_format`, and a PE image for another machine (ARM, ARM64) is `unsupported_machine`. The file is read as in `pe.parse` (a regular file of at most 256 MiB).
- **Where functions start:** the `.pdata` table of a PE32+ image (which also gives the exact end; an entry that only chains to another is skipped), the entry point, the exports (named), and the targets of direct calls and of jumps that leave a function (tail calls) found while walking. Without `.pdata` a function ends where its walk ends, so a forward jump into code that nothing names is taken for a branch inside the function and the boundaries are a heuristic. Instructions are decoded with `iced-x86`.
- **Complexity** is `E - N + 2` over the control-flow graph of the function, at least 1, so a straight function is 1 and every conditional branch adds 1. A jump through a register (a jump table) is an exit and is not followed, so a function with a `switch` is undercounted. `blocks` and `instructions` are counted over the instructions reached.
- **Addresses:** `start`, `end` and `rva` are RVAs (`rva` equals `start`) and `address` is the virtual address, all hex strings; `size` is `end - start`. `name` is `null` when the image gives none; names are cut to 64 bytes.
- **Pages:** at most 48 functions in RVA order (under 4,000 tokens even with the longest names). `min_cyclomatic` filters before paging and `total` counts what passes. `next_offset` is where the next page starts, `null` on the last; an `offset` past the end gives an empty page. The analysis of the last image is kept (keyed by path, size and modification time), so reading all the pages costs one analysis.
- **Budgets** stop a hostile or huge image: 20,000 instructions per function, 2,000,000 per image and 200,000 functions; `truncated` is `true` when one was spent. A function whose own walk was cut short has `partial: true` and its `cyclomatic` is a lower bound; a function the image budget left unwalked is not listed.
- **Errors:** as `pe.parse` (`not_pe`), plus `unsupported_format` and `unsupported_machine`. A file cut short inside the code is `not_pe`.

### Source layout

### 2.13 `bin.inspect`

What any file is, in one shape: `{path}` returns `{kind, format, arch?, bits?, endian?, entry?, base?, sections, libraries: [{name, symbols}], exports, files, strings, notes, entropy, truncated}`. The contract is `docs/specs/rea-bin-inspect-contract.md` of the Dendrite repository, and `pe.parse` is its PE-only predecessor. The format comes from the first bytes, never the name: PE, ELF (32 and 64 bit, either byte order), Mach-O (thin, and fat as `fat-macho` with every architecture in `notes.architectures`, described through the first slice of a known architecture) are read with the bounds-checked `object` parsers; any other file, or one that claims a format but cannot be read as one, is `kind` `data`, `format` `unknown` with its `entropy` (Shannon, bits per byte) and `strings`, never an error. Directories, ZIP, ASAR and JS bundles are read as packages (below).

- **Packages and trees (`src/inspect/package/`):** nothing is decompressed and no symbolic link is followed.
  - *Directory* (`source`, `source-tree`): the first four levels, breadth first with names sorted, at most 20,000 entries; `.git`, `target`, `node_modules`, `.venv` and `__pycache__` are named in the `skipped` note, not entered (the packages directly in a `node_modules` are read as dependencies). A symbolic link is a `link` file. Notes `entries`, `languages` (the five commonest extensions) and `skipped`. Libraries are the dependencies of the root `package.json`, `Cargo.toml` and `go.mod` (each read up to 1 MiB) and the packages under `node_modules`.
  - *ZIP* (`package`, `zip`): the central directory, found in the last 64 KiB, ZIP64 followed, at most 100,000 records. File kinds are `manifest`, `native`, `bytecode`, `script`, `source`, `resource`, and the list puts them in that order so a cut budget keeps what an analyst opens first. Notes `package` (`apk`, `aab`, `aar`, `ipa`, `jar` or `zip`, from the entries), `manifest` (the path of the shallowest manifest, not its contents), `entries`, `architectures` (`lib/<abi>/`). An entry claiming gigabytes is listed with that size and never inflated.
  - *ASAR* (`package`, `asar`): the JSON header (at most 16 MiB, nested at most 32 deep, 100,000 entries); notes `integrity` (the hash algorithm when every file has a record, `partial`, `none`), `unpacked`, `entries`, and `name` and `main` from the root `package.json` when it is inside the file and at most 1 MiB. A header that does not parse leaves the file `unknown`.
  - *JS bundle* (`bundle`, `js-bundle`): text (no NUL, 95% printable) that carries a webpack, esbuild, parcel or systemjs runtime, or is named `.js`, `.mjs` or `.cjs`. Notes `bundler`, `minified` (a line over 1,000 characters), `sourcemap`; libraries from `node_modules/` paths and `/*! name 1.2.3` or `@license name 1.2.3` banners; strings are the quoted literals of 6 to 120 characters, best first. Zip and ASAR answers carry no `strings` (their files are listed instead).
- **Notes:** PE `subsystem`; ELF `interpreter`, `rpath`, `soname`; Mach-O `codesign` (`none`, `present`, `adhoc`), `entitlements` (the plist's keys), `architectures`.
- **Libraries:** ELF does not record which library a symbol comes from: a symbol with a GNU version requirement is credited to the library that version names, the others to the only `DT_NEEDED` library when there is one, and otherwise to a last entry named `*`. A Mach-O import with no library (flat namespace) is also under `*`. Names and symbols come from the dynamic tables, so an ELF whose section headers were stripped lists no libraries.
- **Budget:** section names, library names, exports and symbols share about 9,000 characters (strings have 2,000 of their own, or all 9,000 for an unknown file), each entry charged for its text and the JSON around it, so the answer stays under 4,000 tokens; a cap or the budget sets `truncated`. Sections are capped at 96 and strings are searched in the first 8 MiB.
- **Errors:** `-32602` with `data.kind` `unreadable` for a path that does not exist, cannot be read, is neither a regular file nor a readable directory, or is a file larger than 256 MiB.
- **Safety:** nothing is executed; a damaged table keeps what was read before it, every loop has a cap, and tests run every prefix of each fixture and each fixture with a damaged byte.

The syntax analysis lives in `src/ast/` (languages and their node tables, parsing, complexity, folding, last complete node, changed symbols, defs and uses, component props), re-exported at the crate root so `dendrite_core::complexity` and the other paths do not change. `src/rpc.rs` is the JSON-RPC server, `src/pe/` the PE reader (`mod.rs` for `pe.parse`, `functions.rs` and `cfg.rs` for `bin.functions`, `image.rs` for what they share), `src/inspect/` `bin.inspect` (`mod.rs` recognises the format, `pe.rs`, `elf.rs` and `macho.rs` read it, `package/` reads directories, ZIP, ASAR and JS bundles, `image.rs` holds the answer and its budget, `scan.rs` the entropy and strings), `src/hash.rs` and `src/tokens.rs` the rest of the operations.

### 2.14 `extract.tests`
Input: `{lang, source, path}`. Output: `{chunks: [TestChunk]}`; the contract is `proto/test_extract.json`.

The test helpers, fixtures, page objects, step definitions, table builders and specs one file declares, as chunks for the rag-rs test namespaces (`test_rag.index`, DRAG-134). A pure function of the source and its repository-relative `path`; the file is not read. Each chunk has `symbol`, `kind`, `signature` (the declaration up to its body, whitespace collapsed; Rust attributes included, so a step definition keeps its step text), `doc` (the comment right above, markers stripped), `import_path`, `file`, `line_start`, `line_end`, `lang` and `namespace` (specs to `test_specs`, page objects and Playwright fixtures to `e2e_fixtures`, the rest to `test_helpers`).

| Language | Kept |
|---|---|
| Rust | `#[fixture]` fixtures; `#[given]`/`#[when]`/`#[then]` (rstest-bdd) step definitions; `#[rstest]` and `#[test]` specs; `pub fn` in a helper file |
| Go | `TestX`/`BenchmarkX`/`FuzzX` in `_test.go` (not `TestMain`); functions starting with `t.Helper()`; `_test.go` functions returning `[]struct{...}` (table builders); exported functions in a helper file |
| TypeScript, TSX, JavaScript | `x.extend(...)` Playwright fixtures; classes holding a `page: Page` field or constructor parameter (page objects); exported functions in `*.helper.*` files and other helper files; `test('...')`/`it('...')` in `*.spec.*` and `*.test.*` files |

A helper file lies in a helper directory, or its name contains `harness`, `test-utils`, `testUtils`, `test-helpers` or `testing` (case-insensitive) and neither `.spec.` nor `.test.`. Helper directories are `tests/common/`, `tests/support/`, `testkit/`, `testutil/`, `test_utils/`, `helpers/` and `fixtures/`, at the root or below another directory. The import path is the Go package name, the Rust module path (`crate::a::b`, or `common` for `tests/common/mod.rs`) or the TypeScript module path without extension. Other languages yield no chunks. Source: `src/ast/test_extract/` (one classifier per language).

## 3. Protocol

JSON-RPC 2.0, one message per line on stdin/stdout, logs on stderr. `health` returns `{name: "dendrite-core", version, protocol}`, where `protocol` is a semver string; clients refuse a different major version. Method contracts are documented in the RPC implementation and the architecture docs; `proto/test_extract.json` is the JSON Schema of `extract.tests`, which rag-rs consumes. Protocol 1.1.0 added `ast.complexity_batch`: `{files: [{lang, source}]}` returns `{results: [{functions} | {error}]}` in request order, measured on up to one thread per core. Protocol 1.1.1 bounds `ast.changed_symbols`: a request carries at most 10000 hunks (more is refused with -32602), a hunk is clamped to the file, and a hunk that starts past the last line maps to nothing. Protocol 1.2.0 added `ast.component_props`: `{lang, source}` returns `{props: [{name, type?, optional, default?, rest, line}]}`. Protocol 1.3.0 added `pe.parse`: `{path}` returns the headers, sections, imports and exports of a PE image (section 2.11). Protocol 1.4.0 added `bin.functions`: `{path, offset?, min_cyclomatic?}` returns a page of the functions of an executable image with their complexity (section 2.12). Protocol 1.5.0 added `bin.inspect`: `{path}` returns what any file is (section 2.13). Protocol 1.6.0 made `bin.inspect` read directories, ZIP, ASAR and JS bundles. Protocol 1.7.0 added `extract.tests` (section 2.14).

Error codes: `-32700` not JSON, `-32600` no method, `-32601` unknown method, `-32602` invalid params (unknown language, bad base64, a missing field, a file that is not a PE image with `data.kind` `not_pe`, `unsupported_format` or `unsupported_machine`), `-32000` operation error with `data.kind` (`no_complete_node`). Syntax errors never fail an operation: they appear in the tree and each operation works around them. A request without an `id` is a notification and gets no answer.

### 3.1 Status

| Method | State |
|---|---|
| `health`, `ast.complexity`, `ast.fold_signatures`, `ast.last_complete_node`, `ast.changed_symbols`, `ast.defs_uses`, `ast.component_props`, `pe.parse`, `bin.functions`, `bin.inspect`, `extract.tests`, `hash.blake3`, `hash.chunk_id`, `tokens.count` | implemented |
| `cfg.slice`, `isr.extract` | not implemented (DCORE-5 and later); the server answers `-32601` |
| exact `tokens.count` | needs bundled tokenizer files |

### 3.2 Complexity details

Each function of a file is measured once; a nested declaration (Rust `fn` in `fn`, Python `def` in `def`) is its own entry and does not count toward the one around it. Closures are scored with the code around them, one nesting level deeper; a closure bound to a name (`const f = () => ...`) is a function. The default arm of a `match`/`switch` adds no path. `else if` costs one, through its `else`. The crate holds itself to the limits: `tests/self_complexity.rs` fails when any of its own functions is above them.

## 4. Performance and parity targets

- At least 3× faster than the in-process Go providers on the same inputs. **Met for Go complexity (DCORE-13).** Measured on 499 non-test Go files of Dendrite (3.0 MB), Apple silicon with 8 cores, release build, sources already in memory, best of several runs:

  | | time |
  |---|---|
  | Go `go/parser` alone, 1 thread | 54 ms |
  | Go analyzer (`AnalyzeFuncComplexity`), 1 thread | 61 ms |
  | Go analyzer, 8 goroutines | 22 ms |
  | `dendrite-core` through tree-sitter, 1 thread (what `ast.complexity` was) | 302 ms |
  | `dendrite-core` Go fast scan, 1 thread | 8.8 ms (338 MB/s) |
  | the same, `ast.complexity_batch` on 8 threads | 2.0 ms |

  So the sidecar's analysis is 7 times faster than the Go analyzer on one thread and 11 times on all cores. Through the sidecar process, with JSON in and out and a cold process start, 503 single requests take about 19 ms and one batch request about 13 ms, against 61 ms and 22 ms in-process in Go. What is left of those 13 ms is the transport (start, reading, unescaping and writing megabytes of JSON), not the analysis.

  **Why tree-sitter could not get there.** The first measurements had `ast.complexity` 5 times *slower* than Go. Walking the tree cost half of it (kind names compared as strings per node, a cursor per node; fixed by kind ids, `ast::kinds`), but the other half is the parse: tree-sitter is a general GLR parser that builds a full syntax tree with error recovery for any grammar, and `go/parser` is a recursive-descent parser for one language that builds a small tree. That is a per-byte cost of the algorithm, not of the language it is written in, and no tuning of the walk closes it. The Go path therefore does not build a tree: `ast::go` lexes the source and tracks only what the metrics read (branching keywords, braces, `&&`/`||` runs, `else` chains, closures, recursion).

  **How it stays exact.** The scan returns `None` for what it cannot decide from tokens (a generic call of the function itself, a `struct{}` literal in an unusual place, an unterminated literal) and `ast.complexity` then uses the parser. Its answers are checked against the parser's over real code: `DENDRITE_GO_CORPUS=<dir> cargo test --release -- --ignored` compares every valid file under `<dir>`. On the Go standard library (7,342 files) and this repository (937 files) the answers are identical; on the 34,632 files of a Go module cache they are identical except two files in which tree-sitter-go misparses valid Go (`if !a.b { ... }` followed by a bare block is read as a composite literal), where the scan follows Go's own grammar. Less than 0.2% of files fall back to the parser. Other languages are unchanged and still go through tree-sitter.
- Folding and complexity results identical to the Go provider for Go sources (golden tests).
- BLAKE3 digests byte-identical across implementations.

## 5. Consumers

- **dendrite-control** starts `dendrite-core` through its sidecar client and falls back to its in-process Go providers when the binary is missing or incompatible.
- **dendrite-git-rs** uses `ast.changed_symbols` semantics to attach hunks to symbols.
- **dendrite-rag-rs** may adopt the shared parsing layer for retrieval chunking.

See [RESPONSIBILITIES.md](RESPONSIBILITIES.md) for the ownership boundary and ticket map.
