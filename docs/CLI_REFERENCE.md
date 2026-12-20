# CLI & Configuration Reference

`deslop` uses a strict, self-explanatory CLI powered by `usage-rs`. Every command follows consistent exit-code conventions and supports `--help`.

## Global Exit Codes

| Exit Code | Meaning |
|---|---|
| `0` | Success (clean check/gate, zero regressions in `inspect --diff`, or zero drift in `ai sync --check`). |
| `1` | Usage error (unknown flag, invalid phase/argument, trivial waiver reason, or unreadable/missing file). |
| `2` | Verification failure (static findings, failed gate step, tainted receipt under `--require-untainted`, receipt regression in `inspect --diff`, DSM violation, or `ai sync --check` drift). |

---

## Commands

### `deslop doctor`
Diagnose local toolchains, compiler-cache conflicts, and companion integrations (`init` phase).

```bash
deslop doctor [--cwd <dir>] [--json]
```

Checks Rust (`rustc`, `cargo`, `rustfmt`, `clippy`, `cargo-deny`, `cargo-shear`/`machete`, `deslop-please`, `cargo-deslopfy`, `rust-analyzer`, `mbx`/`mr-boxington` build cache (`mbx doctor`), `kache`/`sccache`/worktree conflicts, `RUSTC_WRAPPER`), `tokensave`, `anti-slop`, Go (`go`, `golangci-lint`, `go-arch-lint`, `govulncheck`), and TypeScript (`bun`, `node`, `tsc`, `oxlint`, `biome`, `knip`).

---

### `deslop init`
Preview or atomically write starter guardrails (`clippy.toml`, `deny.toml`, `deslop.toml`, and git hooks).

```bash
deslop init [--dry-run | --apply] [--cwd <dir>] [--json]
```

Defaults to `--dry-run`. Existing files are never overwritten.

---

### `deslop check`
Run sub-second `D0` static checks without invoking a compiler or AI (`pre-commit` phase).

```bash
deslop check [--changed] [--strict] [--lang rust|go|typescript|ts|wire] \
             [--format human|json|sarif|github] [--json | --sarif | --github] \
             [--cwd <dir>]
```

- `--changed`: Scan only git-modified and untracked files (plus workspace manifests).
- `--strict`: Treat warnings as failing exit code `2`.
- `--format sarif` / `--sarif`: Emit SARIF 2.1.0 for GitHub Code Scanning and IDE integrations.
- `--format github` / `--github`: Emit GitHub Actions `::error`/`::warning` annotations.

---

### `deslop gate`
Run `D0` static checks + `D1`/`D2` compiler/toolchain verification and emit an auditable receipt (`post-build` / `pre-pr` phase).

```bash
deslop gate [--phase pre-commit|post-build|pre-pr] [--strict] [--require-untainted] \
            [--fail-fast] [--skip <step1,step2>] [--receipt [path]] \
            [--lang rust|go|typescript|ts|wire] [--cwd <dir>] [--json]
```

- `--require-untainted`: Fail (`exit 2`) if the receipt is `TAINTED` (dirty git tree, active/expired waivers, skipped steps, missing optional tools, or unverified `unsafe`).
- `--skip <csv>`: Explicitly skip named steps (e.g., `--skip rust_deslopfy,rust_deny`); always marks the receipt `TAINTED`.
- `--receipt [path]`: Write receipt JSON atomically (defaults to `.deslop/receipt.json`).

---

### `deslop inspect`
Inspect a single receipt or diff a base receipt against a PR head receipt (`pre-pr` phase).

```bash
deslop inspect [path] [--cwd <dir>] [--json]
deslop inspect --diff <base-receipt.json> <head-receipt.json> [--cwd <dir>] [--json]
```

In `--diff` mode, exits `2` on any regression: failing steps, clean→tainted flip, shrinking test counts, rising ignored tests, new waivers/suppressions, new `unsafe`/FFI/asm, or new static findings.

---

### `deslop waive`
Record a human-authored, justified exception in `.deslop/waivers.json`.

```bash
deslop waive <RULE_ID> --reason "<technical justification >= 12 chars>" \
             [--file <relpath>] [--expires <YYYY-MM-DD>] [--cwd <dir>] [--json]
```

Trivial or placeholder reasons (`"fix"`, `"todo"`, `"temporary workaround"`) are rejected with exit code `1`. Active waivers taint receipts until resolved.

---

### `deslop deps`
Analyze `Cargo.lock` and workspace `Cargo.toml` manifests for duplicate crate versions, git dependencies, native-TLS crates, and declared features.

```bash
deslop deps [--cwd <dir>] [--json]
```

---

### `deslop dsm`
Render the workspace Dependency Structure Matrix (DSM) and enforce strictly lower-triangular `crate_order`.

```bash
deslop dsm [--cwd <dir>] [--json]
```

Exits `2` if any upper-triangular or cyclic crate dependency exists.

---

### `deslop timings`
Rank slowest crates and duplicate builds from `cargo build --timings` HTML reports.

```bash
deslop timings [--file <path>] [--cwd <dir>] [--json]
```

---

### `deslop selftest`
Plant real broken and clean fixtures in a scratch directory to prove every `deslop` rule and receipt regression guard catches real defects without false positives.

```bash
deslop selftest [--keep] [--json]
```

---

### `deslop ai`
Sync multi-agent harness files, inspect crate APIs offline, or build a blind copy-clarity review packet.

```bash
deslop ai sync [--check] [--out <dir> | --cwd <dir>] [--json]
deslop ai crate-context [--crate <name>] [--write] [--cwd <dir>] [--json]
deslop ai review-copy [--json]
```

---

### `deslop mcp`
Run the stdio JSON-RPC 2.0 MCP server or manage client registrations across Claude Code, Codex, Cursor, and Google Antigravity.

```bash
deslop mcp [serve]
deslop mcp print [--client claude|codex|cursor|antigravity|all] [--with-tokensave]
deslop mcp status [--json]
deslop mcp install --provider claude|codex|antigravity|all [--scope user|project|local] [--dry-run] [--json]
deslop mcp uninstall --provider claude|codex|antigravity|all [--scope user|project|local] [--dry-run] [--json]
```

---

### `deslop completions` & `deslop spec`
Powered by `usage-rs`:

```bash
deslop completions <bash|zsh|fish|powershell|elvish>
deslop spec
```

---

## `deslop.toml` Configuration Reference

Place `deslop.toml` at the repository root to configure file-size budgets, crate/module layering, exclusions, and custom static rules:

```toml
# Maximum lines per production source file (global default + per-language overrides)
max_prod_file_lines = 500

[max_prod_file_lines_by_lang]
rust = 500
go = 600
ts = 450

# Additional directory names excluded from D0 scanning
exclude_dirs = ["generated", "vendor"]

# Strictly lower-triangular Rust workspace crate order (enforced by CORE_BOUNDARY_DAG & `deslop dsm`)
crate_order = [
  "core-contract",
  "core-io",
  "pack-rust",
  "cli-app",
]

# Optional TypeScript module layer ordering (enforced by TS_LAYER_BOUNDARY)
ts_layer_order = ["domain", "services", "ui"]

# Optional workspace-relative TLA+ specs for `ts_tla` D2 verification
ts_tla_specs = ["specs/protocol.tla.ts"]

# Optional custom static regex rules
[[custom_rules]]
id = "CUSTOM_NO_PRINTLN"
severity = "warning"
pattern = "println!\\("
message = "Use structured tracing macros instead of println! in production code."
fix = "Replace println! with tracing::info! or tracing::debug!."
```
