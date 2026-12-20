//! Ingests structured architecture findings from `deslop-please` (v0.3.0+ `--json`)
//! across Rust, Go, and TypeScript/JavaScript into `deslop`'s unified `Vec<Finding>` pipeline.

use std::path::Path;

use core_contract::types::{Finding, Lang, Layer, Severity};
use core_io::{probe_tool, run_command_bounded};
use serde_json::Value;

use crate::companion_util::{
    extract_items_array, first_str, first_usize, infer_lang_from_path, normalize_path,
    normalize_rule_id,
};

const DESLOP_PLEASE_TIMEOUT_MS: u64 = 25_000;

/// Runs `deslop-please --json` when installed and converts diagnostics into `DESLOP_PLEASE_*` findings.
#[must_use]
pub(crate) fn collect_deslop_please_findings(
    root: &Path,
    lang_filter: Option<Lang>,
) -> Vec<Finding> {
    if matches!(lang_filter, Some(Lang::CrossWire | Lang::Agnostic)) {
        return Vec::new();
    }
    let has_manifest = root.join("Cargo.toml").is_file()
        || root.join("go.mod").is_file()
        || root.join("package.json").is_file()
        || root.join("tsconfig.json").is_file();
    if !has_manifest {
        return Vec::new();
    }
    if probe_tool("deslop-please", "--version", root).is_none() {
        return Vec::new();
    }

    let mut args = vec!["--json"];
    if let Some(lang) = lang_filter {
        let cli_lang = match lang {
            Lang::Rust => Some("rust"),
            Lang::Go => Some("go"),
            Lang::TypeScript => Some("typescript"),
            Lang::CrossWire | Lang::Agnostic => None,
        };
        if let Some(flag_val) = cli_lang {
            args.push("--lang");
            args.push(flag_val);
        }
    }
    if root.join(".deslop-please.allow").is_file() {
        args.push("--allow");
        args.push(".deslop-please.allow");
    }

    let Ok(out) = run_command_bounded("deslop-please", &args, root, DESLOP_PLEASE_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_deslop_please_json(root, &out.stdout)
}

/// Parses `deslop-please --json` stdout into normalized `DESLOP_PLEASE_*` `Finding` entries.
#[must_use]
pub(crate) fn parse_deslop_please_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let Some(items) = extract_items_array(&val, &["diagnostics", "findings"]) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| parse_diagnostic(root, item))
        .collect()
}

fn parse_diagnostic(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    let raw_lint = first_str(obj, &["lint", "rule", "code"]).unwrap_or("FINDING");
    let rule_id = normalize_rule_id("DESLOP_PLEASE_", raw_lint);
    let raw_file = first_str(obj, &["file", "path"]).unwrap_or(".");
    let file = normalize_path(root, raw_file);
    let line = first_usize(obj, &["line", "start_line"])
        .unwrap_or(1)
        .max(1);
    let message = first_str(obj, &["message", "what"])
        .unwrap_or("Structural architecture issue reported by deslop-please.")
        .to_string();
    let note_preview = obj
        .get("notes")
        .and_then(Value::as_array)
        .and_then(|notes| notes.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let (why, fix) = lint_guidance(raw_lint);
    let lang = infer_lang_from_path(&file);

    Some(Finding {
        rule_id,
        lang,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file,
        line,
        what: message,
        why: why.to_string(),
        fix: fix.to_string(),
        snippet: note_preview,
    })
}

fn lint_guidance(lint: &str) -> (&'static str, &'static str) {
    match lint.trim().to_ascii_lowercase().as_str() {
        "module-cycle" | "tangle" => (
            "Cyclic module dependencies couple layers together and make isolated changes fragile.",
            "Break the cycle by extracting shared types/helpers into a lower leaf module.",
        ),
        "field-leak" => (
            "Exposing internal struct fields across modules leaks representation details.",
            "Hide leaked fields behind a narrow method interface on the owning module.",
        ),
        "shallow-module" => (
            "A shallow module exposes too many tiny entry points relative to its hidden logic.",
            "Collapse thin wrappers into a deeper module with a smaller, cohesive public API.",
        ),
        "wide-directory" => (
            "Too many sibling files in one directory dilute module boundaries.",
            "Group related files into cohesive submodules with narrow re-exports.",
        ),
        "long-file" => (
            "Oversized source files mix unrelated responsibilities and slow down reviews.",
            "Split unrelated responsibilities into focused submodules.",
        ),
        "time-in-test" => (
            "Sleeping or reading wall-clock time in tests creates flaky, timing-dependent failures.",
            "Wait on an explicit condition/channel or inject a deterministic clock.",
        ),
        _ => (
            "Detected by deslop-please structural architecture analysis (deep modules, narrow interfaces).",
            "Refactor the module boundary or record accepted debt via `deslop-please --update-allow .deslop-please.allow`.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deslop_please_v03_json_diagnostics() {
        let json = r#"{
            "ok": false,
            "count": 2,
            "fixed_allowed": 0,
            "diagnostics": [
                {
                    "lint": "module-cycle",
                    "key": "core::a,core::b",
                    "message": "2 modules in `core` use each other in a circle",
                    "notes": ["members: a, b"],
                    "file": "crates/core/src/a.rs",
                    "line": 12
                },
                {
                    "lint": "time-in-test",
                    "key": "web::timing",
                    "message": "test sleeps on wall-clock time",
                    "notes": ["std::thread::sleep"],
                    "file": "web/src/app.test.ts",
                    "line": 44
                }
            ]
        }"#;
        let parsed = parse_deslop_please_json(Path::new("/repo"), json);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].rule_id, "DESLOP_PLEASE_MODULE_CYCLE");
        assert_eq!(parsed[0].lang, Lang::Rust);
        assert_eq!(parsed[0].file, "crates/core/src/a.rs");
        assert_eq!(parsed[0].line, 12);
        assert_eq!(parsed[1].rule_id, "DESLOP_PLEASE_TIME_IN_TEST");
        assert_eq!(parsed[1].lang, Lang::TypeScript);
        assert_eq!(parsed[1].line, 44);
    }
}
