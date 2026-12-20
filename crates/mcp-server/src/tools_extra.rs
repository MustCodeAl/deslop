//! Extended MCP tool handlers (`deslop_dsm`, `deslop_timings`, `deslop_rules`, `deslop_init`,
//! and `deslop_hooks_install`) plus the shared `ToolCallResult` response type.

use std::path::Path;

use ai_harness::hooks::{HookMode, HookProvider, install_hooks};
use core_contract::config::load_repo_config;
use core_contract::types::{Lang, RuleSpec};
use core_runner::pack::LanguagePack;
use core_runner::runner::{ApplyMode, run_init};
use core_scanner::dsm::{build_dsm, load_workspace_graph};
use core_scanner::rules::CORE_RULES;
use pack_rust::timings::analyze_build_timings;
use serde_json::{Map, Value, json};

/// Normalized result returned to MCP clients.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallResult {
    /// Human or JSON payload delivered inside `content[0].text`.
    pub text: String,
    /// True when verification failed, arguments were invalid, or command execution failed.
    pub is_error: bool,
    /// Optional machine-readable `structuredContent` matching tool `outputSchema`.
    pub structured: Option<Value>,
}

pub(crate) fn run_dsm_tool(root: &Path) -> ToolCallResult {
    let cfg = match load_repo_config(root) {
        Ok(c) => c,
        Err(err) => return err_out(format!("DSM check failed: {err}")),
    };
    let graph = load_workspace_graph(root);
    let rep = build_dsm(&graph, &cfg.crate_order, &cfg.layer_order);
    let clean = rep.upper_violations.is_empty();
    let structured = rep.to_json_value();
    ToolCallResult {
        text: rep.render_human(),
        is_error: !clean,
        structured: Some(structured),
    }
}

pub(crate) fn run_timings_tool(root: &Path, args: Option<&Map<String, Value>>) -> ToolCallResult {
    let file = args
        .and_then(|m| m.get("file"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(Path::new);
    match analyze_build_timings(root, file) {
        Ok(rep) => {
            let text = rep.render_human();
            let structured = rep.into_json_value();
            ToolCallResult {
                text,
                is_error: false,
                structured: Some(structured),
            }
        }
        Err(err) => err_out(format!("Timings analysis failed: {err}")),
    }
}

pub(crate) fn run_rules_tool(
    args: Option<&Map<String, Value>>,
    packs: &[&dyn LanguagePack],
) -> ToolCallResult {
    let lang_filter = match args
        .and_then(|m| m.get("lang"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        Some(raw) => match Lang::parse(raw) {
            Some(l) => Some(l),
            None => {
                return err_out(format!(
                    "Unknown language '{raw}' for `lang`. Supported: rust, go, typescript, ts, wire, agnostic."
                ));
            }
        },
        None => None,
    };
    let query = args
        .and_then(|m| m.get("query"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut all_rules: Vec<&RuleSpec> = Vec::new();
    all_rules.extend(CORE_RULES.iter());
    for pack in packs {
        all_rules.extend(pack.rules().iter());
    }

    let matched: Vec<_> = all_rules
        .into_iter()
        .filter(|r| lang_filter.is_none_or(|l| r.lang == l))
        .filter(|r| {
            query.as_ref().is_none_or(|q| {
                r.id.to_ascii_lowercase().contains(q)
                    || r.summary.to_ascii_lowercase().contains(q)
                    || r.why.to_ascii_lowercase().contains(q)
                    || r.fix.to_ascii_lowercase().contains(q)
            })
        })
        .collect();

    let mut text = format!("Matched {} deterministic rule(s):\n", matched.len());
    let mut rows = Vec::with_capacity(matched.len());
    for r in &matched {
        text.push_str(&format!(
            "- {} [{} / {}]: {}\n  Why: {}\n  Fix: {}\n",
            r.id,
            r.lang.as_str(),
            r.default_severity.as_str(),
            r.summary,
            r.why,
            r.fix
        ));
        rows.push(json!({
            "id": r.id,
            "lang": r.lang.as_str(),
            "layer": r.layer.as_str(),
            "severity": r.default_severity.as_str(),
            "summary": r.summary,
            "why": r.why,
            "fix": r.fix,
        }));
    }

    ToolCallResult {
        text,
        is_error: false,
        structured: Some(json!({
            "total": rows.len(),
            "rules": rows,
        })),
    }
}

pub(crate) fn run_init_tool(
    root: &Path,
    args: Option<&Map<String, Value>>,
    packs: &[&dyn LanguagePack],
) -> ToolCallResult {
    let apply = args
        .and_then(|m| m.get("apply"))
        .is_some_and(|v| matches!(v, Value::Bool(true)));
    let mode = if apply {
        ApplyMode::Apply
    } else {
        ApplyMode::DryRun
    };
    match run_init(root, mode, packs) {
        Ok(actions) => {
            let mut text = if apply {
                "=== Init Applied ===\n".to_string()
            } else {
                "=== Init Plan (dry-run; pass `apply: true` to write files) ===\n".to_string()
            };
            let rows: Vec<Value> = actions
                .iter()
                .map(|a| {
                    text.push_str(&format!(
                        "  [{:<6}] {:<30} — {}\n",
                        a.disposition, a.rel_path, a.purpose
                    ));
                    json!({
                        "path": a.rel_path,
                        "disposition": a.disposition,
                        "purpose": a.purpose,
                    })
                })
                .collect();
            ToolCallResult {
                text,
                is_error: false,
                structured: Some(json!({
                    "mode": if apply { "apply" } else { "dry-run" },
                    "actions": rows,
                })),
            }
        }
        Err(err) => err_out(format!("Init failed: {err}")),
    }
}

pub(crate) fn run_hooks_install_tool(
    root: &Path,
    args: Option<&Map<String, Value>>,
) -> ToolCallResult {
    let raw_provider = args
        .and_then(|m| m.get("provider"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("all");
    let Some(provider) = HookProvider::parse(raw_provider) else {
        return err_out(format!(
            "Unknown hook provider '{raw_provider}'. Supported: claude, codex, cursor, antigravity, git, all."
        ));
    };
    let apply = args
        .and_then(|m| m.get("apply"))
        .is_some_and(|v| matches!(v, Value::Bool(true)));
    let mode = if apply {
        HookMode::Apply
    } else {
        HookMode::DryRun
    };
    match install_hooks(root, provider, mode) {
        Ok(rep) => ToolCallResult {
            text: rep.render_human(),
            is_error: false,
            structured: Some(rep.to_json_value()),
        },
        Err(err) => err_out(format!("Hook installation failed: {err}")),
    }
}

fn err_out(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}
