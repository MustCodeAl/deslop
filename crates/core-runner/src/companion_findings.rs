//! Ingests structured findings from installed companion tools (`cargo deslopfy`, `deslop-please`,
//! `tokensave`, and `anti-slop`) into `deslop`'s unified `Vec<Finding>` pipeline.

use std::collections::BTreeSet;
use std::path::Path;

use core_contract::types::{Finding, Lang, Layer, Severity};
use core_io::run_command_bounded;
use serde_json::Value;

use crate::companion_antislop::collect_antislop_findings;
use crate::companion_deep_tools::collect_deep_companion_findings;
use crate::companion_deslop_please::collect_deslop_please_findings;
use crate::companion_rust_ecosystem::collect_rust_ecosystem_findings;
use crate::companion_tokensave::collect_tokensave_findings;
use crate::companion_util::{
    WorkspaceFiles, extract_items_array, first_str, first_usize, nested_str, nested_usize,
    normalize_path, normalize_rule_id, parse_severity,
};

const DESLOPFY_TIMEOUT_MS: u64 = 30_000;

const SKIPPED_PATH_PREFIXES: &[&str] = &[
    ".git/",
    "target/",
    "node_modules/",
    "dist/",
    "build/",
    "vendor/",
];

/// Collects normalized findings from installed companion tools (`cargo deslopfy --format json`,
/// `deslop-please --json`, `tokensave`, and `anti-slop`), honoring `lang_filter`, `changed_files`,
/// `exclude_dirs`, `disabled_rules`, and deduplication.
#[must_use]
pub(crate) fn collect_companion_findings(
    root: &Path,
    workspace_files: WorkspaceFiles,
    changed_files: Option<&BTreeSet<&str>>,
    exclude_dirs: &[String],
    lang_filter: Option<Lang>,
    disabled_rules: &BTreeSet<&str>,
    min_cov_lines: Option<u8>,
) -> Vec<Finding> {
    if std::env::var_os("DESLOP_SKIP_EXTERNAL_FINDINGS").is_some() {
        return Vec::new();
    }

    let run_rust = lang_filter.is_none() || lang_filter == Some(Lang::Rust);
    let mut findings = Vec::new();
    std::thread::scope(|scope| {
        let h_deslopfy = scope.spawn(|| {
            if run_rust {
                collect_deslopfy_findings(root)
            } else {
                Vec::new()
            }
        });
        let h_rust_eco = scope.spawn(|| {
            if run_rust {
                collect_rust_ecosystem_findings(root)
            } else {
                Vec::new()
            }
        });
        let h_deep = scope.spawn(|| collect_deep_companion_findings(root, min_cov_lines));
        let h_please = scope.spawn(|| collect_deslop_please_findings(root, lang_filter));
        let h_tokensave = scope.spawn(|| collect_tokensave_findings(root, workspace_files));
        let h_antislop = scope.spawn(|| collect_antislop_findings(root));

        for handle in [
            h_deslopfy,
            h_rust_eco,
            h_deep,
            h_please,
            h_tokensave,
            h_antislop,
        ] {
            if let Ok(batch) = handle.join() {
                findings.extend(batch);
            }
        }
    });

    let mut seen: BTreeSet<(String, String, usize)> = BTreeSet::new();
    findings
        .into_iter()
        .filter(|f| !disabled_rules.contains(f.rule_id.as_str()))
        .filter(|f| !is_excluded_path(&f.file, exclude_dirs))
        .filter(|f| lang_filter.is_none_or(|lang| f.lang == lang))
        .filter(|f| changed_files.is_none_or(|set| f.file == "." || set.contains(f.file.as_str())))
        .filter(|f| seen.insert((f.rule_id.clone(), f.file.clone(), f.line)))
        .collect()
}

