# Google Antigravity Integration Guide

`deslop` ships a native, Marketplace-ready **Google Antigravity** plugin covering `.antigravity-plugin/plugin.json`, `assets/logo.svg`, `mcp_config.json`, lifecycle `hooks.json` + `./scripts/antigravity-hook.sh`, always-on + glob-scoped `rules/`, custom subagents (`deslop-verifier`, `copy-clarity-reviewer`), 10 synced skills, and swarm/dynamic-workflow hygiene.

## 1. Quick Install & Local Validation (`agy plugin`)

Validate the plugin locally with Antigravity's official validator and install it directly from your clone:

```bash
# Validate manifest, MCP server, hooks, rules, agents, and skills
agy plugin validate .

# Install the local plugin into your Antigravity profile
agy plugin install .

# List discovered plugin components and agents
agy plugin list
agy agents

# Start a dedicated read-only verification session
agy --agent deslop-verifier
```

## 2. What `deslop ai sync` Generates for Antigravity

Running `deslop ai sync` deterministically generates and drift-checks every Antigravity plugin and workspace file from canonical `ai/` sources:

| Generated File | Purpose in Antigravity |
|---|---|
| `.antigravity-plugin/plugin.json` (and root `plugin.json`) | Native Antigravity manifest (`$schema: https://antigravity.google/schemas/v1/plugin.json`) with `displayName`, `logo`, and 3 clickable `suggestedPrompts`. |
| `ui/deslop-dashboard.html` | Self-contained interactive HTML dashboard UI (dark/light adaptive, Antigravity MCP App `postMessage` bridge, drag-and-drop JSON/receipt viewer, and one-click Python batch-fix script generator). |
| `assets/logo.svg` | 128×128 high-contrast square SVG icon legible on both Light and Dark themes. |
| `mcp_config.json` | Native plugin MCP server definition (`deslop mcp`, 14 read/verify tools). |
| `hooks.json` + `scripts/antigravity-hook.sh` | Lifecycle hooks (`SessionStart` crate-context hint, `PostToolUse` fast changed-file check, `Stop` strict verification gate returning `{"decision":"continue","reason":"..."}` on failure). |
| `rules/AGENTS.md` | Always-on plugin rule enforcing verification honesty, swarm/subagent read-only hygiene, `mbx` builds, and human-only waivers. |
| `rules/rust-guardrails.md` | Glob-scoped rule (`**/*.rs, **/Cargo.toml`) enforcing `crate-context`, zero `unwrap`/`expect`/`panic`, and `<= 500`-line files. |
| `rules/go-ts-guardrails.md` | Glob-scoped rule (`**/*.go, **/*.ts, **/*.tsx, **/*.js, **/*.jsx`) enforcing Go/TS/wire checks. |
| `agents/deslop-verifier.md` & `agents/copy-clarity-reviewer.md` | Bundled custom agents (`mainAgent: true`, `subagent: true`, `commandExecutionPolicy: sandbox`, `inheritMcp: true`). |
| `.agents/rules/deslop-guardrails.md`, `.agents/skills.json`, `.agents/agents.json` | Project-local workspace discovery when opening this repository directly. |

Verify zero drift in CI at any time:

```bash
deslop ai sync --check
```

## 3. MCP Server Configuration

Google Antigravity reads standalone MCP server definitions from two locations (in addition to plugin-bundled `mcp_config.json`):

- **Global (user scope)**: `~/.gemini/config/mcp_config.json`
- **Workspace (project scope)**: `<workspace>/.agents/mcp_config.json`

### Automatic Installation via `deslop mcp install`

```bash
# Preview workspace-scoped Antigravity MCP registration
deslop mcp install --provider antigravity --scope project --dry-run

# Apply workspace-scoped registration (.agents/mcp_config.json)
deslop mcp install --provider antigravity --scope project

# Or install globally (~/.gemini/config/mcp_config.json)
deslop mcp install --provider antigravity --scope user

# Check registration status across all clients
deslop mcp status
```

