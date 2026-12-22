//! Deterministic, idempotent hook installer for Claude Code, Codex, Cursor, Antigravity, and Git.

use std::fs;
use std::path::Path;

use core_io::atomic_write;
use serde_json::{Map, Value, json};

/// Target client(s) for verification hook installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookProvider {
    /// Claude Code (`.claude/settings.json`).
    Claude,
    /// OpenAI Codex (`.codex/hooks.json`).
    Codex,
    /// Cursor IDE (`.cursor/hooks.json`).
    Cursor,
    /// Google Antigravity (`.agents/hooks.json`).
    Antigravity,
    /// Git pre-commit hook (`.git/hooks/pre-commit`).
    Git,
    /// Install hooks for every supported client (`claude`, `codex`, `cursor`, `antigravity`, `git`).
    All,
}

impl HookProvider {
    /// Parses a CLI or MCP provider identifier (`claude`, `codex`, `cursor`, `antigravity`, `git`, `all`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "cursor" => Some(Self::Cursor),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "git" => Some(Self::Git),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    /// Returns the canonical lowercase slug for this provider.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Antigravity => "antigravity",
            Self::Git => "git",
            Self::All => "all",
        }
    }
}

/// Whether `install_hooks` previews planned changes or writes them atomically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookMode {
    /// Preview hook changes without touching disk.
    DryRun,
    /// Atomically write/merge hook configurations.
    Apply,
}

/// Action taken (or planned) for a single client hook file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookAction {
    /// Target client identifier.
    pub provider: String,
    /// Repository-relative path to the hook configuration file.
    pub path: String,
    /// Outcome status: `created`, `updated`, `unchanged`, `planned`, or `skipped`.
    pub status: String,
    /// Human-readable description of the hook wiring.
    pub detail: String,
}

/// Structured report returned by `install_hooks`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookInstallReport {
    /// True when no files were written to disk.
    pub dry_run: bool,
    /// Per-provider hook actions.
    pub actions: Vec<HookAction>,
}

impl HookInstallReport {
    /// Serializes this report into a JSON value for CLI and MCP responses.
    #[must_use]
    pub fn to_json_value(&self) -> Value {
        let rows: Vec<Value> = self
            .actions
            .iter()
            .map(|a| {
                json!({
                    "provider": a.provider,
                    "path": a.path,
                    "status": a.status,
                    "detail": a.detail,
                })
            })
            .collect();
        json!({
            "dry_run": self.dry_run,
            "actions": rows,
        })
    }

    /// Renders a concise human-readable summary of installed or planned hooks.
    #[must_use]
    pub fn render_human(&self) -> String {
        let mut out = if self.dry_run {
            "=== deslop hooks (dry-run preview) ===\n".to_string()
        } else {
            "=== deslop hooks installed ===\n".to_string()
        };
        for action in &self.actions {
            out.push_str(&format!(
                "  [{:<9}] {:<12} {} — {}\n",
                action.status, action.provider, action.path, action.detail
            ));
        }
        out
    }
}

/// Installs or previews `deslop` verification hooks for the selected client(s).
///
/// # Errors
/// Returns a descriptive error if an existing JSON config cannot be parsed or if writing fails.
pub fn install_hooks(
    root: &Path,
    provider: HookProvider,
    mode: HookMode,
) -> Result<HookInstallReport, String> {
    let single_buf = [provider];
    let targets: &[HookProvider] = match provider {
        HookProvider::All => &[
            HookProvider::Claude,
            HookProvider::Codex,
            HookProvider::Cursor,
            HookProvider::Antigravity,
            HookProvider::Git,
        ],
        _ => &single_buf,
    };

    let mut actions = Vec::with_capacity(targets.len());
    for &target in targets {
        let action = match target {
            HookProvider::Claude => install_json_hook(
                root,
                "claude",
                ".claude/settings.json",
                claude_hooks_patch(),
                "PostToolUse + SubagentStop + Stop -> deslop check --changed",
                mode,
            )?,
            HookProvider::Codex => install_json_hook(
                root,
                "codex",
                ".codex/hooks.json",
                codex_hooks_patch(),
                "after_file_edit + on_stop -> deslop check --changed",
                mode,
            )?,
            HookProvider::Cursor => install_json_hook(
                root,
                "cursor",
                ".cursor/hooks.json",
                cursor_hooks_patch(),
                "afterFileEdit + stop -> deslop check --changed",
                mode,
            )?,
            HookProvider::Antigravity => install_json_hook(
                root,
                "antigravity",
                ".agents/hooks.json",
                antigravity_hooks_patch(),
                "deslop-guard: SessionStart + PostToolUse + Stop -> deslop check --changed --strict",
                mode,
            )?,
            HookProvider::Git => install_git_pre_commit(root, mode)?,
            HookProvider::All => continue,
        };
        actions.push(action);
    }

    Ok(HookInstallReport {
        dry_run: mode == HookMode::DryRun,
        actions,
    })
}

