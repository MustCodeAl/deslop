# `deslop`

A lean, high-performance Rust engineering harness that stops AI-generated code slop, architectural drift, security hazards, and dishonest verification across **Rust**, **Go**, **TypeScript**, and cross-language backend↔frontend contracts.

## What Makes It Different

1. **Lean, Evidence-Based Dependencies & Pure Safe Rust**: Uses only audited permissive crates with measurable correctness or speed wins (including [`usage-rs`](https://usage.jdx.dev/rust/) for declarative CLI parsing, shell completions, and portable Usage KDL specs), keeps our own codebase `#![forbid(unsafe_code)]`, enforces a strict lower-triangular crate DSM, targets Rust **1.100.1+** (`edition = "2024"`, `style_edition = "2024"`, pinned via `rust-toolchain.toml`), uses `mimalloc` + the stabilized `std::alloc::Allocator` API and thread-local `oxc_allocator` arenas for fast scanning, and compiles cleanly with ThinLTO.
2. **Four Verification Layers**:
   - **`D0` (Pure Static, sub-second / `< 500ms`, zero compiler or AI)**: 91 deterministic rules across `CORE_*` (11), `RUST_*` (47), `GO_*` (18, including root & nested monorepo `.go-arch-lint.yml` v3 checks, background UI mutations & render-body signal writes), `TS_*` (11), and `WIRE_*` (4), plus GitHub Actions template-injection/permission/macOS-tarball audits, BeautifulRust (`rust-best-practices` / `rust-review` / `rust-port`) AST checks, Rust UTF-8 byte-slice, HTTP client timeout, unbounded `to_bytes` & AST regex guards, TS double-cast & `ts_layer_order` boundaries, `[[custom_rules]]`, per-language `max_prod_file_lines_by_lang`, and strict `deslop.toml` crate-layer boundaries.
   - **`D1` (Compiler & Toolchain)**: Integrates feature-aligned `cargo fmt`/`clippy`/`test`/`nextest`/`doc` (`RUSTDOCFLAGS=-D warnings`)/`cargo-deny`/`cargo-shear` (`cargo-machete` fallback)/`deslop-please`/`cargo-deslopfy`/`cargo-semver-checks`, `gofmt`/`go vet`/`mygo vet`/`go test -race`/`golangci-lint`/`deadcode`/`go-arch-lint`/`govulncheck`/`capslock`, `zizmor`, and `tsc`/`oxlint`/`biome`/`eslint`/`knip`.
   - **`D2` (Runtime & Formal)**: Bounded resource limits, race tests, `nilaway` (`PrePr`), target-triggered `rust_kani` (`#[kani::proof]`) and `ts_tla` (`tla-ts` over `*.tla.{ts,tsx,mts,js,mjs}`, `*.tla`+`.cfg`, or workspace-relative `ts_tla_specs` in `deslop.toml`, honoring `exclude_dirs` and failing loudly on missing paths), `deslop selftest` live planted-defect verification, and **Able-to-fail** (proven to fail loudly on a real broken example before trusting a pass) formal/invariant checks with sync-commit drift tracking.
   - **`A1` (AI Cognitive & Copy Clarity)**: Concise engineering principles, 3-layer Rust metacognition & review/port playbooks, offline crate-context generation (`deslop ai crate-context`), deletion-first audits, blinded evaluation hygiene, multi-harness plugin generation (10 skills + Google Antigravity `.agents/` rules & discovery manifests), and an independent third-party `copy-clarity-reviewer` subagent.
3. **First-Class Toolchain & Agent Integrations**:
   - **[`deslopfy`](https://github.com/Miki000000/deslopfy)**: Integrated as the `rust_deslopfy` D1 gate step (`cargo deslopfy`), probed in `deslop doctor`, and recorded in verification receipt provenance.
   - **[`mr-boxington` (`mbx`)](https://mr-boxington.jdx.dev/setup) & [`mise`](https://mise.jdx.dev)**: Shared Cargo build-cache integration across worktrees, projects, and CI (`mbx doctor` health probe, `RUSTC_WRAPPER` conflict detection, receipt provenance) plus `mise` toolchain & optional `mr_boxington = true` detection in `deslop doctor`.
   - **[`tokensave`](https://github.com/tokensave-dev/tokensave-cli)**: Semantic code-graph MCP & CLI companion—`.tokensave/` is skipped by the D0 scanner, probed in `deslop doctor`, shown in `deslop mcp status`, and bundled via `deslop mcp print --with-tokensave`.
   - **[`anti-slop`](https://github.com/miqdadbadjuber/anti-slop)**: A1 UI, copywriting, accessibility, mobile-layout, and code-comment slop filter (`npx antislop-ai` / `agy plugin install`)—probed in `deslop doctor` (including `DESIGN.md` check) and paired in Antigravity guardrails.
   - **[`usage-rs`](https://usage.jdx.dev/rust/)**: Declarative typed CLI parsing with strict unknown-flag rejection, built-in shell completions (`deslop completions <shell>`), and portable Usage KDL spec export (`deslop spec`).
4. **Honest Verification Receipts & Capability Guard**: Missing optional tools mark the run `DEGRADED` and mark `.deslop/receipt.json` `TAINTED`. Active waivers, expired waivers, uncommitted git trees, and unverified `unsafe` blocks also taint the receipt, while static runtime capability surfaces (`exec`, `network`, `ffi_cgo`, `dynamic_eval`) catch unexpected capability creep in `deslop inspect --diff`.
5. **Self-Explanatory Copy & Terminal-Native Styling**: Every rule, error, CLI help page, and receipt prints **What failed**, **Why it matters**, and **Exact Fix instructions**, styled with standard 16-color ANSI codes that inherit your terminal's own color theme (respecting `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, and TTY detection).

## Quickstart

```bash
# Install the CLI binary (requires Rust 1.100.1+; or build with `cargo build --release`)
cargo install --path crates/cli-app

# 1. Diagnose local tools, mbx build cache, deslopfy, tokensave, and anti-slop (phase: init)
deslop doctor

# 2. Preview and initialize starter configs & hooks (phase: init)
deslop init
deslop init --apply

# 3. Run sub-second static checks on every edit/commit (phase: pre-commit)
deslop check --changed --strict

# 4. Run full verification gate and record an honest receipt (phase: post-build)
deslop gate --phase post-build --strict --receipt .deslop/receipt.json

# 5. Run live planted-defect selftest to prove the harness catches real bugs
deslop selftest

# 6. Diff a PR head receipt against a receipt captured on your base branch (phase: pre-pr)
# (First capture `base-receipt.json` on main/base with: deslop gate --receipt base-receipt.json)
deslop inspect --diff base-receipt.json .deslop/receipt.json

# 7. Generate shell completions or export the Usage KDL spec
deslop completions zsh > ~/.zfunc/_deslop
deslop spec > deslop.usage.kdl
```

## AI Agent Harness & MCP Integration (Antigravity / Claude Code / Codex / Cursor)

Canonical principles, skills, and reviewer agents live in `ai/`. Sync manifests and multi-harness plugin files deterministically, inspect local crate APIs offline, and connect the MCP server (9 read/verify tools + 5 guided prompts; waivers stay human-only in the CLI):

```bash
deslop ai sync                                        # generate plugin.json, .claude-plugin/, .cursor-plugin/, .agents/, skills/, agents/
deslop ai sync --check                                # verify zero drift in CI
deslop ai crate-context --write                       # emit edition, MSRV, dependencies & ecosystem guidance to .deslop/crate-context.md
deslop ai crate-context --crate serde                 # inspect real pub API & features offline from workspace or $CARGO_HOME
deslop mcp print --client all                         # print exact stdio MCP config snippets for Claude, Codex, Cursor & Antigravity
deslop mcp print --client antigravity --with-tokensave
deslop mcp install --provider antigravity --scope project --dry-run
deslop mcp install --provider all --dry-run
deslop mcp status                                     # inspect registered providers + tokensave status
deslop mcp                                            # run the Model Context Protocol (MCP) server over stdio JSON-RPC 2.0
```

## Documentation

| Guide | What It Covers |
|---|---|
| [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md) | End-to-end onboarding: installation, `mbx`, `deslopfy`, `tokensave`, `anti-slop`, `doctor`/`init`/`check`/`gate`/`inspect`, git hooks, and CI setup. |
| [`docs/INTEGRATIONS.md`](docs/INTEGRATIONS.md) | Deep-dive configuration and diagnostics for `deslopfy`, `mr-boxington` (`mbx`), `tokensave`, `anti-slop`, and `usage-rs`. |
| [`docs/ANTIGRAVITY.md`](docs/ANTIGRAVITY.md) | Dedicated Google Antigravity guide: `.agents/rules/`, `.agents/skills.json`, `.agents/agents.json`, `~/.gemini/config/mcp_config.json`, `agy mcp`, policy allowlists, and pairing with `tokensave`. |
| [`docs/CLI_REFERENCE.md`](docs/CLI_REFERENCE.md) | Complete command-by-command reference, flags, exit codes (`0`/`1`/`2`), output formats, and `deslop.toml` configuration schema. |
| [`docs/RULES_CATALOG.md`](docs/RULES_CATALOG.md) | Complete D0 static rules catalog (`CORE_*`, `RUST_*`, `GO_*`, `TS_*`, `WIRE_*`), AST/lexical hybrid scanning, `[[custom_rules]]`, and human-only waivers. |
| [`docs/MCP_SERVER.md`](docs/MCP_SERVER.md) | Stdio MCP server guide: all 9 `deslop_*` tools, 5 prompts, `deslop mcp install` for Antigravity/Claude/Codex/Cursor, and `tokensave` pairing. |
| [`docs/RECEIPTS_AND_CI.md`](docs/RECEIPTS_AND_CI.md) | Verification receipts, `TAINTED` triggers, `inspect --diff` regression blocking, GitHub Actions & SARIF recipes, and terminal-native styling. |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Four verification layers, lower-triangular 13-crate DSM (`crate_order`), dependency policy, and foundational invariants. |

## Developing `deslop` itself

Run this once after cloning to enforce dogfooded git hooks:

```bash
git config core.hooksPath .githooks
```

- `pre-commit`: runs `deslop check --strict` before every commit.
- `pre-push`: runs `deslop gate --phase post-build --strict --require-untainted` and refuses to push unless the receipt is `CLEAN (UNTAINTED)`.
