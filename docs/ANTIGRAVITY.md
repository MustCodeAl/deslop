# Google Antigravity Integration Guide

`deslop` ships first-class integration for **Google Antigravity**, covering workspace rules, customization discovery manifests, plugin metadata, MCP server configuration (both global and workspace-scoped), and optional `tokensave` pairing.

## 1. What `deslop ai sync` Generates for Antigravity

Running `deslop ai sync` deterministically generates and verifies the following Antigravity-native workspace files from canonical `ai/` sources:

| Generated File | Purpose in Antigravity |
|---|---|
| `.agents/rules/deslop-guardrails.md` | Always-on workspace rule (`trigger: always_on` YAML frontmatter) enforcing `deslop` D0/D1 verification, honest receipts, and human-only waivers. |
| `.agents/skills.json` | Workspace customization discovery manifest (`{"entries": [{"path": "../skills"}]}`) pointing Antigravity to all 10 synced `deslop` skills. |
| `.agents/agents.json` | Workspace customization discovery manifest (`{"entries": [{"path": "../agents"}]}`) pointing Antigravity to the `copy-clarity-reviewer` subagent. |
| `plugin.json` | Root plugin manifest with `"rules": "./.agents/rules/"`, `"skills": "./skills/"`, `"agents": "./agents/"`, and `"antigravity"` keyword. |

Verify zero drift in CI at any time:

```bash
deslop ai sync --check
```

## 2. MCP Server Configuration

Google Antigravity reads MCP server definitions from two standard locations:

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
      "args": ["mcp", "serve"]
    },
    "tokensave": {
      "command": "tokensave",
      "args": ["serve"]
    }
  }
}
```

You can also inspect or manage active MCP servers inside Antigravity using `agy mcp` in the CLI or `/mcp` in the agent chat.

## 3. Recommended Policy Allowlist

All 9 `deslop` MCP tools (`deslop_doctor`, `deslop_check`, `deslop_gate`, `deslop_inspect`, `deslop_deps`, `deslop_ai_sync`, `deslop_review_copy`, `deslop_selftest`, `deslop_crate_context`) are read/verify tools—waivers remain strictly human-only via the `deslop waive` CLI.

In Antigravity policy settings, you can safely allowlist the `deslop` server (or individual read-only tools) using Antigravity's `mcp(...)` syntax:

- Allow all `deslop` verification tools: `mcp(deslop/*)`
- Allow specific fast checks only: `mcp(deslop/deslop_check)`, `mcp(deslop/deslop_doctor)`, `mcp(deslop/deslop_crate_context)`
- If paired with `tokensave`: `mcp(tokensave/*)`

## 4. Antigravity Rules & Token Budget Hygiene

Antigravity enforces workspace rule constraints:

- Rules in `.agents/rules/*.md` must live in a flat directory and declare snake_case YAML frontmatter (`trigger: always_on` or `trigger: model_decision` with a `description`).
- Preloaded rule bodies are capped at **24 KB**, with a **20,000-token** rules budget and a **20,000-token** customization budget.

`deslop`'s generated `.agents/rules/deslop-guardrails.md` is intentionally concise (well under 2 KB) so it leaves ample budget for your repository's own domain rules while keeping verification discipline active on every turn.

## 5. Pairing Antigravity with `tokensave` + `anti-slop` + `deslop`

Install `anti-slop` directly as an Antigravity plugin alongside `deslop`:

```bash
agy plugin install https://github.com/miqdadbadjuber/anti-slop
```


1. **`tokensave`** answers *"Where is this symbol defined, who calls it, and what is its schema?"* using the local `.tokensave/` semantic graph instead of grepping large files into context.
2. **`deslop`** answers *"Did my edit introduce slop, violate crate/module layering, break tests, or taint the verification receipt?"* via `deslop_check`, `deslop_gate`, and `deslop_inspect`.
3. **`anti-slop`** (paired with `DESIGN.md`) filters out generic AI UI patterns, nested boxes, placebo controls, hype copy, accessibility regressions, and noisy code comments via its Delivery Gate.
4. Together, they keep Antigravity sessions fast, low-token, visually intentional, and verifiably clean before commit or PR.