To remove the registration later:

```bash
deslop mcp uninstall --provider antigravity --scope project
```

### Printing Config Snippets (with Optional `tokensave`)

```bash
# deslop only
deslop mcp print --client antigravity

# deslop + tokensave semantic code graph together
deslop mcp print --client antigravity --with-tokensave
```

Example `.agents/mcp_config.json` with both servers:

```json
{
  "mcpServers": {
    "deslop": {
      "command": "deslop",
      "args": ["mcp"]
    },
    "tokensave": {
      "command": "tokensave",
      "args": ["serve"]
    }
  }
}
```

## 4. Workspace Lifecycle Hooks (`deslop ai hooks`)

To install workspace-scoped Antigravity hooks into `.agents/hooks.json` in any repository:

```bash
deslop ai hooks --provider antigravity --dry-run
deslop ai hooks --provider antigravity
```

This writes a named `"deslop-guard"` hook group with `SessionStart`, `PostToolUse`, and flat `Stop` handlers conforming to Antigravity's camelCase stdin/stdout JSON hook protocol.

## 5. Subagents, Swarms (`/swarm`) & Dynamic Workflows (`/run-workflow`)

- **Generate offline context once**: Run `deslop ai crate-context --write` so `.deslop/crate-context.md` captures edition, MSRV, pinned toolchain, workspace lints, enforced `crate_order`, internal crate edges, enabled dependency features, and ecosystem guides. The `SessionStart` hook surfaces it automatically.
- **Keep parallel workers read-only for receipts**: Swarm and workflow workers should call `deslop_check`, `deslop_dsm`, `deslop_deps`, and `deslop_crate_context` (or delegate to `deslop-verifier`) instead of writing `.deslop/receipt.json` concurrently.
- **Run the final build gate once in the orchestrator**: After parallel edits merge, run `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` once and inspect the receipt.
- **Avoid Rust build lock contention**: In multi-worktree swarms, use `mr-boxington` (`mbx`) so workers share cached artifacts safely.

## 6. Recommended Policy Allowlist

All 14 `deslop` MCP tools (`deslop_doctor`, `deslop_check`, `deslop_gate`, `deslop_inspect`, `deslop_deps`, `deslop_ai_sync`, `deslop_review_copy`, `deslop_selftest`, `deslop_crate_context`, `deslop_dsm`, `deslop_timings`, `deslop_rules`, `deslop_init`, `deslop_hooks_install`) keep waivers strictly human-only via the `deslop waive` CLI.

In Antigravity permission settings, allowlist `deslop` using Antigravity's `mcp(...)` syntax:

- Allow all `deslop` verification tools: `mcp(deslop/*)`
- Allow specific fast read-only checks only: `mcp(deslop/deslop_check)`, `mcp(deslop/deslop_dsm)`, `mcp(deslop/deslop_doctor)`, `mcp(deslop/deslop_crate_context)`
- If paired with `tokensave`: `mcp(tokensave/*)`

## 7. Pairing Antigravity with `tokensave` + `anti-slop` + `deslop`

Install `anti-slop` directly as an Antigravity plugin alongside `deslop`:

```bash
agy plugin install https://github.com/miqdadbadjuber/anti-slop
```

1. **`tokensave`** answers *"Where is this symbol defined, who calls it, and what is its schema?"* using the local `.tokensave/` semantic graph instead of grepping large files into context.
2. **`deslop`** answers *"Did my edit introduce slop, violate crate/module layering, break tests, or taint the verification receipt?"* via `deslop_check`, `deslop_dsm`, `deslop_gate`, and `deslop_inspect`.
3. **`anti-slop`** (paired with `DESIGN.md`) filters out generic AI UI patterns, nested boxes, placebo controls, hype copy, accessibility regressions, and noisy code comments via its Delivery Gate.