fn is_excluded_path(rel: &str, exclude_dirs: &[String]) -> bool {
    if rel == "." || rel == ".tokensave" || rel == "deslopfy.toml" {
        return false;
    }
    if SKIPPED_PATH_PREFIXES
        .iter()
        .any(|prefix| rel.starts_with(prefix))
    {
        return true;
    }
    exclude_dirs.iter().any(|dir| {
        let trimmed = dir.trim().trim_matches('/');
        !trimmed.is_empty()
            && (rel == trimmed
                || rel
                    .strip_prefix(trimmed)
                    .is_some_and(|rest| rest.starts_with('/')))
    })
}

/// Runs `cargo deslopfy --format json` when `cargo-deslopfy` is installed in a Cargo workspace.
#[must_use]
pub(crate) fn collect_deslopfy_findings(root: &Path) -> Vec<Finding> {
    if !root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    if !root.join("Cargo.lock").is_file() && !root.join("deslopfy.toml").is_file() {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded(
        "cargo-deslopfy",
        &["deslopfy", "--format", "json"],
        root,
        DESLOPFY_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_deslopfy_json(root, &out.stdout)
}

/// Parses `cargo deslopfy --format json` stdout into `deslop` `Finding` entries,
/// covering `findings`, `stale_baseline`, `disabled_core`, and file-level analysis errors.
#[must_use]
pub(crate) fn parse_deslopfy_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    if let Some(items) = extract_items_array(&val, &["findings", "diagnostics", "issues"]) {
        out.extend(items.iter().filter_map(|i| parse_deslopfy_item(root, i)));
    }
    if let Some(obj) = val.as_object() {
        if let Some(stale) = obj.get("stale_baseline").and_then(Value::as_array) {
            out.extend(stale.iter().map(|i| parse_stale_baseline_item(root, i)));
        }
        if let Some(disabled) = obj.get("disabled_core").and_then(Value::as_array) {
            out.extend(disabled.iter().filter_map(parse_disabled_core_item));
        }
        if let Some(files) = obj.get("files").and_then(Value::as_array) {
            out.extend(files.iter().filter_map(|f| parse_file_error_item(root, f)));
        }
    }
    out
}

fn parse_deslopfy_item(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    let raw_rule = first_str(obj, &["rule_id", "rule", "code", "lint", "id"]).unwrap_or("FINDING");
    let rule_id = normalize_rule_id("DESLOPFY_", raw_rule);
    let raw_file = first_str(obj, &["file", "path", "file_path"])
        .or_else(|| nested_str(obj, "location", &["file", "path"]))
        .or_else(|| nested_str(obj, "span", &["file", "path"]))
        .unwrap_or(".");
    let file = normalize_path(root, raw_file);
    let line = first_usize(obj, &["line", "line_number", "start_line"])
        .or_else(|| nested_usize(obj, "location", &["line", "start_line"]))
        .or_else(|| nested_usize(obj, "span", &["line", "start_line"]))
        .unwrap_or(1)
        .max(1);
    let severity = parse_severity(first_str(obj, &["severity", "level"]).unwrap_or("warning"));
    let what = first_str(obj, &["message", "what", "description", "title"])
        .unwrap_or("Reported by cargo deslopfy.")
        .to_string();
    let why = first_str(obj, &["why", "rationale", "category"])
        .unwrap_or(
            "Detected by cargo-deslopfy deterministic Rust AI-slop and bug-pattern analysis.",
        )
        .to_string();
    let fix = first_str(obj, &["fix", "help", "suggestion", "remediation"])
        .unwrap_or("Address the cargo-deslopfy finding or configure deslopfy.toml.")
        .to_string();
    let snippet = first_str(obj, &["snippet", "code_snippet", "source"])
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

    Some(Finding {
        rule_id,
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity,
        file,
        line,
        what,
        why,
        fix,
        snippet,
    })
}

fn parse_stale_baseline_item(root: &Path, item: &Value) -> Finding {
    if let Some(obj) = item.as_object() {
        let raw_file = first_str(obj, &["file", "path", "file_path"]).unwrap_or(".");
        let rule = first_str(obj, &["rule", "rule_id", "code"]).unwrap_or("unknown");
        let line = first_usize(obj, &["line", "line_number"])
            .unwrap_or(1)
            .max(1);
        return Finding {
            rule_id: "DESLOPFY_STALE_BASELINE".to_string(),
            lang: Lang::Rust,
            layer: Layer::BuildD1,
            severity: Severity::Warning,
            file: normalize_path(root, raw_file),
            line,
            what: format!("Stale cargo-deslopfy baseline entry for rule '{rule}'."),
            why: "Stale baseline entries mask future regressions if matching code reappears."
                .to_string(),
            fix: "Refresh or prune the deslopfy baseline file to remove resolved entries."
                .to_string(),
            snippet: rule.to_string(),
        };
    }
    let label = item.as_str().unwrap_or("entry");
    Finding {
        rule_id: "DESLOPFY_STALE_BASELINE".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: ".".to_string(),
        line: 1,
        what: format!("Stale cargo-deslopfy baseline entry: '{label}'."),
        why: "Stale baseline entries mask future regressions if matching code reappears."
            .to_string(),
        fix: "Refresh or prune the deslopfy baseline file to remove resolved entries.".to_string(),
        snippet: label.to_string(),
    }
}

fn parse_disabled_core_item(item: &Value) -> Option<Finding> {
    let rule = item
        .as_str()
        .or_else(|| {
            item.as_object()
                .and_then(|o| first_str(o, &["rule", "rule_id", "id", "name"]))
        })?
        .trim();
    if rule.is_empty() {
        return None;
    }
    Some(Finding {
        rule_id: "DESLOPFY_DISABLED_CORE".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: "deslopfy.toml".to_string(),
        line: 1,
        what: format!("Core cargo-deslopfy rule '{rule}' is disabled in project configuration."),
        why: "Disabling core deslopfy rules weakens deterministic AI-slop and bug detection."
            .to_string(),
        fix: "Re-enable the core rule in deslopfy.toml or record a scoped waiver.".to_string(),
        snippet: rule.to_string(),
    })
}

fn parse_file_error_item(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    let err = first_str(obj, &["error", "parse_error", "failure"])?;
    let raw_file = first_str(obj, &["file", "path", "file_path"]).unwrap_or(".");
    Some(Finding {
        rule_id: "DESLOPFY_FILE_ERROR".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: normalize_path(root, raw_file),
        line: 1,
        what: format!("cargo-deslopfy could not analyze file: {err}"),
        why: "Unparsed files bypass cargo-deslopfy's static checks.".to_string(),
        fix: "Fix syntax or I/O issues so cargo-deslopfy can analyze this file.".to_string(),
        snippet: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deslopfy_findings_stale_baseline_and_disabled_core() {
        let json = r#"{
            "findings": [
                {
                    "rule": "swallowed-error",
                    "file": "src/lib.rs",
                    "line": 42,
                    "severity": "error",
                    "message": "Error discarded in match arm",
                    "help": "Propagate the error with ?"
                }
            ],
            "stale_baseline": [
                { "rule": "redundant-clone", "file": "src/old.rs", "line": 9 }
            ],
            "disabled_core": ["silent-panic"],
            "files": [
                { "path": "src/broken.rs", "error": "unexpected token" }
            ]
        }"#;
        let parsed = parse_deslopfy_json(Path::new("/repo"), json);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].rule_id, "DESLOPFY_SWALLOWED_ERROR");
        assert_eq!(parsed[1].rule_id, "DESLOPFY_STALE_BASELINE");
        assert_eq!(parsed[1].file, "src/old.rs");
        assert_eq!(parsed[2].rule_id, "DESLOPFY_DISABLED_CORE");
        assert_eq!(parsed[3].rule_id, "DESLOPFY_FILE_ERROR");
        assert_eq!(parsed[3].file, "src/broken.rs");
    }
}
