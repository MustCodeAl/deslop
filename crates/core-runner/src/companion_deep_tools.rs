//! Structured finding collectors & parsers for coverage, mutation testing, UB checks,
//! and incremental porting/optimization companions:
//! `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `rust-anything`, and `fast-anything`.

use std::fs;
use std::path::Path;

use core_contract::types::{Finding, Lang, Layer, Severity};
use core_io::{probe_tool, run_command_bounded};
use serde_json::Value;

use crate::companion_util::{normalize_path, normalize_rule_id};

const TOOL_TIMEOUT_MS: u64 = 20_000;

/// Collects findings from `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`,
/// `rust-anything`, and `fast-anything` (from cached reports or fast live probes).
#[must_use]
pub(crate) fn collect_deep_companion_findings(
    root: &Path,
    min_cov_lines: Option<u8>,
) -> Vec<Finding> {
    let mut out = Vec::new();
    out.extend(collect_llvm_cov_findings(root, min_cov_lines));
    out.extend(collect_mutants_findings(root));
    out.extend(collect_careful_findings(root));
    out.extend(collect_rust_anything_findings(root));
    out.extend(collect_fast_anything_findings(root));
    out
}

fn collect_llvm_cov_findings(root: &Path, min_cov_lines: Option<u8>) -> Vec<Finding> {
    let threshold = f64::from(min_cov_lines.unwrap_or(80));
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/llvm-cov.json")) {
        return parse_llvm_cov_json(root, &raw, threshold);
    }
    if std::env::var_os("DESLOP_DEEP_FINDINGS").is_none() || !root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    if probe_tool("cargo-llvm-cov", "--version", root).is_none() {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded(
        "cargo",
        &["llvm-cov", "--workspace", "--json", "--summary-only"],
        root,
        TOOL_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_llvm_cov_json(root, &out.stdout, threshold)
}

/// Parses `cargo llvm-cov --json --summary-only` into `CARGO_LLVM_COV_LOW_COVERAGE` findings.
#[must_use]
pub(crate) fn parse_llvm_cov_json(root: &Path, stdout: &str, min_lines_pct: f64) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let Some(data) = val.get("data").and_then(Value::as_array) else {
        return out;
    };
    for entry in data {
        if let Some(files) = entry.get("files").and_then(Value::as_array) {
            for f in files {
                let Some(pct) = f
                    .get("summary")
                    .and_then(|s| s.get("lines"))
                    .and_then(|l| l.get("percent"))
                    .and_then(Value::as_f64)
                else {
                    continue;
                };
                if pct < min_lines_pct {
                    let filename = f
                        .get("filename")
                        .and_then(Value::as_str)
                        .map(|p| normalize_path(root, p))
                        .unwrap_or_else(|| ".".to_string());
                    out.push(Finding {
                        rule_id: "CARGO_LLVM_COV_LOW_COVERAGE".to_string(),
                        lang: Lang::Rust,
                        layer: Layer::RuntimeD2,
                        severity: Severity::Warning,
                        file: filename,
                        line: 1,
                        what: format!(
                            "Line coverage is {pct:.1}%, below the {min_lines_pct:.0}% threshold (cargo-llvm-cov)."
                        ),
                        why: "Uncovered branches hide regressions and untested error paths."
                            .to_string(),
                        fix: "Add unit or integration tests covering the uncovered branches and re-run `cargo llvm-cov`.".to_string(),
                        snippet: format!("lines={pct:.1}% < {min_lines_pct:.0}%"),
                    });
                }
            }
        }
    }
    out
}

fn collect_mutants_findings(root: &Path) -> Vec<Finding> {
    if let Ok(raw) = fs::read_to_string(root.join("mutants.out/missed.txt")) {
        return parse_mutants_missed_txt(root, &raw);
    }
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/cargo-mutants-missed.txt")) {
        return parse_mutants_missed_txt(root, &raw);
    }
    Vec::new()
}

/// Parses `mutants.out/missed.txt` lines (`src/lib.rs:42:5: replace ... with ...`) into `CARGO_MUTANTS_MISSED_MUTANT` findings.
#[must_use]
pub(crate) fn parse_mutants_missed_txt(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let parts: Vec<&str> = line.splitn(4, ':').collect();
        let (file, line_no, desc) = if parts.len() >= 4 {
            let f = normalize_path(root, parts[0].trim());
            let l = parse_line_num(parts[1]);
            (f, l, parts[3].trim())
        } else {
            (".".to_string(), 1, line)
        };
        out.push(Finding {
            rule_id: "CARGO_MUTANTS_MISSED_MUTANT".to_string(),
            lang: Lang::Rust,
            layer: Layer::RuntimeD2,
            severity: Severity::Warning,
            file,
            line: line_no,
            what: format!("Surviving mutant (missed by tests): {desc}"),
            why: "Tests still passed after mutating production logic, indicating a missing assertion or branch test.".to_string(),
            fix: "Add a focused test that fails when this mutation is applied, then re-run `cargo mutants`.".to_string(),
            snippet: line.to_string(),
        });
    }
    out
}

