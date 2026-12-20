//! Agent-efficient output format renderers: Markdown, JSONL, TSV, and Compact pipe-delimited.

use std::collections::BTreeMap;

use core_contract::types::{AuditSummary, Finding, Severity};
use core_io::sanitize_terminal_text;

use crate::batch_hints::finding_priority;
use crate::organize::{classify_finding, group_key};
use crate::render_opts::{RenderOptions, Verbosity, finding_to_json};

/// Renders findings as clean, grouped GitHub-flavored Markdown tables with same-rule collapsing.
#[must_use]
pub(crate) fn render_check_markdown(
    findings: &[Finding],
    summary: &AuditSummary,
    opts: &RenderOptions,
) -> String {
    let mut out = String::new();
    let verdict = if summary.errors > 0 {
        "FAIL"
    } else if summary.warnings > 0 {
        "WARN"
    } else {
        "PASS"
    };
    let counts = plain_counts(summary.errors, summary.warnings);
    out.push_str(&format!(
        "## deslop {verdict} — {counts} · score {}/100 ({} files · {}ms)\n\n",
        summary.score, summary.files_scanned, summary.duration_ms
    ));
    if findings.is_empty() {
        out.push_str("_Zero active findings._\n");
        return out;
    }

    let mut grouped: BTreeMap<String, Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        grouped
            .entry(group_key(f, opts.group_by))
            .or_default()
            .push(f);
    }

    for (bucket, mut items) in grouped {
        items.sort_by(|a, b| {
            finding_priority(a)
                .1
                .cmp(&finding_priority(b).1)
                .then_with(|| a.file.cmp(&b.file))
                .then_with(|| a.line.cmp(&b.line))
        });
        out.push_str(&format!(
            "### `{}` ({})\n\n",
            escape_md(&bucket),
            items.len()
        ));
        let collapsed = collapse_by_rule(&items);
        if opts.verbosity == Verbosity::Verbose {
            out.push_str(
                "| Prio | Sev | Rule | Count | Locations | Type | Tool | Fix |\n|---|---|---|---:|---|---|---|---|\n",
            );
            for group in collapsed {
                let first = group[0];
                let (prio, _, _) = finding_priority(first);
                let fac = classify_finding(first);
                let locs = collapsed_locs_plain(&group);
                out.push_str(&format!(
                    "| {prio} | {} | `{}` | {} | `{}` | {} | {} | {} |\n",
                    sev_word(first.severity),
                    escape_md(&first.rule_id),
                    group.len(),
                    escape_md(&locs),
                    fac.finding_type,
                    fac.tool,
                    escape_md(&first.fix),
                ));
            }
        } else {
            out.push_str("| Prio | Sev | Rule | Locations | Fix |\n|---|---|---|---|---|\n");
            for group in collapsed {
                let first = group[0];
                let (prio, _, _) = finding_priority(first);
                let locs = collapsed_locs_plain(&group);
                out.push_str(&format!(
                    "| {prio} | {} | `{}` | `{}` | {} |\n",
                    sev_word(first.severity),
                    escape_md(&first.rule_id),
                    escape_md(&locs),
                    escape_md(&first.fix),
                ));
            }
        }
        out.push('\n');
    }
    out
}