fn install_json_hook(
    root: &Path,
    provider: &str,
    rel_path: &str,
    patch: Value,
    detail: &str,
    mode: HookMode,
) -> Result<HookAction, String> {
    let full = root.join(rel_path);
    let existed = full.is_file();
    let existing_raw = if existed {
        Some(fs::read_to_string(&full).map_err(|err| {
            format!(
                "Failed reading existing hook file '{}': {err}.",
                full.display()
            )
        })?)
    } else {
        None
    };

    let mut merged = match &existing_raw {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<Value>(raw).map_err(|err| {
            format!(
                "Existing hook file '{}' is not valid JSON ({err}); fix it before running `deslop ai hooks install`.",
                full.display()
            )
        })?,
        _ => Value::Object(Map::new()),
    };

    merge_json_object(&mut merged, &patch);
    let rendered = format!(
        "{}\n",
        serde_json::to_string_pretty(&merged).map_err(|err| format!("JSON encode error: {err}"))?
    );

    if existing_raw.as_deref() == Some(rendered.as_str()) {
        return Ok(HookAction {
            provider: provider.to_string(),
            path: rel_path.to_string(),
            status: "unchanged".to_string(),
            detail: detail.to_string(),
        });
    }

    if mode == HookMode::DryRun {
        return Ok(HookAction {
            provider: provider.to_string(),
            path: rel_path.to_string(),
            status: "planned".to_string(),
            detail: detail.to_string(),
        });
    }

    atomic_write(&full, rendered.as_bytes())
        .map_err(|err| format!("Failed writing hook config '{}': {err}.", full.display()))?;

    Ok(HookAction {
        provider: provider.to_string(),
        path: rel_path.to_string(),
        status: if existed { "updated" } else { "created" }.to_string(),
        detail: detail.to_string(),
    })
}