fn collect_careful_findings(root: &Path) -> Vec<Finding> {
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/cargo-careful.log")) {
        return parse_careful_output(root, &raw);
    }
    Vec::new()
}

/// Parses `cargo careful test` UB/assertion panic lines into `CARGO_CAREFUL_UB_OR_PANIC` findings.
#[must_use]
pub(crate) fn parse_careful_output(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for line in raw.lines().map(str::trim) {
        if line.contains("unsafe precondition(s) violated")
            || line.contains("misaligned pointer dereference")
            || line.contains("panicked at")
        {
            let (file, line_no) = extract_rust_file_line(root, line);
            out.push(Finding {
                rule_id: "CARGO_CAREFUL_UB_OR_PANIC".to_string(),
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity: Severity::Error,
                file,
                line: line_no,
                what: format!("cargo-careful detected runtime UB or assertion failure: {line}"),
                why: "Extra std debug assertions caught undefined behavior or violated preconditions.".to_string(),
                fix: "Fix the unsafe invariant or bounds/alignment error and re-run `cargo careful test --workspace`.".to_string(),
                snippet: line.to_string(),
            });
        }
    }
    out
}

fn parse_line_num(raw: &str) -> usize {
    let mut acc = 0usize;
    let mut saw_digit = false;
    for b in raw.trim().bytes() {
        if b.is_ascii_digit() {
            saw_digit = true;
            acc = acc.saturating_mul(10).saturating_add(usize::from(b - b'0'));
        } else {
            break;
        }
    }
    if saw_digit && acc > 0 { acc } else { 1 }
}

fn extract_rust_file_line(root: &Path, line: &str) -> (String, usize) {
    for tok in line.split_whitespace() {
        let trimmed = tok.trim_matches(|c: char| matches!(c, ',' | '\'' | '"' | '(' | ')' | ':'));
        if let Some(rs_idx) = trimmed.find(".rs:") {
            let file = normalize_path(root, &trimmed[..rs_idx + 3]);
            let rest = &trimmed[rs_idx + 4..];
            let num_str = rest.split(':').next().unwrap_or("1");
            let line_no = parse_line_num(num_str);
            return (file, line_no);
        }
    }
    (".".to_string(), 1)
}

