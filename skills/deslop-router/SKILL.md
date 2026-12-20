---
name: deslop-router
description: Route engineering tasks to the right deslop workflow playbook, MCP tool, verification check, and client harness convention.
disable-model-invocation: true
---

# `deslop` Engineering Router

Before editing code, state the concrete goal, identify the minimal set of files impacted, and match the task to a workflow below.

## Playbook Matrix

| Task Type | Mandatory First Check | Workflow Steps |
|---|---|---|
| **Rust design / borrow error** | Run `deslop ai crate-context --write` & `deslop deps` | Read `/rust-metacognition` -> trace Domain -> Design -> Mechanics (never `.clone()` first) -> implement -> `deslop check --strict` |
| **Rust code review** | Run `deslop check --strict` & `deslop ai crate-context` | Read `/rust-review` -> run `fmt`/`clippy`/`test` -> audit Soundness -> Errors -> API -> Idioms -> Docs/Tests -> emit tiered report |
| **Language-to-Rust port** | Capture original behavior / tests first | Read `/rust-port` -> inventory observable behavior & obligations -> port tests first -> design idiomatic Rust API -> verify parity + `PORTING.md` + `deslop gate --strict` |
| **Bug fix** | Write a failing reproduction first (**Able to fail**) | Inspect producer -> transport -> consumer -> reproduce failing test -> minimal root-cause fix -> `deslop check --strict` -> `deslop gate --receipt` |
| **Feature from contract** | Define typed schema/enum in single contract crate first | Add typed contract -> update producers & exhaustive destructurers -> add Able-to-fail parity test -> run `deslop gate` |
| **Refactor / deslop** | Read `/deletion-first-audit` & `/comment-and-prose-hygiene` | Delete dead tests/wrappers/theater -> extract cohesive modules -> verify layering with `deslop dsm` and `deslop check --strict` (ingests `deslopfy` + `deslop-please` when installed) |
| **Wiring audit** | Run `deslop check --lang wire --strict` | Trace HTTP and WebSocket (WS) dispatch, emitted vs. subscribed events, and schema-to-handler parity end-to-end |
| **Formal verification** | Run `/formal-verification` | Build finite-state or invariant model -> prove it catches an injected break -> record covered files & sync commit SHA |
| **Pre-PR ship** | Compare receipts with `deslop inspect --diff <base-receipt.json> <head-receipt.json>` | Commit clean tree -> run `deslop selftest` + `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` -> verify `CLEAN (UNTAINTED)` -> run `/copy-clarity-review` |

## MCP Tool Quick Routing (14 Tools)

- **Health & Setup**: `deslop_doctor`, `deslop_init`, `deslop_hooks_install`, `deslop_ai_sync`, `deslop_rules`
- **Fast Verification**: `deslop_check` (`changed: true`), `deslop_dsm`, `deslop_deps`, `deslop_crate_context`
- **Build Gate & Receipts**: `deslop_gate`, `deslop_inspect`, `deslop_timings`, `deslop_selftest`, `deslop_review_copy`

## Harness Adapter Reference

| Concept | Antigravity | Claude Code | Codex | Cursor |
|---|---|---|---|---|
| Plugin manifest | `.antigravity-plugin/plugin.json` (and root `plugin.json`) | `.claude-plugin/plugin.json` | `.codex-plugin/plugin.json` | `.cursor-plugin/plugin.json` |
| MCP config | `mcp_config.json` / `.agents/mcp_config.json` | `.mcp.json` | `.mcp.json` | `.mcp.json` |
| Lifecycle hooks | `hooks.json` / `.agents/hooks.json` (`PostToolUse` + `Stop`) | `.claude/settings.json` | `.codex/hooks.json` | `.cursor/hooks.json` |
| Rules | `rules/AGENTS.md` + glob `rules/*.md` + `.agents/rules/` | `CLAUDE.md` | `AGENTS.md` | `.cursor/rules/` |
| Explicit-only skill | `disable-model-invocation: true` | `disable-model-invocation: true` | `agents/openai.yaml` (`allow_implicit_invocation: false`) | `disable-model-invocation: true` |
| Subagents | `invoke_subagent` / `agy --agent deslop-verifier` (omit Cursor `model:` slugs) | `Agent` tool (`model` + `effort`) | `spawn_agent` with verbatim agent instructions | `Task` tool |
