//! Deterministic generator and drift checker for Antigravity, Claude Code, Codex, and Cursor plugin trees.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use core_io::atomic_write;
use serde_json::{Map, Value, json};

use crate::catalog::{AGENTS, ANTIGRAVITY_DASHBOARD_HTML, EVAL_RUBRIC_MD, PRINCIPLES_MD, SKILLS};

/// Whether `sync_harnesses` writes missing/updated files or checks without touching disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Atomically write any missing or outdated harness files.
    Write,
    /// Read-only verification failing if any generated file drifted from `ai/`.
    Check,
}

/// Summary returned by `sync_harnesses`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    /// True when every generated file matches the canonical `ai/` source.
    pub in_sync: bool,
    /// Total number of managed files rendered across all 4 harnesses.
    pub total_files: usize,
    /// Relative paths created or updated (non-empty only in `SyncMode::Write`).
    pub written: Vec<String>,
    /// Relative paths whose on-disk contents differed from canonical expectations (non-empty in `SyncMode::Check`).
    pub drifted: Vec<String>,
    /// Count of files already identical on disk.
    pub unchanged: usize,
}

impl SyncReport {
    /// Serializes this harness sync report into a typed JSON object.
    #[must_use]
    pub fn to_json_value(&self) -> Value {
        json!({
            "in_sync": self.in_sync,
            "total_files": self.total_files,
            "unchanged": self.unchanged,
            "written": self.written,
            "drifted": self.drifted,
        })
    }
}

/// Generates or drift-checks plugin manifests, Antigravity rules/hooks/assets, skills, Codex policies, and agents under `out_root`.
///
/// # Errors
/// Returns a self-explanatory error if filesystem writes fail or if stale files exist.
pub fn sync_harnesses(out_root: &Path, mode: SyncMode) -> Result<SyncReport, String> {
    let expected = build_expected_files();
    let total_files = expected.len();
    let mut written = Vec::new();
    let mut drifted = Vec::new();
    let mut unchanged = 0usize;

    for (rel_path, content) in expected {
        let full = out_root.join(&rel_path);
        let matches = fs::read_to_string(&full).is_ok_and(|disk| disk == content);
        if matches {
            unchanged += 1;
            continue;
        }
        match mode {
            SyncMode::Check => drifted.push(rel_path),
            SyncMode::Write => {
                atomic_write(&full, content.as_bytes()).map_err(|err| {
                    format!(
                        "Failed writing generated harness file '{}': {err}.",
                        full.display()
                    )
                })?;
                if rel_path.starts_with("scripts/") && rel_path.ends_with(".sh") {
                    mark_executable(&full)?;
                }
                written.push(rel_path);
            }
        }
    }

    let extra_stale = find_stale_openai_yaml(out_root);
    for stale_rel in extra_stale {
        if mode == SyncMode::Check {
            drifted.push(stale_rel);
        } else {
            let full = out_root.join(&stale_rel);
            let _ = fs::remove_file(&full);
            written.push(format!("{stale_rel} (removed)"));
        }
    }

    Ok(SyncReport {
        in_sync: drifted.is_empty(),
        total_files,
        written,
        drifted,
        unchanged,
    })
}