/// Renders findings as newline-delimited JSON (1 compact JSON object per line).
#[must_use]
pub(crate) fn render_check_jsonl(
    findings: &[Finding],
    summary: &AuditSummary,
    opts: &RenderOptions,
) -> String {
    let mut out = String::new();
    for f in findings {
        let val = finding_to_json(f, opts);
        if let Ok(line) = serde_json::to_string(&val) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    if opts.verbosity != Verbosity::Quiet {
        let meta = serde_json::json!({
            "_summary": true,
            "files_scanned": summary.files_scanned,
            "errors": summary.errors,
            "warnings": summary.warnings,
            "waived_count": summary.waived_count,
            "score": summary.score,
            "duration_ms": summary.duration_ms,
        });
        if let Ok(line) = serde_json::to_string(&meta) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// Renders findings as tab-separated values with a single schema header row.
#[must_use]
pub(crate) fn render_check_tsv(findings: &[Finding], opts: &RenderOptions) -> String {
    let mut out = String::new();
    if opts.verbosity == Verbosity::Quiet {
        out.push_str("prio\tsev\trule_id\tlocations\tfix\n");
        let refs: Vec<&Finding> = findings.iter().collect();
        for group in collapse_by_rule(&refs) {
            let first = group[0];
            let (prio, _, _) = finding_priority(first);
            out.push_str(&format!(
                "{prio}\t{}\t{}\t{}\t{}\n",
                sev_word(first.severity),
                clean_tsv(&first.rule_id),
                clean_tsv(&collapsed_locs_plain(&group)),
                clean_tsv(&first.fix),
            ));
        }
        return out;
    }

    out.push_str(
        "prio\tsev\trule_id\ttype\ttool\tlang\tstage\tcomplexity\tcert\tworkspace\tfile\tline\twhat\tfix\n",
    );
    for f in findings {
        let (prio, _, _) = finding_priority(f);
        let fac = classify_finding(f);
        out.push_str(&format!(
            "{prio}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            sev_word(f.severity),
            clean_tsv(&f.rule_id),
            fac.finding_type,
            fac.tool,
            f.lang.as_str(),
            fac.stage,
            fac.complexity,
            fac.certainty,
            clean_tsv(&fac.workspace),
            clean_tsv(&f.file),
            f.line,
            clean_tsv(&f.what),
            clean_tsv(&f.fix),
        ));
    }
    out
}

/// Renders findings in ultra-dense pipe-delimited format, collapsing identical rules with one fix.
#[must_use]
pub(crate) fn render_check_compact(findings: &[Finding], summary: &AuditSummary) -> String {
    let mut out = String::from("#schema:sev|prio|rule|locations|fix\n");
    let refs: Vec<&Finding> = findings.iter().collect();
    for group in collapse_by_rule(&refs) {
        let first = group[0];
        let (prio, _, _) = finding_priority(first);
        out.push_str(&format!(
            "{}|{prio}|{}|{}|{}\n",
            sev_word(first.severity),
            clean_pipe(&first.rule_id),
            clean_pipe(&collapsed_locs_plain(&group)),
            clean_pipe(&first.fix),
        ));
    }
    out.push_str(&format!(
        "#summary:{}|score:{}/100|files:{}|{}ms\n",
        plain_counts(summary.errors, summary.warnings),
        summary.score,
        summary.files_scanned,
        summary.duration_ms
    ));
    out
}

fn collapse_by_rule<'a>(items: &[&'a Finding]) -> Vec<Vec<&'a Finding>> {
    let mut by_rule: Vec<((&str, &str), Vec<&'a Finding>)> = Vec::new();
    for &f in items {
        let key = (f.rule_id.as_str(), f.fix.trim());
        if let Some((_, list)) = by_rule.iter_mut().find(|(k, _)| *k == key) {
            list.push(f);
        } else {
            by_rule.push((key, vec![f]));
        }
    }
    by_rule.into_iter().map(|(_, list)| list).collect()
}

fn collapsed_locs_plain(group: &[&Finding]) -> String {
    let mut by_file: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for f in group {
        by_file.entry(f.file.as_str()).or_default().push(f.line);
    }
    by_file
        .into_iter()
        .map(|(file, mut lines)| {
            lines.sort_unstable();
            lines.dedup();
            let ls: Vec<String> = lines.iter().map(ToString::to_string).collect();
            format!("{}:{}", sanitize_terminal_text(file), ls.join(","))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn plain_counts(errs: usize, warns: usize) -> String {
    let err_label = if errs == 1 { "error" } else { "errors" };
    let warn_label = if warns == 1 { "warning" } else { "warnings" };
    match (errs, warns) {
        (0, 0) => "0 issues".to_string(),
        (e, 0) => format!("{e} {err_label}"),
        (0, w) => format!("{w} {warn_label}"),
        (e, w) => format!("{e} {err_label}, {w} {warn_label}"),
    }
}

fn sev_word(sev: Severity) -> &'static str {
    match sev {
        Severity::Error => "error",
        Severity::Warning => "warn",
    }
}

fn escape_md(s: &str) -> String {
    sanitize_terminal_text(s)
        .replace('|', "\\|")
        .replace('\n', " ")
}

fn clean_tsv(s: &str) -> String {
    sanitize_terminal_text(s).replace(['\t', '\n', '\r'], " ")
}

fn clean_pipe(s: &str) -> String {
    sanitize_terminal_text(s).replace(['|', '\n', '\r'], " ")
}
