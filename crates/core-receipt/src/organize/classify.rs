//! Deterministic facet classifiers and false-positive heuristics for findings.

use core_contract::types::{Finding, Layer, Severity};

pub(super) fn classify_type(id: &str) -> &'static str {
    if id.starts_with("SEC_")
        || id.starts_with("CARGO_AUDIT_")
        || id.starts_with("CARGO_VET_")
        || id.starts_with("CARGO_GEIGER_")
        || id.starts_with("CARGO_CAREFUL_")
        || id.contains("UNSAFE")
        || id.contains("INJECTION")
        || id.contains("SECRET")
        || id.contains("FFI")
        || id.contains("ASM")
    {
        "security"
    } else if id.starts_with("CARGO_ANNEAL_") || id.starts_with("RUST_ANYTHING_") {
        "verification"
    } else if id.starts_with("CARGO_LLVM_COV_") {
        "coverage"
    } else if id.starts_with("CARGO_MUTANTS_") {
        "testing"
    } else if id.starts_with("FAST_ANYTHING_") {
        "performance"
    } else if id.starts_with("CARGO_HAKARI_") {
        "build"
    } else if id.contains("WAIVER") {
        "waiver"
    } else if id.contains("CYCLE")
        || id.contains("CIRCULAR")
        || id.contains("LAYER")
        || id.contains("DSM")
        || id.contains("FAN_IN")
        || id.contains("FAN_OUT")
        || id.contains("SHALLOW")
        || id.contains("WIRE")
        || id.contains("CONTRACT")
    {
        "architecture"
    } else if id.contains("COMPLEXITY")
        || id.contains("TOO_LONG")
        || id.contains("FUNCTION_LINES")
        || id.contains("NESTING")
    {
        "complexity"
    } else if id.contains("UNWRAP")
        || id.contains("EXPECT")
        || id.contains("PANIC")
        || id.contains("ERR")
        || id.contains("NIL")
        || id.contains("DROP")
        || id.contains("SILENT")
    {
        "reliability"
    } else if id.contains("DEAD")
        || id.contains("UNUSED")
        || id.contains("STALE")
        || id.contains("DUP")
        || id.contains("CLONE")
    {
        "dead-code"
    } else {
        "hygiene"
    }
}

pub(super) fn classify_tool(id: &str) -> &'static str {
    if id.starts_with("TOKENSAVE_") {
        "tokensave"
    } else if id.starts_with("DESLOPFY_") {
        "deslopfy"
    } else if id.starts_with("DESLOP_PLEASE_") {
        "deslop-please"
    } else if id.starts_with("ANTISLOP_") {
        "antislop"
    } else if id.starts_with("CARGO_AUDIT_") {
        "cargo-audit"
    } else if id.starts_with("CARGO_GEIGER_") {
        "cargo-geiger"
    } else if id.starts_with("CARGO_LLVM_COV_") {
        "cargo-llvm-cov"
    } else if id.starts_with("CARGO_MUTANTS_") {
        "cargo-mutants"
    } else if id.starts_with("CARGO_CAREFUL_") {
        "cargo-careful"
    } else if id.starts_with("CARGO_ANNEAL_") {
        "cargo-anneal"
    } else if id.starts_with("CARGO_HAKARI_") {
        "cargo-hakari"
    } else if id.starts_with("CARGO_VET_") {
        "cargo-vet"
    } else if id.starts_with("RUST_ANYTHING_") {
        "rust-anything"
    } else if id.starts_with("FAST_ANYTHING_") {
        "fast-anything"
    } else if id.starts_with("CUSTOM_") || id.starts_with("PROJ_") {
        "custom-rule"
    } else {
        "deslop"
    }
}