fn mark_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(path, perms).map_err(|err| {
            format!(
                "Failed marking generated script executable '{}': {err}.",
                path.display()
            )
        })?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn build_expected_files() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let agy_manifest = render_antigravity_manifest();
    map.insert(
        ".antigravity-plugin/plugin.json".to_string(),
        agy_manifest.clone(),
    );
    map.insert("plugin.json".to_string(), agy_manifest);
    map.insert("assets/logo.svg".to_string(), DESLOP_LOGO_SVG.to_string());
    map.insert(
        "ui/deslop-dashboard.html".to_string(),
        ANTIGRAVITY_DASHBOARD_HTML.to_string(),
    );
    map.insert("mcp_config.json".to_string(), render_mcp_manifest());
    map.insert("hooks.json".to_string(), render_antigravity_plugin_hooks());
    map.insert(
        "scripts/antigravity-hook.sh".to_string(),
        ANTIGRAVITY_HOOK_SCRIPT.to_string(),
    );
    map.insert(
        "rules/AGENTS.md".to_string(),
        ANTIGRAVITY_PLUGIN_AGENTS_RULE.to_string(),
    );
    map.insert(
        "rules/rust-guardrails.md".to_string(),
        ANTIGRAVITY_RUST_RULE.to_string(),
    );
    map.insert(
        "rules/go-ts-guardrails.md".to_string(),
        ANTIGRAVITY_GO_TS_RULE.to_string(),
    );
    map.insert(
        ".agents/rules/deslop-guardrails.md".to_string(),
        ANTIGRAVITY_GUARDRAILS_RULE.to_string(),
    );
    map.insert(
        ".agents/skills.json".to_string(),
        render_antigravity_discovery_manifest("../skills"),
    );
    map.insert(
        ".agents/agents.json".to_string(),
        render_antigravity_discovery_manifest("../agents"),
    );
    map.insert(
        ".claude-plugin/plugin.json".to_string(),
        render_claude_manifest(),
    );
    map.insert(
        ".codex-plugin/plugin.json".to_string(),
        render_codex_manifest(),
    );
    map.insert(
        ".cursor-plugin/plugin.json".to_string(),
        render_cursor_manifest(),
    );
    map.insert(".mcp.json".to_string(), render_mcp_manifest());

    for skill in SKILLS {
        map.insert(
            format!("skills/{}/SKILL.md", skill.slug),
            skill.markdown.to_string(),
        );
        if skill.disable_model_invocation {
            map.insert(
                format!("skills/{}/agents/openai.yaml", skill.slug),
                "policy:\n  allow_implicit_invocation: false\n".to_string(),
            );
        }
    }

    for agent in AGENTS {
        map.insert(
            format!("agents/{}.md", agent.slug),
            agent.markdown.to_string(),
        );
    }

    map.insert(
        "skills/deslop-router/references/principles.md".to_string(),
        PRINCIPLES_MD.to_string(),
    );
    map.insert(
        "skills/deslop-router/references/eval-rubric.md".to_string(),
        EVAL_RUBRIC_MD.to_string(),
    );

    map
}

fn find_stale_openai_yaml(out_root: &Path) -> Vec<String> {
    let mut stale = Vec::new();
    for skill in SKILLS {
        if skill.disable_model_invocation {
            continue;
        }
        let rel = format!("skills/{}/agents/openai.yaml", skill.slug);
        if out_root.join(&rel).is_file() {
            stale.push(rel);
        }
    }
    stale
}

fn render_antigravity_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert(
        "$schema".to_string(),
        json!("https://antigravity.google/schemas/v1/plugin.json"),
    );
    m.insert("displayName".to_string(), json!("deslop"));
    m.insert("logo".to_string(), json!("assets/logo.svg"));
    m.insert(
        "suggestedPrompts".to_string(),
        json!([
            "Run deslop doctor and deslop check --changed --strict on this workspace",
            "Audit crate dependencies and module layering with deslop dsm and deslop deps",
            "Generate .deslop/crate-context.md and run the post-build verification gate"
        ]),
    );
    m.insert(
        "author".to_string(),
        json!({
            "name": "MustCodeAl",
            "url": "https://github.com/MustCodeAl"
        }),
    );
    m.insert(
        "homepage".to_string(),
        json!("https://github.com/MustCodeAl/deslop"),
    );
    m.insert(
        "repository".to_string(),
        json!("https://github.com/MustCodeAl/deslop"),
    );
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_antigravity_plugin_hooks() -> String {
    let root = json!({
        "deslop-guard": {
            "enabled": true,
            "SessionStart": [
                {
                    "type": "command",
                    "command": "./scripts/antigravity-hook.sh session-start",
                    "timeout": 5
                }
            ],
            "PostToolUse": [
                {
                    "matcher": "edit_file|write_file|replace_file_content|multi_replace_file_content",
                    "hooks": [
                        {
                            "type": "command",
                            "command": "./scripts/antigravity-hook.sh post-edit",
                            "timeout": 15
                        }
                    ]
                }
            ],
            "Stop": [
                {
                    "type": "command",
                    "command": "./scripts/antigravity-hook.sh stop",
                    "timeout": 30
                }
            ]
        }
    });
    format!("{root:#}\n")
}