fn collect_rust_anything_findings(root: &Path) -> Vec<Finding> {
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/rust-anything.json")) {
        return parse_rust_anything_output(root, &raw);
    }
    let has_marker =
        root.join(".rust-anything").exists() || root.join("rust-anything.toml").is_file();
    if !has_marker
        || std::env::var_os("DESLOP_DEEP_FINDINGS").is_none()
        || probe_tool("rust-anything", "--version", root).is_none()
    {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded(
        "rust-anything",
        &["obligations", ".", "--check"],
        root,
        TOOL_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    if out.timed_out || out.exit_code == Some(0) {
        return Vec::new();
    }
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    parse_rust_anything_output(root, &combined)
}

/// Parses `rust-anything` JSON or CLI obligations/diff output into `RUST_ANYTHING_*` findings.
#[must_use]
pub(crate) fn parse_rust_anything_output(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if let Ok(val) = serde_json::from_str::<Value>(raw)
        && let Some(items) = val
            .get("gaps")
            .or_else(|| val.get("obligations"))
            .or_else(|| val.get("diffs"))
            .and_then(Value::as_array)
    {
        for item in items {
            let kind = item
                .get("kind")
                .or_else(|| item.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("OBLIGATION_GAP");
            let file = item
                .get("file")
                .or_else(|| item.get("crate"))
                .and_then(Value::as_str)
                .map(|p| normalize_path(root, p))
                .unwrap_or_else(|| ".".to_string());
            let msg = item
                .get("message")
                .or_else(|| item.get("summary"))
                .and_then(Value::as_str)
                .unwrap_or("Rust port differs from recorded original behavior");
            out.push(Finding {
                    rule_id: normalize_rule_id("RUST_ANYTHING_", kind),
                    lang: Lang::Rust,
                    layer: Layer::RuntimeD2,
                    severity: Severity::Error,
                    file,
                    line: 1,
                    what: format!("rust-anything: {msg}"),
                    why: "Incremental Rust port does not yet match all recorded original behavior or obligations.".to_string(),
                    fix: "Run `rust-anything diff` to inspect behavioral mismatches and re-run `rust-anything obligations . --check`.".to_string(),
                    snippet: msg.to_string(),
                });
        }
        return out;
    }
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.contains("FAIL") || line.contains("mismatch") || line.contains("gap") {
            out.push(Finding {
                rule_id: "RUST_ANYTHING_OBLIGATION_GAP".to_string(),
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity: Severity::Error,
                file: ".".to_string(),
                line: 1,
                what: format!("rust-anything: {line}"),
                why: "Incremental Rust port has an unresolved obligation or behavioral mismatch."
                    .to_string(),
                fix: "Run `rust-anything diff` and resolve remaining gaps before cutover."
                    .to_string(),
                snippet: line.to_string(),
            });
            break;
        }
    }
    out
}

fn collect_fast_anything_findings(root: &Path) -> Vec<Finding> {
    if let Ok(raw) = fs::read_to_string(root.join(".deslop/fast-anything.json")) {
        return parse_fast_anything_json(root, &raw);
    }
    let has_marker =
        root.join(".fast-anything").exists() || root.join("fast-anything.json").is_file();
    if !has_marker
        || std::env::var_os("DESLOP_DEEP_FINDINGS").is_none()
        || probe_tool("fast-anything", "--version", root).is_none()
    {
        return Vec::new();
    }
    let Ok(out) = run_command_bounded(
        "fast-anything",
        &["context", "--json"],
        root,
        TOOL_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_fast_anything_json(root, &out.stdout)
}

/// Parses `fast-anything context --json` / `check --json` hotspots and regressions into `FAST_ANYTHING_*` findings.
#[must_use]
pub(crate) fn parse_fast_anything_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Ok(val) = serde_json::from_str::<Value>(stdout) else {
        return Vec::new();
    };
    let Some(items) = val
        .get("hotspots")
        .or_else(|| val.get("findings"))
        .or_else(|| val.get("regressions"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let kind = item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("HOTSPOT");
        let file = item
            .get("file")
            .and_then(Value::as_str)
            .map(|p| normalize_path(root, p))
            .unwrap_or_else(|| ".".to_string());
        let line = item
            .get("line")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(1)
            .max(1);
        let msg = item
            .get("summary")
            .or_else(|| item.get("function"))
            .and_then(Value::as_str)
            .unwrap_or("Performance hotspot or regression detected");
        let is_regression = kind.eq_ignore_ascii_case("regression");
        out.push(Finding {
            rule_id: normalize_rule_id("FAST_ANYTHING_", kind),
            lang: Lang::Agnostic,
            layer: Layer::RuntimeD2,
            severity: if is_regression {
                Severity::Error
            } else {
                Severity::Warning
            },
            file,
            line,
            what: format!("fast-anything ({kind}): {msg}"),
            why: "Measured runtime or memory bottleneck identified by fast-anything profiling."
                .to_string(),
            fix:
                "Run `fast-anything plan --auto` or test a verified optimization in a private copy."
                    .to_string(),
            snippet: msg.to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_llvm_cov_mutants_careful_rust_anything_and_fast_anything() {
        let cov = r#"{"data": [{"files": [{"filename": "/repo/src/parser.rs", "summary": {"lines": {"percent": 62.5}}}]}]}"#;
        let cf = parse_llvm_cov_json(Path::new("/repo"), cov, 80.0);
        assert_eq!(cf.len(), 1);
        assert_eq!(cf[0].rule_id, "CARGO_LLVM_COV_LOW_COVERAGE");
        assert_eq!(cf[0].file, "src/parser.rs");

        let mutants = "src/calc.rs:19:5: replace + with - in add\n";
        let mf = parse_mutants_missed_txt(Path::new("/repo"), mutants);
        assert_eq!(mf.len(), 1);
        assert_eq!(mf[0].rule_id, "CARGO_MUTANTS_MISSED_MUTANT");
        assert_eq!(mf[0].line, 19);

        let careful = "thread 't' panicked at src/raw.rs:77:9:\nunsafe precondition(s) violated: slice::from_raw_parts requires non-null";
        let crf = parse_careful_output(Path::new("/repo"), careful);
        assert!(!crf.is_empty());
        assert_eq!(crf[0].rule_id, "CARGO_CAREFUL_UB_OR_PANIC");

        let ra = r#"{"gaps": [{"kind": "replay_mismatch", "file": "crates/port/src/lib.rs", "message": "case 12 diverged"}]}"#;
        let raf = parse_rust_anything_output(Path::new("/repo"), ra);
        assert_eq!(raf.len(), 1);
        assert_eq!(raf[0].rule_id, "RUST_ANYTHING_REPLAY_MISMATCH");

        let fa = r#"{"hotspots": [{"kind": "hotspot", "file": "src/engine.ts", "line": 88, "summary": "getEnumValues takes 41.4% CPU"}]}"#;
        let faf = parse_fast_anything_json(Path::new("/repo"), fa);
        assert_eq!(faf.len(), 1);
        assert_eq!(faf[0].rule_id, "FAST_ANYTHING_HOTSPOT");
        assert_eq!(faf[0].line, 88);
    }
}
