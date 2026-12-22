//! Ingests structured findings from `tokensave` (`quality-diff`, `verify`, and `status`)
//! into `deslop`'s unified `Vec<Finding>` pipeline.

use std::path::Path;

use core_contract::types::{Finding, Lang, Layer, Severity};
use core_io::{probe_tool, run_command_bounded};
use serde_json::Value;

use crate::companion_util::{
    WorkspaceFiles, extract_items_array, first_str, first_usize, infer_lang_from_path, nested_str,
    nested_usize, normalize_path, normalize_rule_id, parse_severity,
};

const TOKENSAVE_TIMEOUT_MS: u64 = 15_000;
const MIN_HEALTH_SCORE: usize = 6_000;

/// Collects findings from `tokensave quality-diff`, `tokensave verify`, and `tokensave status`
/// when `tokensave` is installed and `.tokensave/` is initialized.
#[must_use]
pub(crate) fn collect_tokensave_findings(
    root: &Path,
    workspace_files: WorkspaceFiles,
) -> Vec<Finding> {
    if !root.join(".tokensave").is_dir() {
        return Vec::new();
    }
    if probe_tool("tokensave", "--version", root).is_none() {
        return Vec::new();
    }

    let mut out = Vec::new();
    if let Some(base) = resolve_tokensave_base_branch(root)
        && let Ok(diff) = run_command_bounded(
            "tokensave",
            &[
                "quality-diff",
                "--base",
                &base,
                "--target",
                "HEAD",
                "--json",
            ],
            root,
            TOKENSAVE_TIMEOUT_MS,
        )
        && !diff.timed_out
        && !diff.stdout.trim().is_empty()
    {
        out.extend(parse_tokensave_quality_json(root, &diff.stdout));
    }

    if let Ok(verify) = run_command_bounded(
        "tokensave",
        &["verify", "--json"],
        root,
        TOKENSAVE_TIMEOUT_MS,
    ) && !verify.timed_out
        && !verify.stdout.trim().is_empty()
    {
        out.extend(parse_tokensave_verify_json(root, &verify.stdout));
    }

    if let Ok(status) = run_command_bounded(
        "tokensave",
        &["status", "--json"],
        root,
        TOKENSAVE_TIMEOUT_MS,
    ) && !status.timed_out
        && !status.stdout.trim().is_empty()
    {
        out.extend(parse_tokensave_status_json(&status.stdout, workspace_files));
    }

    out
}

/// Parses `tokensave quality-diff --json` stdout into `deslop` `Finding` entries
/// for new/worsened regressions and incomplete/stale diffs.
#[must_use]
pub(crate) fn parse_tokensave_quality_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(items) = extract_items_array(&val, &["findings", "diagnostics", "regressions"]) {
        out.extend(items.iter().filter_map(|i| parse_tokensave_item(root, i)));
    }
    if let Some(obj) = val.as_object()
        && obj.get("complete").and_then(Value::as_bool) == Some(false)
    {
        let base_ref = first_str(obj, &["base", "base_branch", "base_ref", "base_sha"]);
        let head_ref = first_str(obj, &["head", "target", "target_branch", "head_sha"]);
        let reason = first_str(obj, &["reason", "message", "error"]);
        let detail = match (base_ref, head_ref) {
            (Some(b), Some(h)) => format!(" ({b} -> {h})"),
            (Some(b), None) => format!(" (base: {b})"),
            (None, Some(h)) => format!(" (head: {h})"),
            (None, None) => String::new(),
        };
        let suffix = reason.map_or_else(String::new, |r| format!(": {r}"));
        out.push(Finding {
            rule_id: "TOKENSAVE_INCOMPLETE_DIFF".to_string(),
            lang: Lang::Agnostic,
            layer: Layer::StaticD0,
            severity: Severity::Warning,
            file: ".tokensave".to_string(),
            line: 1,
            what: format!(
                "tokensave quality-diff reported an incomplete or stale branch comparison{detail}{suffix}."
            ),
            why: "Stale or incomplete graph snapshots can miss complexity or coupling regressions."
                .to_string(),
            fix: "Run `tokensave sync` on the base and target branches before re-checking."
                .to_string(),
            snippet: String::new(),
        });
    }
    out
}

