//! JSON MCP config file inspection and atomic mutation helpers (Antigravity & Cursor).

use std::fs;
use std::path::{Path, PathBuf};

use core_io::atomic_write;
use serde_json::{Map, Value, json};

use crate::args_mcp::{McpDryRun, McpScope};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpMutateOp {
    Install,
    Uninstall,
}

pub(crate) fn check_json_mcp_status(
    provider: &str,
    ws_cfg: &Path,
    global_cfg: Option<&Path>,
) -> (&'static str, String) {
    let ws_has = file_has_mcp_server(ws_cfg, "deslop");
    let global_has = global_cfg.is_some_and(|p| file_has_mcp_server(p, "deslop"));
    if ws_has && global_has {
        (
            "registered",
            format!("configured in both {} and global config", ws_cfg.display()),
        )
    } else if ws_has {
        (
            "registered",
            format!("configured in workspace {}", ws_cfg.display()),
        )
    } else if global_has {
        (
            "registered",
            format!(
                "configured in global {}",
                global_cfg.map_or_else(|| "config".to_string(), |p| p.display().to_string())
            ),
        )
    } else {
        (
            "not-registered",
            format!("not registered (run `deslop mcp install --provider {provider}`)"),
        )
    }
}

pub(crate) fn mutate_json_config(
    exe: &str,
    cwd: &Path,
    scope: McpScope,
    op: McpMutateOp,
    dry_run: McpDryRun,
    user_rel: &str,
    project_rel: &str,
) -> (&'static str, String, String, bool) {
    let target_path = match scope {
        McpScope::User => match home_dir() {
            Some(h) => h.join(user_rel),
            None => {
                return (
                    "failed",
                    format!("~/{user_rel}"),
                    format!(
                        "HOME/USERPROFILE is not set; pass `--scope project` to write `{project_rel}`."
                    ),
                    true,
                );
            }
        },
        McpScope::Project | McpScope::Local => cwd.join(project_rel),
    };
    let action_desc = match op {
        McpMutateOp::Install => format!("register `deslop` in {}", target_path.display()),
        McpMutateOp::Uninstall => format!("remove `deslop` from {}", target_path.display()),
    };
    if dry_run == McpDryRun::DryRun {
        return ("dry-run", action_desc.clone(), action_desc, false);
    }

    let mut root: Value = if target_path.is_file() {
        match fs::read_to_string(&target_path).and_then(|raw| {
            serde_json::from_str(&raw)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        }) {
            Ok(val) => val,
            Err(err) => {
                return (
                    "failed",
                    action_desc,
                    format!("Could not parse '{}': {err}", target_path.display()),
                    true,
                );
            }
        }
    } else {
        json!({ "mcpServers": {} })
    };

    let Some(obj) = root.as_object_mut() else {
        return (
            "failed",
            action_desc,
            format!("Expected JSON object in '{}'", target_path.display()),
            true,
        );
    };
    let servers = obj
        .entry("mcpServers".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers_map) = servers.as_object_mut() else {
        return (
            "failed",
            action_desc,
            format!(
                "Expected `mcpServers` JSON object in '{}'",
                target_path.display()
            ),
            true,
        );
    };

    match op {
        McpMutateOp::Install => {
            servers_map.insert(
                "deslop".to_string(),
                json!({
                    "type": "stdio",
                    "command": exe,
                    "args": ["mcp"],
                }),
            );
        }
        McpMutateOp::Uninstall => {
            servers_map.remove("deslop");
        }
    }

    let rendered = format!("{root:#}\n");
    match atomic_write(&target_path, rendered.as_bytes()) {
        Ok(()) => ("ok", action_desc.clone(), action_desc, false),
        Err(err) => (
            "failed",
            action_desc,
            format!("Failed writing '{}': {err}", target_path.display()),
            true,
        ),
    }
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn file_has_mcp_server(path: &Path, server_name: &str) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    val.get("mcpServers")
        .and_then(Value::as_object)
        .is_some_and(|m| m.contains_key(server_name))
}