fn render_antigravity_discovery_manifest(rel_target: &str) -> String {
    let root = json!({
        "entries": [
            {
                "path": rel_target
            }
        ]
    });
    format!("{root:#}\n")
}

fn render_claude_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert(
        "$schema".to_string(),
        json!("https://json.schemastore.org/claude-code-plugin-manifest.json"),
    );
    m.insert("displayName".to_string(), json!("deslop"));
    m.insert("skills".to_string(), json!("./skills/"));
    m.insert("agents".to_string(), json!("./agents/"));
    m.insert("mcpServers".to_string(), json!("./.mcp.json"));
    m.insert("hooks".to_string(), json!("./.claude/settings.json"));
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_codex_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert("displayName".to_string(), json!("deslop"));
    m.insert("skills".to_string(), json!("./skills/"));
    m.insert("agents".to_string(), json!("./agents/"));
    m.insert("mcpServers".to_string(), json!("./.mcp.json"));
    m.insert("hooks".to_string(), json!("./.codex/hooks.json"));
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_cursor_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert("displayName".to_string(), json!("deslop"));
    m.insert("skills".to_string(), json!("./skills/"));
    m.insert("agents".to_string(), json!("./agents/"));
    m.insert("mcpServers".to_string(), json!("./.mcp.json"));
    m.insert("hooks".to_string(), json!("./.cursor/hooks.json"));
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_mcp_manifest() -> String {
    let root = json!({
        "mcpServers": {
            "deslop": {
                "command": "deslop",
                "args": ["mcp"]
            }
        }
    });
    format!("{root:#}\n")
}

fn common_manifest_fields() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("name".to_string(), json!("deslop"));
    m.insert("version".to_string(), json!(env!("CARGO_PKG_VERSION")));
    m.insert(
        "description".to_string(),
        json!("Lean static checks, architectural layering, and honest verification receipts for Rust, Go, and TypeScript."),
    );
    m.insert("license".to_string(), json!("MIT"));
    m.insert(
        "keywords".to_string(),
        json!([
            "deslop",
            "rust",
            "go",
            "typescript",
            "verification",
            "linting",
            "mcp",
            "receipts"
        ]),
    );
    m
}

const DESLOP_LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128" fill="none">
  <rect x="12" y="12" width="104" height="104" rx="24" fill="#1E293B"/>
  <rect x="14" y="14" width="100" height="100" rx="22" stroke="#38BDF8" stroke-width="4"/>
  <path d="M40 66L56 82L90 46" stroke="#34D399" stroke-width="10" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
"##;

const ANTIGRAVITY_HOOK_SCRIPT: &str = r#"#!/usr/bin/env sh
set -eu
MODE="${1:-stop}"
INPUT="$(cat 2>/dev/null || true)"
TARGET_CWD="$(printf '%s' "$INPUT" | sed -n 's/.*"cwd"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
if [ -n "$TARGET_CWD" ] && [ -d "$TARGET_CWD" ]; then
  cd "$TARGET_CWD"
fi
if ! command -v deslop >/dev/null 2>&1; then
  printf '{}\n'
  exit 0
fi
case "$MODE" in
  session-start|SessionStart)
    if [ -f ".deslop/crate-context.md" ]; then
      printf '{"injectSteps":[{"userMessage":"deslop workspace context is ready at .deslop/crate-context.md. Prefer deslop_check/deslop_dsm MCP tools and keep parallel subagents read-only for receipts."}]}\n'
    else
      printf '{}\n'
    fi
    ;;
  post-edit|PostToolUse)
    deslop check --changed >/dev/null 2>&1 || true
    printf '{}\n'
    ;;
  stop|Stop)
    if deslop check --changed --strict >/dev/null 2>&1; then
      printf '{}\n'
    else
      printf '{"decision":"continue","reason":"deslop check --changed --strict reported findings. Run deslop check --changed --strict (or deslop_check) and fix errors before finishing."}\n'
    fi
    ;;
  *)
    printf '{}\n'
    ;;