pub(super) fn classify_complexity(id: &str) -> &'static str {
    if id.contains("TOO_LONG")
        || id.contains("FUNCTION_LINES")
        || id.contains("CYCLE")
        || id.contains("CIRCULAR")
        || id.contains("LAYER")
        || id.contains("DSM")
        || id.contains("SHALLOW")
        || id.contains("FAN_IN")
        || id.contains("FAN_OUT")
        || id.contains("COMPLEXITY")
    {
        "structural"
    } else if id.contains("DBG")
        || id.contains("CONSOLE")
        || id.contains("TODO")
        || id.contains("ALLOW_ATTR")
        || id.contains("DEAD")
        || id.contains("UNUSED")
        || id.contains("STALE")
        || id.contains("EXPIRED_WAIVER")
    {
        "trivial"
    } else {
        "moderate"
    }
}

pub(super) fn classify_stage(layer: Layer, id: &str) -> &'static str {
    if id.starts_with("TOKENSAVE_Q_") || id.contains("DIFF") {
        return "pre-pr";
    }
    match layer {
        Layer::StaticD0 => "pre-commit",
        Layer::BuildD1 => "post-build",
        Layer::RuntimeD2 => "pre-pr",
        Layer::AiAuditA1 => "review",
    }
}

fn is_non_prod_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("/tests/")
        || lower.starts_with("tests/")
        || lower.contains("/fixtures/")
        || lower.contains("/testdata/")
        || lower.contains("/examples/")
        || lower.contains("/mocks/")
        || lower.contains(".gen.")
        || lower.contains("_generated")
        || lower.ends_with("_test.rs")
        || lower.ends_with("_test.go")
        || lower.ends_with(".test.ts")
        || lower.ends_with(".spec.ts")
}

fn is_shared_utility_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("core-")
        || lower.contains("/util")
        || lower.contains("/common")
        || lower.contains("/shared")
        || lower.ends_with("/config.rs")
        || lower.ends_with("/exec.rs")
        || lower.ends_with("/fs.rs")
        || lower.ends_with("/types.rs")
}

pub(super) fn classify_certainty_and_fp(
    f: &Finding,
    tool: &'static str,
) -> (&'static str, bool, Option<&'static str>) {
    let id = f.rule_id.as_str();
    if f.what.contains("[unmatched rename/move]") {
        return (
            "low",
            true,
            Some(
                "rename/move diff artifact; verify against actual logic change before refactoring",
            ),
        );
    }
    if id.contains("FAN_IN") && is_shared_utility_path(&f.file) {
        return (
            "low",
            true,
            Some("shared core utility module naturally attracts high fan-in"),
        );
    }
    if is_non_prod_path(&f.file) && f.severity == Severity::Warning {
        return (
            "low",
            true,
            Some("warning in test, fixture, example, or generated path"),
        );
    }
    let is_heuristic = id.contains("FAN_IN")
        || id.contains("FAN_OUT")
        || id.contains("SHALLOW")
        || id.contains("COMPLEXITY")
        || id.contains("CLONE")
        || id.contains("DUP");
    if is_heuristic && f.severity == Severity::Warning {
        return (
            "low",
            true,
            Some("heuristic metric warning; confirm real maintainability impact before editing"),
        );
    }
    if f.severity == Severity::Error
        || id.starts_with("SEC_")
        || id.contains("UNSAFE")
        || id.contains("UNWRAP")
        || id.contains("EXPIRED_WAIVER")
    {
        return ("high", false, None);
    }
    if tool != "deslop" || f.severity == Severity::Warning {
        return ("medium", false, None);
    }
    ("high", false, None)
}

pub(super) fn extract_directory(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." {
        return ".".to_string();
    }
    match trimmed.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => dir.to_string(),
        _ => ".".to_string(),
    }
}

pub(super) fn extract_workspace(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." {
        return "workspace-root".to_string();
    }
    let mut parts = trimmed.split('/');
    let Some(first) = parts.next() else {
        return "workspace-root".to_string();
    };
    if matches!(
        first,
        "crates" | "packages" | "apps" | "services" | "libs" | "cmd" | "internal"
    ) && let Some(member) = parts.next()
    {
        return format!("{first}/{member}");
    }
    if first == "src" || parts.next().is_none() {
        return "root".to_string();
    }
    first.to_string()
}