/// Parses `tokensave verify --json` stdout for stale index files or database integrity failures.
#[must_use]
pub(crate) fn parse_tokensave_verify_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let Some(obj) = val.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();

    let ok_flag = obj
        .get("ok")
        .or_else(|| obj.get("valid"))
        .and_then(Value::as_bool);
    let err_count = obj
        .get("errors")
        .or_else(|| obj.get("issues"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if ok_flag == Some(false) || err_count > 0 {
        out.push(Finding {
            rule_id: "TOKENSAVE_INDEX_INTEGRITY".to_string(),
            lang: Lang::Agnostic,
            layer: Layer::StaticD0,
            severity: Severity::Error,
            file: ".tokensave".to_string(),
            line: 1,
            what: format!(
                "tokensave verify detected index integrity issues ({err_count} reported)."
            ),
            why: "A corrupted code graph produces unreliable symbol, impact, and quality checks."
                .to_string(),
            fix: "Rebuild the local code graph with `tokensave sync --force`.".to_string(),
            snippet: String::new(),
        });
    }

    for key in [
        "stale_files",
        "modified_files",
        "missing_files",
        "unindexed_files",
    ] {
        if let Some(arr) = obj.get(key).and_then(Value::as_array) {
            for entry in arr.iter().take(10) {
                let raw_opt = entry.as_str().or_else(|| {
                    entry
                        .as_object()
                        .and_then(|o| first_str(o, &["file", "path", "file_path"]))
                });
                if let Some(raw_file) = raw_opt {
                    let file = normalize_path(root, raw_file);
                    out.push(Finding {
                        rule_id: "TOKENSAVE_STALE_INDEX".to_string(),
                        lang: infer_lang_from_path(&file),
                        layer: Layer::StaticD0,
                        severity: Severity::Warning,
                        file,
                        line: 1,
                        what: format!("tokensave index is stale ({key}): '{raw_file}'."),
                        why: "Out-of-date graph entries cause agents and quality diffs to read stale symbols."
                            .to_string(),
                        fix: "Run `tokensave sync` to refresh the local semantic code graph."
                            .to_string(),
                        snippet: key.to_string(),
                    });
                }
            }
        }
    }
    out
}

/// Parses `tokensave status --json` stdout for code-health, dead-code, cycle, or empty-index signals.
#[must_use]
pub(crate) fn parse_tokensave_status_json(
    stdout: &str,
    workspace_files: WorkspaceFiles,
) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let Some(obj) = val.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();

    if let Some(cycles) = first_usize(
        obj,
        &[
            "circular_dependencies",
            "cycles",
            "cyclic_edges",
            "cycle_count",
        ],
    ) && cycles > 0
    {
        out.push(Finding {
            rule_id: "TOKENSAVE_CIRCULAR_DEPS".to_string(),
            lang: Lang::Agnostic,
            layer: Layer::StaticD0,
            severity: Severity::Warning,
            file: ".".to_string(),
            line: 1,
            what: format!("tokensave graph reports {cycles} circular dependency edge(s)."),
            why: "Circular file dependencies break layered architecture and inflate change blast radius."
                .to_string(),
            fix: "Inspect cycles with `tokensave_circular` or `tokensave_dsm` and break the loop."
                .to_string(),
            snippet: format!("cycles={cycles}"),
        });
    }

    if let Some(dead) = first_usize(obj, &["dead_code", "dead_symbols", "unreachable_symbols"])
        && dead > 0
    {
        out.push(Finding {
            rule_id: "TOKENSAVE_DEAD_CODE".to_string(),
            lang: Lang::Agnostic,
            layer: Layer::StaticD0,
            severity: Severity::Warning,
            file: ".".to_string(),
            line: 1,
            what: format!("tokensave graph reports {dead} unreachable/dead symbol(s)."),
            why: "Dead symbols add maintenance overhead and confuse AI agent symbol search."
                .to_string(),
            fix: "Inspect unreachable symbols via `tokensave_dead_code` and prune unused code."
                .to_string(),
            snippet: format!("dead_code={dead}"),
        });
    }

    if let Some(health) = first_usize(obj, &["health_score", "health"])
        && health < MIN_HEALTH_SCORE
    {
        out.push(Finding {
            rule_id: "TOKENSAVE_LOW_HEALTH".to_string(),
            lang: Lang::Agnostic,
            layer: Layer::StaticD0,
            severity: Severity::Warning,
            file: ".".to_string(),
            line: 1,
            what: format!(
                "tokensave composite code-health score is {health}/10000 (below {MIN_HEALTH_SCORE})."
            ),
            why: "Low composite health signals elevated coupling, nesting depth, or redundancy."
                .to_string(),
            fix: "Run `tokensave_health` and `tokensave_dsm` to target the highest-impact hotspots."
                .to_string(),
            snippet: format!("health={health}"),
        });
    }

    if workspace_files == WorkspaceFiles::HasSources
        && first_usize(obj, &["files", "file_count", "indexed_files"]) == Some(0)
    {
        out.push(Finding {
            rule_id: "TOKENSAVE_EMPTY_INDEX".to_string(),
            lang: Lang::Agnostic,
            layer: Layer::StaticD0,
            severity: Severity::Warning,
            file: ".tokensave".to_string(),
            line: 1,
            what: "tokensave index contains 0 indexed files.".to_string(),
            why: "An empty code graph provides no semantic intelligence or quality coverage."
                .to_string(),
            fix: "Run `tokensave sync --force` to populate the local code graph.".to_string(),
            snippet: String::new(),
        });
    }

    out
}