esac
"#;

const ANTIGRAVITY_PLUGIN_AGENTS_RULE: &str = "\
# `deslop` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning large directories with repeated reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight.
2. **Verify after every edit**: Run `deslop check --changed --strict` (or call the `deslop_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` (or `deslop_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `deslop waive`.
5. **Subagents, swarms & dynamic workflows**: Keep parallel subagent/swarm workers read-only for receipts (use `deslop_check`, `deslop_dsm`, `deslop_deps`, `deslop_crate_context`, or delegate to `deslop-verifier`). Run `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` once in the orchestrator after worker edits land.
6. **Fast multi-worktree Rust builds**: In parallel Rust worktrees or swarms, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed alongside `DESIGN.md`, pair its Delivery Gate with a clean `deslop` receipt.
";

const ANTIGRAVITY_RUST_RULE: &str = "\
---
trigger: glob
globs: \"**/*.rs, **/Cargo.toml\"
description: Enforce deslop Rust soundness, workspace layering, crate-context lookup, and zero-slop conventions.
---

# Rust Guardrails (`deslop`)

- Read `.deslop/crate-context.md` (or run `deslop ai crate-context --write`) before adding dependencies or editing crate boundaries so you match the repo's exact edition, MSRV, enabled features, and `crate_order`.
- Avoid `unwrap()`, `expect()`, `panic!()`, `todo!()`, and ad-hoc `#[allow(...)]` in production Rust code; propagate typed errors instead.
- Keep production Rust source files cohesive (`<= 500` lines) and respect lower-triangular crate dependencies (`deslop dsm`).
- Prefer `mbx` (`mr-boxington`) in multi-worktree/swarm Rust sessions to avoid Cargo target lock contention.
";

const ANTIGRAVITY_GO_TS_RULE: &str = "\
---
trigger: glob
globs: \"**/*.go, **/*.ts, **/*.tsx, **/*.js, **/*.jsx\"
description: Enforce deslop Go and TypeScript error handling, typing, and fast static verification.
---

# Go & TypeScript Guardrails (`deslop`)

- In Go, handle returned errors explicitly, avoid empty `catch`/discarded errors, and verify architecture boundaries with `deslop check --lang go --strict`.
- In TypeScript/JavaScript, avoid `any`, debug `console.log` noise, and silent catch blocks; verify with `deslop check --lang ts --strict`.
- After cross-language API or schema edits, run `deslop check --lang wire --strict`.
";

const ANTIGRAVITY_GUARDRAILS_RULE: &str = "\
---
trigger: always_on
description: \"Enforce deslop verification honesty, fast static checks, swarm/subagent hygiene, tokensave code-graph exploration, and human-only waivers.\"
---

# `deslop` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning directories with repeated grep/glob/file reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight and accurate.
2. **Verify after every edit**: Run `deslop check --changed --strict` (or call the `deslop_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `deslop gate --phase post-build --strict --receipt .deslop/receipt.json` (or `deslop_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Subagent, swarm & workflow coordination**: Parallel subagents and swarm workers should use read-only MCP checks (`deslop_check`, `deslop_dsm`, `deslop_deps`, `deslop_crate_context`) or delegate to `deslop-verifier`; run the final `deslop gate --receipt` once in the orchestrator after edits merge.
5. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `deslop waive`.
6. **Fast Rust builds across worktrees**: In multi-worktree or swarm Rust sessions, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed for UI, copy, accessibility, or comment tasks alongside `DESIGN.md`, pair its Delivery Gate with a clean `deslop` verification receipt.
";
