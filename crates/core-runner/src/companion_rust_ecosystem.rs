//! Structured finding collectors & parsers for Rust ecosystem security, build, and verification
//! tools: `cargo-audit`, `cargo-vet`, `cargo-hakari`, `cargo-geiger`, and `cargo-anneal`.

use std::fs;
use std::path::Path;

use core_contract::types::{Finding, Lang, Layer, Severity};
use core_io::{probe_tool, run_command_bounded};
use serde_json::Value;

use crate::companion_util::{normalize_path, normalize_rule_id};

const FAST_TOOL_TIMEOUT_MS: u64 = 20_000;

/// Collects findings from installed fast Rust ecosystem companions (`cargo-audit`, `cargo-vet`,
/// `cargo-hakari`, cached/enabled `cargo-geiger`, and cached/enabled `cargo-anneal`).
#[must_use]
pub(crate) fn collect_rust_ecosystem_findings(root: &Path) -> Vec<Finding> {
    if !root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend(collect_cargo_audit_findings(root));
    out.extend(collect_cargo_vet_findings(root));
    out.extend(collect_cargo_hakari_findings(root));
    out.extend(collect_cargo_geiger_findings(root));
    out.extend(collect_cargo_anneal_findings(root));
    out
}

fn collect_cargo_audit_findings(root: &Path) -> Vec<Finding> {
    if !root.join("Cargo.lock").is_file() {
        return Vec::new();
    }
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/cargo-audit.json")) {
        return parse_cargo_audit_json(&raw);
    }
    if std::env::var_os("DESLOP_DEEP_FINDINGS").is_none()
        || probe_tool("cargo-audit", "--version", root).is_none()
    {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded("cargo", &["audit", "--json"], root, FAST_TOOL_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_cargo_audit_json(&out.stdout)
}

/// Parses `cargo audit --json` output into `CARGO_AUDIT_*` findings.
#[must_use]
pub(crate) fn parse_cargo_audit_json(stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    if let Some(list) = val
        .get("vulnerabilities")
        .and_then(|v| v.get("list"))
        .and_then(Value::as_array)
    {
        for item in list {
            let advisory = item.get("advisory").unwrap_or(item);
            let adv_id = advisory
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("VULNERABILITY");
            let title = advisory
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("RustSec vulnerability advisory detected");
            let pkg = item
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let ver = item
                .get("package")
                .and_then(|p| p.get("version"))
                .and_then(Value::as_str)
                .unwrap_or("?");
            let patched = item
                .get("versions")
                .and_then(|v| v.get("patched"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let fix = if patched.is_empty() {
                format!("Upgrade or replace `{pkg}` ({ver}) and re-run `cargo audit`.")
            } else {
                format!("Upgrade `{pkg}` from {ver} to patched version ({patched}).")
            };
            out.push(Finding {
                rule_id: normalize_rule_id("CARGO_AUDIT_", adv_id),
                lang: Lang::Rust,
                layer: Layer::BuildD1,
                severity: Severity::Error,
                file: "Cargo.lock".to_string(),
                line: 1,
                what: format!("{adv_id} in `{pkg} {ver}`: {title}"),
                why: "Known RustSec security vulnerability in resolved Cargo.lock dependency."
                    .to_string(),
                fix,
                snippet: format!("{pkg} = \"{ver}\""),
            });
        }
    }

    if let Some(warnings) = val.get("warnings").and_then(Value::as_object) {
        for (kind, entries) in warnings {
            let Some(arr) = entries.as_array() else {
                continue;
            };
            for item in arr {
                let pkg = item
                    .get("package")
                    .and_then(|p| p.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let ver = item
                    .get("package")
                    .and_then(|p| p.get("version"))
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                let adv_title = item
                    .get("advisory")
                    .and_then(|a| a.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("cargo-audit dependency warning");
                out.push(Finding {
                    rule_id: normalize_rule_id("CARGO_AUDIT_", kind),
                    lang: Lang::Rust,
                    layer: Layer::BuildD1,
                    severity: Severity::Warning,
                    file: "Cargo.lock".to_string(),
                    line: 1,
                    what: format!("cargo-audit {kind} warning for `{pkg} {ver}`: {adv_title}"),
                    why: "Yanked, unmaintained, or unsound crates increase supply-chain risk."
                        .to_string(),
                    fix: format!("Update or replace `{pkg} {ver}` and re-run `cargo audit`."),
                    snippet: format!("{pkg} = \"{ver}\""),
                });
            }
        }
    }

    out
}

fn collect_cargo_vet_findings(root: &Path) -> Vec<Finding> {
    if !root.join("supply-chain/config.toml").is_file() {
        return Vec::new();
    }
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/cargo-vet.json")) {
        return parse_cargo_vet_json(&raw);
    }
    if std::env::var_os("DESLOP_DEEP_FINDINGS").is_none()
        || probe_tool("cargo-vet", "--version", root).is_none()
    {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded(
        "cargo",
        &["vet", "--locked", "--output-format", "json"],
        root,
        FAST_TOOL_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_cargo_vet_json(&out.stdout)
}

/// Parses `cargo vet --output-format json` into `CARGO_VET_UNAUDITED_CRATE` findings.
#[must_use]
pub(crate) fn parse_cargo_vet_json(stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let Some(failures) = val.get("failures").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in failures {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let version = item.get("version").and_then(Value::as_str).unwrap_or("?");
        let missing = item
            .get("missing_criteria")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_else(|| "safe-to-deploy".to_string());
        out.push(Finding {
            rule_id: "CARGO_VET_UNAUDITED_CRATE".to_string(),
            lang: Lang::Rust,
            layer: Layer::BuildD1,
            severity: Severity::Error,
            file: "supply-chain/audits.toml".to_string(),
            line: 1,
            what: format!(
                "Crate `{name} {version}` failed cargo-vet supply-chain audit (missing: {missing})."
            ),
            why: "Third-party crate version lacks a verified audit or trusted publisher exemption."
                .to_string(),
            fix: format!(
                "Run `cargo vet inspect {name} {version}` and certify or pin a vetted version."
            ),
            snippet: format!("{name} {version}"),
        });
    }
    out
}

fn collect_cargo_hakari_findings(root: &Path) -> Vec<Finding> {
    if !root.join(".config/hakari.toml").is_file() {
        return Vec::new();
    }
    if std::env::var_os("DESLOP_DEEP_FINDINGS").is_none()
        || probe_tool("cargo-hakari", "--version", root).is_none()
    {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded("cargo", &["hakari", "verify"], root, FAST_TOOL_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    if out.timed_out || out.exit_code == Some(0) {
        return Vec::new();
    }
    let detail = out
        .stderr
        .lines()
        .chain(out.stdout.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("workspace-hack crate is out of sync with Cargo.toml feature unification");
    vec![Finding {
        rule_id: "CARGO_HAKARI_VERIFY_DRIFT".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: ".config/hakari.toml".to_string(),
        line: 1,
        what: format!("cargo-hakari verify failed: {detail}"),
        why: "Ununified workspace features trigger redundant crate recompilations across workspace members.".to_string(),
        fix: "Run `cargo hakari generate && cargo hakari manage-deps` and commit the updated workspace-hack crate.".to_string(),
        snippet: detail.to_string(),
    }]
}

fn collect_cargo_geiger_findings(root: &Path) -> Vec<Finding> {
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/cargo-geiger.json")) {
        return parse_cargo_geiger_json(&raw);
    }
    if std::env::var_os("DESLOP_DEEP_FINDINGS").is_none() {
        return Vec::new();
    }
    if probe_tool("cargo-geiger", "--version", root).is_none() {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded(
        "cargo",
        &["geiger", "--output-format", "Json"],
        root,
        FAST_TOOL_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_cargo_geiger_json(&out.stdout)
}

/// Parses `cargo geiger --output-format Json` into `CARGO_GEIGER_UNSAFE_USED` findings.
#[must_use]
pub(crate) fn parse_cargo_geiger_json(stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let Some(packages) = val.get("packages").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for pkg in packages {
        let name = pkg
            .get("package")
            .and_then(|p| p.get("id"))
            .and_then(|id| id.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let used = pkg.get("unsafety").and_then(|u| u.get("used"));
        let unsafe_exprs = used
            .and_then(|u| u.get("exprs"))
            .and_then(|e| e.get("unsafe_"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let unsafe_fns = used
            .and_then(|u| u.get("functions"))
            .and_then(|e| e.get("unsafe_"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if unsafe_exprs > 0 || unsafe_fns > 0 {
            out.push(Finding {
                rule_id: "CARGO_GEIGER_UNSAFE_USED".to_string(),
                lang: Lang::Rust,
                layer: Layer::BuildD1,
                severity: Severity::Warning,
                file: "Cargo.lock".to_string(),
                line: 1,
                what: format!(
                    "Crate `{name}` uses {unsafe_fns} unsafe fn(s) and {unsafe_exprs} unsafe expr(s) (cargo-geiger)."
                ),
                why: "Unsafe Rust in dependencies expands the memory-safety audit surface."
                    .to_string(),
                fix: format!("Audit `{name}` or prefer a `#![forbid(unsafe_code)]` alternative."),
                snippet: format!("{name}: unsafe_fns={unsafe_fns}, unsafe_exprs={unsafe_exprs}"),
            });
        }
    }
    out
}

fn collect_cargo_anneal_findings(root: &Path) -> Vec<Finding> {
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/cargo-anneal.json")) {
        return parse_cargo_anneal_output(root, &raw);
    }
    if !root.join("anneal.toml").is_file() || std::env::var_os("DESLOP_DEEP_FINDINGS").is_none() {
        return Vec::new();
    }
    if probe_tool("cargo-anneal", "--version", root).is_none() {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded("cargo", &["anneal", "verify"], root, FAST_TOOL_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    if out.timed_out || out.exit_code == Some(0) {
        return Vec::new();
    }
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    parse_cargo_anneal_output(root, &combined)
}

/// Parses `cargo anneal verify` JSON or text output into `CARGO_ANNEAL_*` findings.
#[must_use]
pub(crate) fn parse_cargo_anneal_output(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if let Ok(val) = serde_json::from_str::<Value>(raw)
        && let Some(items) = val
            .get("obligations")
            .or_else(|| val.get("failures"))
            .and_then(Value::as_array)
    {
        for item in items {
            let status = item
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("failed");
            if status.eq_ignore_ascii_case("proven") || status.eq_ignore_ascii_case("passed") {
                continue;
            }
            let is_assumed = status.eq_ignore_ascii_case("assumed");
            let file = item
                .get("file")
                .and_then(Value::as_str)
                .map(|p| normalize_path(root, p))
                .unwrap_or_else(|| "anneal.toml".to_string());
            let line = item
                .get("line")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(1)
                .max(1);
            let msg = item
                .get("message")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("Anneal formal verification obligation failed");
            out.push(Finding {
                    rule_id: if is_assumed {
                        "CARGO_ANNEAL_ASSUMED_OBLIGATION".to_string()
                    } else {
                        "CARGO_ANNEAL_PROOF_FAILED".to_string()
                    },
                    lang: Lang::Rust,
                    layer: Layer::RuntimeD2,
                    severity: if is_assumed {
                        Severity::Warning
                    } else {
                        Severity::Error
                    },
                    file,
                    line,
                    what: format!("cargo-anneal ({status}): {msg}"),
                    why: "Unproven or failing Lean 4 proof obligation leaves unsafe/contract guarantees unverified.".to_string(),
                    fix: "Complete or repair the Anneal specification/proof and re-run `cargo anneal verify`.".to_string(),
                    snippet: msg.to_string(),
                });
        }
        return out;
    }

    for line in raw.lines().map(str::trim) {
        if line.contains("FAILED") || line.contains("error:") || line.contains("incorrect") {
            out.push(Finding {
                rule_id: "CARGO_ANNEAL_PROOF_FAILED".to_string(),
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity: Severity::Error,
                file: "anneal.toml".to_string(),
                line: 1,
                what: format!("cargo-anneal verify failed: {line}"),
                why: "Lean 4 verification obligation did not pass.".to_string(),
                fix: "Inspect the Anneal proof receipt and fix the failing contract or proof."
                    .to_string(),
                snippet: line.to_string(),
            });
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_audit_vet_geiger_and_anneal_json() {
        let audit = r#"{
            "vulnerabilities": {"list": [{"advisory": {"id": "RUSTSEC-2026-0001", "title": "Buffer over-read"}, "package": {"name": "foo", "version": "0.1.0"}, "versions": {"patched": [">=0.1.2"]}}]},
            "warnings": {"yanked": [{"package": {"name": "bar", "version": "0.2.0"}}]}
        }"#;
        let af = parse_cargo_audit_json(audit);
        assert_eq!(af.len(), 2);
        assert_eq!(af[0].rule_id, "CARGO_AUDIT_RUSTSEC_2026_0001");
        assert_eq!(af[0].severity, Severity::Error);
        assert_eq!(af[1].rule_id, "CARGO_AUDIT_YANKED");

        let vet = r#"{"failures": [{"name": "baz", "version": "1.2.3", "missing_criteria": ["safe-to-deploy"]}]}"#;
        let vf = parse_cargo_vet_json(vet);
        assert_eq!(vf.len(), 1);
        assert_eq!(vf[0].rule_id, "CARGO_VET_UNAUDITED_CRATE");

        let geiger = r#"{"packages": [{"package": {"id": {"name": "raw-sys"}}, "unsafety": {"used": {"functions": {"unsafe_": 2}, "exprs": {"unsafe_": 5}}}}]}"#;
        let gf = parse_cargo_geiger_json(geiger);
        assert_eq!(gf.len(), 1);
        assert_eq!(gf[0].rule_id, "CARGO_GEIGER_UNSAFE_USED");

        let anneal = r#"{"obligations": [{"name": "slice_bounds", "status": "failed", "file": "src/buf.rs", "line": 42}]}"#;
        let anf = parse_cargo_anneal_output(Path::new("/repo"), anneal);
        assert_eq!(anf.len(), 1);
        assert_eq!(anf[0].rule_id, "CARGO_ANNEAL_PROOF_FAILED");
        assert_eq!(anf[0].line, 42);
    }
}
