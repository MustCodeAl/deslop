# D0 Static Rules Catalog & Waiver Governance

`deslop check` runs **91 deterministic `D0` static rules** in under 500ms without invoking a compiler or an LLM. Every rule outputs **What failed**, **Why it matters**, and **Exact Fix instructions**.

## 1. How AST + Lexical Hybrid Scanning Works

- **Rust (`pack-rust`)**: Parses `.rs` files once via `syn::parse_file` (with `proc-macro2` span locations) for region-aware checks (`#[cfg(test)]`, `impl Drop`), multi-line signatures, async lock-across-`.await`, and bounded container-macro descent (`cfg_if!`, `select!`, `join!`).
- **Go (`pack-go`)**: Parses `.go` files via `tree-sitter-go` for scope-accurate loop/closure checks (`defer`/`time.After` in loops), HTTP handlers, goroutine UI mutations, and `.go-arch-lint.yml` v3 import boundaries.
- **TypeScript (`pack-ts`)**: Parses `.ts`/`.tsx` files via `oxc_parser` for `any`, double-cast laundering, async-without-await, voided promises, and `ts_layer_order` module boundaries.
- **Automatic Fallback**: If a file has incomplete edits or syntax errors, the pack transparently falls back to its line-oriented lexical scanner so `D0` never crashes mid-edit.

## 2. Rule Families

### `CORE_*` (11 Universal Rules)
Enforced across all languages, manifests, and workflows:
- Hardcoded secrets, tokens, and private keys.
- Anti-cheat suppression comments without technical justification.
- Oversized production source files (`max_prod_file_lines` and `max_prod_file_lines_by_lang`).
- Strict lower-triangular crate & module dependency DAG (`CORE_BOUNDARY_DAG` via `crate_order` / `layer_order`).
- Expired or invalid waivers (`CORE_EXPIRED_WAIVER`).
- GitHub Actions template injection, overly broad workflow permissions, and macOS tarball hazards.

### `RUST_*` (47 Flagship Rust Rules)
- **Panic & crash safety**: `RUST_PROD_UNWRAP`, `panic!`/`todo!`/`unimplemented!` in production, panics inside `impl Drop`, poisoned lock `.into_inner()`, UTF-8 byte-slice indexing, `RUST_CHECK_THEN_UNWRAP`.
- **Async & concurrency**: Holding mutex/RwLock guards across `.await`, blocking filesystem/sleep I/O in `async fn`, unread child-process pipes, `RUST_STATIC_MUT`, `RUST_RC_IN_PUBLIC_API`.
- **Security & resource bounds**: `reqwest` clients without timeouts, unbounded `to_bytes` reads, unbounded decompression, SQLite deferred write transactions, undocumented `unsafe` blocks, `RUST_UNSAFE_FN_NO_SAFETY_DOC`, `mem::forget`.
- **Lint, BeautifulRust & API hygiene**: `#![deny(warnings)]`, `#[allow(...)]` instead of `#[expect(...)]`, `&String`/`&Vec`/`&Box` parameters, `RUST_PUBLIC_GET_PREFIX`, `RUST_PUBLIC_WEAK_ERROR`, `RUST_BOX_DYN_ANY`, `RUST_LOSSY_MAP_ERR`, wildcard glob imports, bare `#[ignore]` without tracking reason, excessive clone density.

### `GO_*` (18 Go Rules)
- Error handling & panics: `GO_IGNORED_ERROR`, `GO_PROD_PANIC`, `GO_OS_EXIT_IN_LIB`, `GO_ERRORF_NO_WRAP`, `GO_SILENT_RECOVER`.
- Concurrency & leaks: `GO_DEFER_IN_LOOP`, `GO_TIME_AFTER_IN_LOOP`, `GO_TICKER_NO_STOP`, `GO_UNREAD_CMD_PIPE`, `GO_BG_CONTEXT_IN_HANDLER`, background goroutine UI mutations, and render-body signal writes.
- HTTP, exec & SQL safety: `GO_HTTP_DEFAULT_CLIENT`, `GO_HTTP_CLIENT_NO_TIMEOUT`, `GO_UNBOUNDED_HTTP_READ`, `GO_UNBOUNDED_EXEC_COMMAND`, `GO_SQL_STRING_CONCAT`.
- Architecture: Root and nested monorepo `.go-arch-lint.yml` v3 import-boundary checks.

### `TS_*` (11 TypeScript Rules)
- Type safety: `TS_EXPLICIT_ANY`, double-cast `as unknown as` laundering, unjustified `@ts-ignore`/`@ts-expect-error`/`eslint-disable` suppressions.
- Async & runtime pitfalls: `TS_EMPTY_CATCH`, `TS_ASYNC_NO_AWAIT`, `TS_VOIDED_PROMISE`, `TS_JSON_DEEP_CLONE`, `TS_SORT_NO_COMPARATOR`, `TS_CONSOLE_IN_PROD`, `TS_HARDCODED_FALLBACK_SECRET`.
- Architecture: `ts_layer_order` module boundary enforcement.

### `WIRE_*` (4 Cross-Language Contract Rules)
- `WIRE_EXHAUSTIVE_DESTRUCTURE`: Flags partial payload destructuring across backend↔frontend boundaries.
- `WIRE_STRINGLY_JSON_SCRAPE`: Catches ad-hoc string scraping of serialized JSON responses.
- `WIRE_RAW_RPC_CALL`: Flags untyped raw RPC string invocations bypassing generated clients.
- `WIRE_ORPHAN_EVENT_TOPIC`: Detects frontend event listeners whose topic is never emitted by the backend.

## 3. Custom Rules (`[[custom_rules]]`)

Add repository-specific regex guardrails in `deslop.toml`:

```toml
[[custom_rules]]
id = "CUSTOM_NO_RAW_SQL"
severity = "error"
pattern = "format!\\(\"SELECT "
message = "Never interpolate SQL queries with format!()."
fix = "Use parameterized bind placeholders instead."
```

## 4. Human-Only Waivers (`deslop waive`)

When a static finding has a genuine, verifiable technical invariant:

```bash
deslop waive RUST_CLONE_DENSITY \
  --file crates/parser/src/state.rs \
  --expires 2027-06-01 \
  --reason "Parser backtrack snapshots require owned token buffer until arena refactor lands"
```

- Reasons under 12 characters or placeholders (`"fix"`, `"todo"`, `"temporary workaround"`) are rejected (`exit 1`).
- Active waivers are recorded in `.deslop/waivers.json` and mark verification receipts `TAINTED` until resolved.
- Waivers are intentionally **human-only** in the CLI and are not exposed as MCP tools.
