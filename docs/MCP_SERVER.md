# MCP Server & Multi-Agent Setup Guide

`deslop` ships an in-process, zero-async stdio **Model Context Protocol (MCP)** server (`deslop mcp`) supporting protocol revisions **`2024-11-05`** and **`2025-06-18`** with bounded `4 MiB` JSON-RPC 2.0 frames, `outputSchema`, `annotations`, and `structuredContent`.

## 1. Quick Registration Across Agents

`deslop mcp install` supports **Claude Code**, **Codex**, **Cursor**, and **Google Antigravity** (alias `agy`):

```bash
# Preview changes across all supported agents
deslop mcp install --provider all --dry-run

# Register with Google Antigravity (global: ~/.gemini/config/mcp_config.json)
deslop mcp install --provider antigravity --scope user

# Register with Google Antigravity (workspace: .agents/mcp_config.json)
deslop mcp install --provider antigravity --scope project

# Register with Cursor (.cursor/mcp.json or ~/.cursor/mcp.json)
deslop mcp install --provider cursor --scope project

# Register with Claude Code or Codex
deslop mcp install --provider claude --scope project
deslop mcp install --provider codex

# Check registration status for all agents + tokensave
deslop mcp status
```

To print ready-to-paste snippets (optionally bundled with `tokensave`):

```bash
deslop mcp print --client all
deslop mcp print --client antigravity --with-tokensave
```

## 2. Exposed MCP Tools (14 Verification, Architecture & Setup Tools)

Mutating setup tools (`deslop_init`, `deslop_hooks_install`) default to dry-run previews (`apply: false`). Waivers (`deslop waive`) remain strictly human-only in the CLI so an agent cannot silently waive its own findings.

| Tool Name | Purpose |
|---|---|
| `deslop_doctor` | Probes local toolchains, `mbx`, `mise`, `deslopfy`, `tokensave`, `anti-slop`, and `RUSTC_WRAPPER` conflicts. |
| `deslop_check` | Runs sub-second `D0` static checks (`changed`, `strict`, `lang`). |
| `deslop_gate` | Runs `D0` + `D1`/`D2` verification gate and returns structured step outcomes + honest receipt. |
| `deslop_inspect` | Inspects a receipt or diffs `base` vs. `head` receipts for regressions. |
| `deslop_deps` | Audits `Cargo.lock` for duplicate versions, git sources, native TLS, and features. |
| `deslop_ai_sync` | Verifies or syncs canonical `ai/` files to plugin and `.agents/` manifests. |
| `deslop_review_copy` | Builds the blind third-party copy-clarity review packet. |
| `deslop_selftest` | Runs planted-defect self-verification proving rules catch real bugs. |
| `deslop_crate_context` | Emits offline project crate context or inspects a cached `$CARGO_HOME` crate's `pub` API. |
| `deslop_dsm` | Renders the workspace Dependency Structure Matrix (DSM), crate coupling metrics, and upper-triangular DAG violations. |
| `deslop_timings` | Parses `cargo build --timings` HTML reports to rank slowest crates and duplicate versions. |
| `deslop_rules` | Searches/lists the deterministic rule catalog by language or keyword with exact rule IDs and fixes. |
| `deslop_init` | Previews (dry-run by default) or applies starter guardrails, `mise.mbx.toml`, and project config. |
| `deslop_hooks_install` | Previews (dry-run by default) or installs verification hooks for Claude Code, Codex, Cursor, Antigravity, Git, or all clients. |

## 3. Guided MCP Prompts (5 Prompts)

Clients supporting `prompts/list` and `prompts/get` can invoke:

1. `rust_metacognition` — 3-layer Rust architecture & ownership reasoning rubric.
2. `rust_review` — Deep Rust code review checklist grounded in `deslop` invariants.
3. `rust_port` — Safe idiomatic porting playbook for migrating code to Rust.
4. `deletion_first_audit` — Simplification and dead-code removal audit.
5. `copy_clarity_review` — Independent blind review of CLI/diagnostic/error copy.

## 4. Pairing with `tokensave`

Run `deslop mcp print --client all --with-tokensave` to wire both servers side by side:
- **`tokensave`** handles symbol lookup, call-graph impact, and semantic search over `.tokensave/`.
- **`deslop`** handles deterministic verification, architecture boundaries, and honest receipts.