fn parse_tokensave_item(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    if let Some(status) = first_str(obj, &["classification", "status", "change", "kind"]) {
        let lower = status.to_ascii_lowercase();
        if !matches!(lower.as_str(), "new" | "worsened" | "regression") {
            return None;
        }
    }
    let raw_code = first_str(obj, &["code", "rule_id", "rule", "id"]).unwrap_or("QUALITY");
    let rule_id = normalize_rule_id("TOKENSAVE_", raw_code);
    let raw_file = first_str(obj, &["file", "path", "file_path"])
        .or_else(|| nested_str(obj, "location", &["file", "path"]))
        .or_else(|| nested_str(obj, "target_location", &["file", "path"]))
        .unwrap_or(".");
    let file = normalize_path(root, raw_file);
    let line = first_usize(obj, &["line", "start_line"])
        .or_else(|| nested_usize(obj, "location", &["line", "start_line"]))
        .or_else(|| nested_usize(obj, "target_location", &["line", "start_line"]))
        .unwrap_or(1)
        .max(1);
    let severity = parse_severity(first_str(obj, &["severity", "level"]).unwrap_or("warning"));
    let what = build_tokensave_what(obj);
    let snippet = first_str(obj, &["identity", "symbol", "name"])
        .unwrap_or("")
        .to_string();

    Some(Finding {
        rule_id,
        lang: infer_lang_from_path(&file),
        layer: Layer::StaticD0,
        severity,
        file,
        line,
        what,
        why: "Detected by tokensave semantic code-graph quality-diff regression analysis."
            .to_string(),
        fix: "Reduce complexity, function length, fan-out, or cyclic file dependencies flagged by `tokensave quality-diff`."
            .to_string(),
        snippet,
    })
}

