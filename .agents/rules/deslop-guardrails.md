---
trigger: always_on
description: "Enforce deslop verification honesty, fast static checks, swarm/subagent hygiene, tokensave code-graph exploration, and human-only waivers."
---

# `deslop` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning directories with repeated grep/glob/file reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight and accurate.
2. **Verify after every edit**: Run `deslop check --changed --strict` (or call the `deslop_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` (or `deslop_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Subagent, swarm & workflow coordination**: Parallel subagents and swarm workers should use read-only MCP checks (`deslop_check`, `deslop_dsm`, `deslop_deps`, `deslop_crate_context`) or delegate to `deslop-verifier`; run the final `deslop gate --receipt` once in the orchestrator after edits merge.
5. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `deslop waive`.
6. **Fast Rust builds across worktrees**: In multi-worktree or swarm Rust sessions, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed for UI, copy, accessibility, or comment tasks alongside `DESIGN.md`, pair its Delivery Gate with a clean `deslop` verification receipt.
