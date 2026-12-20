# Getting Started with `deslop`

This guide walks through installing `deslop`, configuring recommended companion tools (`mr-boxington`, `deslopfy`, `tokensave`, and `anti-slop`), onboarding a repository, and wiring local git hooks and CI.

## 1. Prerequisites & Installation

`deslop` requires **Rust 1.100.1 or newer** (aligned with `edition = "2024"`, `rustfmt.toml` `style_edition = "2024"`, the stabilized `std::alloc::Allocator` API, and `usage-rs` v7.6). `rust-toolchain.toml` pins `1.100.1` with `rustfmt` and `clippy` automatically when using `rustup`.

```bash
# Install from a local checkout
cargo install --path crates/cli-app

# Verify installation and version
deslop --version
```

### Optional Shell Completions

Because `deslop` is built on `usage-rs`, you can generate native shell completions immediately:

```bash
# Zsh
mkdir -p ~/.zfunc
deslop completions zsh > ~/.zfunc/_deslop

# Bash
deslop completions bash > ~/.local/share/bash-completion/completions/deslop

# Fish
deslop completions fish > ~/.config/fish/completions/deslop.fish
```

## 2. Recommended Companion Toolchain

Install the companion tools that supercharge `deslop`'s D1 gate, Rust build caching, and AI agent workflows:

```bash
# 1. Shared Rust build cache via mr-boxington (mbx)
cargo install mbx --locked && mbx setup && mbx doctor

# 2. Deterministic AI-slop Rust linter (runs in D1 as `rust_deslopfy`)
cargo install deslopfy --locked

# 3. Local semantic code-graph CLI & MCP server for AI agents
cargo install tokensave

# 4. AI UI, copy, accessibility & comment slop filter (pairs with DESIGN.md)
npx antislop-ai

# 5. Core Rust D1 audit tools
cargo install cargo-deny cargo-shear cargo-nextest --locked
```

See [`docs/INTEGRATIONS.md`](INTEGRATIONS.md) for detailed configuration options (including optional `mise` integration) and troubleshooting.

## 3. Onboard a Repository

Run these commands from the root of your target repository:

```bash
# Step 1: Check installed toolchains, mbx build cache, deslopfy, tokensave, and anti-slop
deslop doctor

# Step 2: Preview starter files before modifying disk
deslop init

# Step 3: Write starter guardrails, clippy.toml, deny.toml, and hooks
deslop init --apply
```

`deslop init --apply` only writes missing files and uses atomic writes so existing configs are never clobbered.

## 4. Daily Verification Workflow

### Fast Pre-Commit Static Audit (`D0`)

Runs in under 500ms without invoking the compiler or any LLM:

```bash
# Scan only files changed or untracked in git
deslop check --changed --strict

# Scan the entire workspace
deslop check --strict
```

### Full Post-Build Gate & Honest Receipt (`D0` + `D1`)

Runs static checks plus formatter, Clippy, tests, `cargo-deny`, `cargo-shear`, `deslop-please`, `cargo-deslopfy`, and language-pack linters, writing an auditable receipt:

```bash
deslop gate --phase post-build --strict --receipt .deslop/receipt.json
```

If any optional tool is missing, any step is skipped, any waiver is active, or the git working tree has uncommitted edits, the receipt is marked `TAINTED` so shortcuts cannot masquerade as a clean pass.

### Pre-PR Regression Diff (`pre-pr`)

Capture a receipt on your base branch (`main`), then compare your feature branch receipt before opening or merging a PR:

```bash
# On base branch
deslop gate --phase post-build --receipt base-receipt.json

# On feature branch
deslop gate --phase pre-pr --receipt head-receipt.json
deslop inspect --diff base-receipt.json head-receipt.json
```

`deslop inspect --diff` exits `2` if head turns tainted, drops passing test counts, adds `#[ignore]` tests, increases waivers/suppressions, introduces new `unsafe`/FFI/asm, or adds static findings.

## 5. Wire Git Hooks

To enforce `deslop` automatically on every commit and push:

```bash
git config core.hooksPath .githooks
```

- **`pre-commit`**: Runs `deslop check --strict`.
- **`pre-push`**: Runs `deslop gate --phase post-build --strict --require-untainted`.

## 6. Wire AI Agent Harnesses & MCP

Sync the canonical `ai/` rules, skills, and reviewer agents to Antigravity, Claude Code, Codex, and Cursor, and register the MCP server:

```bash
# Generate plugin manifests, .agents/ rules & discovery files, skills/, and agents/
deslop ai sync

# Register MCP server (preview first with --dry-run)
deslop mcp install --provider all --dry-run
deslop mcp install --provider antigravity --scope project

# Check registration & companion tokensave status
deslop mcp status
```

For Google Antigravity-specific rules, discovery manifests, and policy allowlists, see [`docs/ANTIGRAVITY.md`](ANTIGRAVITY.md).

## 7. CI Integration (GitHub Actions)

Use `--format github` for inline PR annotations or `--format sarif` for GitHub Code Scanning:

```yaml
- name: Run deslop static audit
  run: deslop check --strict --format github

- name: Verify AI harness sync
  run: deslop ai sync --check

- name: Run full verification gate
  run: deslop gate --phase pre-pr --strict --require-untainted --receipt .deslop/receipt.json
```