fn build_tokensave_what(obj: &serde_json::Map<String, Value>) -> String {
    if let Some(msg) = first_str(obj, &["message", "what", "description"]) {
        return msg.to_string();
    }
    let status = first_str(obj, &["classification", "status"]).unwrap_or("regression");
    let badge = if status.eq_ignore_ascii_case("new") {
        "+"
    } else {
        "↑"
    };
    let ident = first_str(obj, &["identity", "symbol", "name"]).unwrap_or("symbol");
    let conf = first_str(obj, &["confidence"]).unwrap_or("");
    let conf_note = if conf == "unmatched" {
        " [unmatched rename/move]"
    } else {
        ""
    };
    let base_val = obj.get("base_value").or_else(|| obj.get("base"));
    let target_val = obj.get("target_value").or_else(|| obj.get("target"));
    match (base_val, target_val) {
        (Some(b), Some(t)) => format!("{badge} '{ident}': {b} -> {t}{conf_note}"),
        _ => format!("{badge} '{ident}'{conf_note}"),
    }
}

fn resolve_tokensave_base_branch(root: &Path) -> Option<String> {
    let head = run_command_bounded("git", &["rev-parse", "--abbrev-ref", "HEAD"], root, 3_000)
        .ok()
        .filter(|o| o.exit_code == Some(0))
        .map(|o| o.stdout.trim().to_string())
        .filter(|s| !s.is_empty() && s != "HEAD")?;

    if let Ok(sym) = run_command_bounded(
        "git",
        &["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"],
        root,
        3_000,
    ) && sym.exit_code == Some(0)
        && let Some(branch) = sym.stdout.trim().strip_prefix("refs/remotes/origin/")
        && !branch.is_empty()
        && branch != head
    {
        return Some(branch.to_string());
    }

    for candidate in ["main", "master"] {
        if candidate == head {
            continue;
        }
        let exists = run_command_bounded(
            "git",
            &["rev-parse", "--verify", "--quiet", candidate],
            root,
            3_000,
        )
        .is_ok_and(|o| o.exit_code == Some(0));
        if exists {
            return Some(candidate.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tokensave_quality_diff_and_incomplete_flag() {
        let json = r#"{
            "complete": false,
            "findings": [
                {
                    "code": "Q_COMPLEXITY_CYCLOMATIC",
                    "classification": "new",
                    "confidence": "unmatched",
                    "severity": "warning",
                    "identity": "crate::parse::run",
                    "base_value": 8,
                    "target_value": 14,
                    "location": { "file": "crates/core-runner/src/runner.rs", "line": 120 }
                },
                {
                    "code": "Q_FUNCTION_LINES",
                    "classification": "resolved",
                    "severity": "warning",
                    "identity": "crate::old::fn_x",
                    "location": { "file": "crates/core-runner/src/old.rs", "line": 10 }
                }
            ]
        }"#;
        let parsed = parse_tokensave_quality_json(Path::new("/repo"), json);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].rule_id, "TOKENSAVE_Q_COMPLEXITY_CYCLOMATIC");
        assert!(parsed[0].what.contains("unmatched"));
        assert_eq!(parsed[1].rule_id, "TOKENSAVE_INCOMPLETE_DIFF");
    }

    #[test]
    fn parses_tokensave_verify_and_status_findings() {
        let verify_json = r#"{
            "ok": false,
            "errors": ["corrupt page"],
            "stale_files": ["src/main.rs"]
        }"#;
        let v = parse_tokensave_verify_json(Path::new("/repo"), verify_json);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].rule_id, "TOKENSAVE_INDEX_INTEGRITY");
        assert_eq!(v[0].severity, Severity::Error);
        assert_eq!(v[1].rule_id, "TOKENSAVE_STALE_INDEX");
        assert_eq!(v[1].file, "src/main.rs");

        let status_json = r#"{
            "files": 120,
            "circular_dependencies": 3,
            "dead_code": 7,
            "health_score": 4800
        }"#;
        let s = parse_tokensave_status_json(status_json, WorkspaceFiles::HasSources);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].rule_id, "TOKENSAVE_CIRCULAR_DEPS");
        assert_eq!(s[1].rule_id, "TOKENSAVE_DEAD_CODE");
        assert_eq!(s[2].rule_id, "TOKENSAVE_LOW_HEALTH");
    }
}
