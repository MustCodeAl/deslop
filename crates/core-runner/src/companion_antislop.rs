//! Ingests structured findings from `anti-slop` (`miqdadbadjuber/anti-slop`) audit reports
//! (`anti-slop/audit-*.md`) into `deslop`'s unified `Vec<Finding>` pipeline (`Layer::AiAuditA1`).

use std::fs;
use std::path::{Path, PathBuf};

use core_contract::types::{Finding, Layer, Severity};

use crate::companion_util::{infer_lang_from_path, normalize_path, normalize_rule_id};

/// Collects unresolved findings from the latest `anti-slop/audit-*.md` report in `root`.
///
/// Only the latest audit report (by filename order, e.g. `audit-002-2026-12-19.md`) is ingested
/// so previously fixed issues in older reports never trigger false positives.
#[must_use]
pub(crate) fn collect_antislop_findings(root: &Path) -> Vec<Finding> {
    let Some((rel_report, path)) = find_latest_audit_report(root) else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    parse_antislop_audit_md(root, &rel_report, &raw)
}

fn find_latest_audit_report(root: &Path) -> Option<(String, PathBuf)> {
    let dir = root.join("anti-slop");
    if !dir.is_dir() {
        return None;
    }
    let mut reports: Vec<(String, PathBuf)> = fs::read_dir(&dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with("audit-") && name.ends_with(".md") {
                Some((format!("anti-slop/{name}"), entry.path()))
            } else {
                None
            }
        })
        .collect();
    reports.sort_by(|a, b| a.0.cmp(&b.0));
    reports.pop()
}

/// Parses an `anti-slop` Mode 2 audit Markdown report (`anti-slop/audit-NNN-YYYY-MM-DD.md`)
/// into `deslop` `Finding` entries, skipping resolved/checked-off/passing items.
#[must_use]
pub(crate) fn parse_antislop_audit_md(root: &Path, rel_report: &str, raw: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("<!--")
            || is_resolved_line(trimmed)
        {
            continue;
        }

        let Some(rule_token) = extract_rule_token(trimmed) else {
            continue;
        };
        let rule_id = normalize_rule_id("ANTISLOP_", rule_token);
        let severity = classify_antislop_severity(trimmed);
        let (file, line_no) = extract_file_and_line(root, trimmed)
            .unwrap_or_else(|| (rel_report.to_string(), idx + 1));

        findings.push(Finding {
            rule_id,
            lang: infer_lang_from_path(&file),
            layer: Layer::AiAuditA1,
            severity,
            file,
            line: line_no,
            what: trimmed.to_string(),
            why: "Flagged by anti-slop (miqdadbadjuber/anti-slop) audit report for generic AI UI, copy, or code-comment patterns."
                .to_string(),
            fix: "Resolve the cited anti-slop rule (R-XX) and re-run the anti-slop Delivery Gate."
                .to_string(),
            snippet: rule_token.to_string(),
        });
    }
    findings
}

fn is_resolved_line(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("- [x]")
        || lower.starts_with("* [x]")
        || lower.contains("[fixed]")
        || lower.contains("[resolved]")
        || lower.contains("(fixed)")
        || lower.contains("(resolved)")
        || lower.contains("| pass |")
        || lower.contains(": pass")
        || trimmed.contains("~~")
}

fn extract_rule_token(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if (bytes[i] == b'R' || bytes[i] == b'r')
            && bytes[i + 1] == b'-'
            && bytes[i + 2].is_ascii_digit()
        {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if !prev_ok {
                continue;
            }
            let mut end = i + 2;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
                continue;
            }
            return line.get(i..end);
        }
    }
    let upper = line.to_ascii_uppercase();
    if upper.contains("DELIVERY GATE") && upper.contains("FAIL") {
        return Some("DELIVERY_GATE");
    }
    None
}

fn classify_antislop_severity(line: &str) -> Severity {
    let upper = line.to_ascii_uppercase();
    if upper.contains("[HIGH]")
        || upper.contains("HIGH:")
        || upper.contains("HARD GATE")
        || upper.contains("FAIL")
    {
        Severity::Error
    } else {
        Severity::Warning
    }
}

fn extract_file_and_line(root: &Path, line: &str) -> Option<(String, usize)> {
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        let after = rest.get(start + 1..)?;
        let end = after.find('`')?;
        let token = after.get(..end)?.trim();
        rest = after.get(end + 1..)?;

        if !token.contains('/') || token.contains(' ') {
            continue;
        }
        let (path_part, line_no) = match token.rsplit_once(':') {
            Some((p, l)) => match l.parse::<usize>() {
                Ok(n) if n > 0 => (p, n),
                _ => (token, 1),
            },
            None => (token, 1),
        };
        return Some((normalize_path(root, path_part), line_no));
    }
    None
}

#[cfg(test)]
mod tests {
    use core_contract::types::Lang;

    use super::*;

    #[test]
    fn parses_unresolved_antislop_findings_and_skips_resolved_items() {
        let md = r#"
# Anti-Slop Audit Report

1. [HIGH] Hard Gate R-02 in `src/components/Hero.tsx:42` — generic purple gradient card without purpose
2. [MEDIUM] Purpose-Gate R-14 in `src/lib.rs:18` — narrated obvious code comment
3. [HIGH] R-05 in `src/old.tsx:10` — [FIXED] removed redundant decorative badge
- [x] R-09 in `src/done.tsx:3` — fixed contrast ratio
| Delivery Gate | FAIL | Missing DESIGN.md direction |
"#;
        let parsed =
            parse_antislop_audit_md(Path::new("/repo"), "anti-slop/audit-001-2026-12-19.md", md);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].rule_id, "ANTISLOP_R_02");
        assert_eq!(parsed[0].severity, Severity::Error);
        assert_eq!(parsed[0].file, "src/components/Hero.tsx");
        assert_eq!(parsed[0].line, 42);
        assert_eq!(parsed[0].lang, Lang::TypeScript);

        assert_eq!(parsed[1].rule_id, "ANTISLOP_R_14");
        assert_eq!(parsed[1].severity, Severity::Warning);
        assert_eq!(parsed[1].file, "src/lib.rs");
        assert_eq!(parsed[1].line, 18);
        assert_eq!(parsed[1].lang, Lang::Rust);

        assert_eq!(parsed[2].rule_id, "ANTISLOP_DELIVERY_GATE");
        assert_eq!(parsed[2].severity, Severity::Error);
    }
}
