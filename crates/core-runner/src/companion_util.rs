//! Shared JSON extraction, path normalization, and rule-ID helpers for companion-tool ingesters.

use std::path::Path;

use core_contract::types::{Lang, Severity};
use serde_json::Value;

/// Whether the workspace contains discovered source files (prevents empty-index false positives).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkspaceFiles {
    HasSources,
    Empty,
}

pub(crate) fn extract_items_array<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Vec<Value>> {
    if let Some(arr) = val.as_array() {
        return Some(arr);
    }
    let obj = val.as_object()?;
    for key in keys {
        if let Some(arr) = obj.get(*key).and_then(Value::as_array) {
            return Some(arr);
        }
    }
    None
}

pub(crate) fn first_str<'a>(
    obj: &'a serde_json::Map<String, Value>,
    keys: &[&str],
) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
}

pub(crate) fn nested_str<'a>(
    obj: &'a serde_json::Map<String, Value>,
    parent: &str,
    keys: &[&str],
) -> Option<&'a str> {
    let sub = obj.get(parent)?.as_object()?;
    first_str(sub, keys)
}

pub(crate) fn first_usize(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<usize> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_u64))
        .and_then(|n| usize::try_from(n).ok())
}

pub(crate) fn nested_usize(
    obj: &serde_json::Map<String, Value>,
    parent: &str,
    keys: &[&str],
) -> Option<usize> {
    let sub = obj.get(parent)?.as_object()?;
    first_usize(sub, keys)
}

pub(crate) fn normalize_rule_id(prefix: &str, raw: &str) -> String {
    let upper: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = upper.trim_matches('_');
    if trimmed.starts_with(prefix) {
        trimmed.to_string()
    } else {
        format!("{prefix}{trimmed}")
    }
}

pub(crate) fn normalize_path(root: &Path, raw: &str) -> String {
    let p = Path::new(raw);
    let rel = p.strip_prefix(root).unwrap_or(p);
    let text = rel.to_string_lossy().replace('\\', "/");
    let clean = text.trim_start_matches("./");
    if clean.is_empty() {
        ".".to_string()
    } else {
        clean.to_string()
    }
}

pub(crate) fn parse_severity(raw: &str) -> Severity {
    match raw.trim().to_ascii_lowercase().as_str() {
        "error" | "err" | "high" | "critical" => Severity::Error,
        _ => Severity::Warning,
    }
}

pub(crate) fn infer_lang_from_path(rel: &str) -> Lang {
    if rel.ends_with(".rs") || rel.ends_with("Cargo.toml") {
        Lang::Rust
    } else if rel.ends_with(".go") || rel.ends_with("go.mod") {
        Lang::Go
    } else if rel.ends_with(".ts")
        || rel.ends_with(".tsx")
        || rel.ends_with(".js")
        || rel.ends_with(".jsx")
        || rel.ends_with("package.json")
    {
        Lang::TypeScript
    } else {
        Lang::Agnostic
    }
}
