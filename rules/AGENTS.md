# `deslop` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning large directories with repeated reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight.
2. **Verify after every edit**: Run `deslop check --changed --strict` (or call the `deslop_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` (or `deslop_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `deslop waive`.
5. **Subagents, swarms & dynamic workflows**: Keep parallel subagent/swarm workers read-only for receipts (use `deslop_check`, `deslop_dsm`, `deslop_deps`, `deslop_crate_context`, or delegate to `deslop-verifier`). Run `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` once in the orchestrator after worker edits land.
6. **Fast multi-worktree Rust builds**: In parallel Rust worktrees or swarms, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed alongside `DESIGN.md`, pair its Delivery Gate with a clean `deslop` receipt.