fn install_git_pre_commit(root: &Path, mode: HookMode) -> Result<HookAction, String> {
    let git_dir = root.join(".git");
    let rel_path = ".git/hooks/pre-commit";
    if !git_dir.is_dir() {
        return Ok(HookAction {
            provider: "git".to_string(),
            path: rel_path.to_string(),
            status: "skipped".to_string(),
            detail: "No .git directory found in repository root.".to_string(),
        });
    }

    let full = root.join(rel_path);
    let existed = full.is_file();
    if existed && fs::read_to_string(&full).is_ok_and(|raw| raw.contains("deslop check")) {
        return Ok(HookAction {
            provider: "git".to_string(),
            path: rel_path.to_string(),
            status: "unchanged".to_string(),
            detail: "Git pre-commit hook already invokes `deslop check`.".to_string(),
        });
    }

    if mode == HookMode::DryRun {
        return Ok(HookAction {
            provider: "git".to_string(),
            path: rel_path.to_string(),
            status: "planned".to_string(),
            detail: "pre-commit -> deslop check --changed --strict".to_string(),
        });
    }

    let script = if existed {
        let existing = fs::read_to_string(&full).map_err(|err| {
            format!(
                "Failed reading existing git pre-commit hook '{}': {err}.",
                full.display()
            )
        })?;
        let sep = if existing.ends_with('\n') { "" } else { "\n" };
        format!("{existing}{sep}deslop check --changed --strict\n")
    } else {
        "#!/usr/bin/env sh\nset -e\ndeslop check --changed --strict\n".to_string()
    };
    atomic_write(&full, script.as_bytes()).map_err(|err| {
        format!(
            "Failed writing git pre-commit hook '{}': {err}.",
            full.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&full, perms).map_err(|err| {
            format!(
                "Failed marking git hook executable '{}': {err}.",
                full.display()
            )
        })?;
    }

    Ok(HookAction {
        provider: "git".to_string(),
        path: rel_path.to_string(),
        status: if existed { "updated" } else { "created" }.to_string(),
        detail: "pre-commit -> deslop check --changed --strict".to_string(),
    })
}

fn merge_json_object(target: &mut Value, patch: &Value) {
    let (Some(dst), Some(src)) = (target.as_object_mut(), patch.as_object()) else {
        *target = patch.clone();
        return;
    };
    for (key, val) in src {
        if let Some(existing) = dst.get_mut(key)
            && existing.is_object()
            && val.is_object()
        {
            merge_json_object(existing, val);
        } else {
            dst.insert(key.clone(), val.clone());
        }
    }
}

fn claude_hooks_patch() -> Value {
    json!({
        "hooks": {
            "PostToolUse": [
                {
                    "matcher": "Edit|Write|MultiEdit",
                    "hooks": [
                        {
                            "type": "command",
                            "command": "deslop check --changed"
                        }
                    ]
                }
            ],
            "SubagentStop": [
                {
                    "hooks": [{ "type": "command", "command": "deslop check --changed" }]
                }
            ],
            "Stop": [
                {
                    "hooks": [{ "type": "command", "command": "deslop check --changed --strict" }]
                }
            ]
        }
    })
}

fn codex_hooks_patch() -> Value {
    json!({
        "version": 1,
        "hooks": {
            "after_file_edit": [
                {
                    "command": "deslop check --changed"
                }
            ],
            "on_stop": [
                {
                    "command": "deslop check --changed --strict"
                }
            ]
        }
    })
}

fn cursor_hooks_patch() -> Value {
    json!({
        "version": 1,
        "hooks": {
            "afterFileEdit": [
                {
                    "command": "deslop check --changed"
                }
            ],
            "stop": [
                {
                    "command": "deslop check --changed --strict"
                }
            ]
        }
    })
}

fn antigravity_hooks_patch() -> Value {
    json!({
        "deslop-guard": {
            "enabled": true,
            "SessionStart": [{
                "type": "command",
                "command": r#"sh -c 'if [ -f .deslop/crate-context.md ]; then printf "{\"injectSteps\":[{\"userMessage\":\"Read .deslop/crate-context.md before editing Rust crates.\"}]}\n"; else printf "{}\n"; fi'"#,
                "timeout": 5
            }],
            "PostToolUse": [
                {
                    "matcher": "edit_file|write_file|replace_file_content|multi_replace_file_content",
                    "hooks": [
                        {
                            "type": "command",
                            "command": "sh -c 'deslop check --changed >/dev/null 2>&1 || true; printf \"{}\\n\"'",
                            "timeout": 15
                        }
                    ]
                }
            ],
            "Stop": [
                {
                    "type": "command",
                    "command": "sh -c 'if deslop check --changed --strict >/dev/null 2>&1; then printf \"{}\\n\"; else printf \"{\\\"decision\\\":\\\"continue\\\",\\\"reason\\\":\\\"deslop check --changed --strict failed; fix findings before finishing.\\\"}\\n\"; fi'",
                    "timeout": 30
                }
            ]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_hooks_for_all_clients_idempotently_and_preserves_existing_keys() {
        let dir = std::env::temp_dir().join(format!("deslop-hooks-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".claude")).unwrap();
        fs::write(dir.join(".claude/settings.json"), r#"{"theme":"dark"}"#).unwrap();

        let preview = install_hooks(&dir, HookProvider::All, HookMode::DryRun).unwrap();
        assert!(preview.dry_run);
        assert_eq!(preview.actions.len(), 5);

        let applied = install_hooks(&dir, HookProvider::All, HookMode::Apply).unwrap();
        assert!(!applied.dry_run);
        assert!(dir.join(".claude/settings.json").is_file());
        assert!(dir.join(".codex/hooks.json").is_file());
        assert!(dir.join(".cursor/hooks.json").is_file());
        assert!(dir.join(".agents/hooks.json").is_file());

        let claude_json: Value =
            serde_json::from_str(&fs::read_to_string(dir.join(".claude/settings.json")).unwrap())
                .unwrap();
        assert_eq!(claude_json["theme"], "dark");
        assert!(claude_json["hooks"]["PostToolUse"].is_array());

        let agy_json: Value =
            serde_json::from_str(&fs::read_to_string(dir.join(".agents/hooks.json")).unwrap())
                .unwrap();
        assert_eq!(agy_json["deslop-guard"]["enabled"], true);
        assert!(agy_json["deslop-guard"]["PostToolUse"].is_array());
        assert!(agy_json["deslop-guard"]["Stop"].is_array());

        // Verify existing git pre-commit hook is preserved and appended, not overwritten.
        fs::create_dir_all(dir.join(".git/hooks")).unwrap();
        fs::write(
            dir.join(".git/hooks/pre-commit"),
            "#!/usr/bin/env sh\necho custom\n",
        )
        .unwrap();
        let git_upd = install_hooks(&dir, HookProvider::Git, HookMode::Apply).unwrap();
        assert_eq!(git_upd.actions[0].status, "updated");
        let hook_body = fs::read_to_string(dir.join(".git/hooks/pre-commit")).unwrap();
        assert!(hook_body.contains("echo custom"));
        assert!(hook_body.contains("deslop check --changed --strict"));

        let second = install_hooks(&dir, HookProvider::All, HookMode::Apply).unwrap();
        assert!(second.actions.iter().all(|a| a.status == "unchanged"));

        let _ = fs::remove_dir_all(&dir);
    }
}
