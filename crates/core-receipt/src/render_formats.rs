//! Agent-efficient output format renderers: Markdown, JSONL, TSV, and Compact pipe-delimited.

use std::collections::BTreeMap;

use core_contract::types::{AuditSummary, Finding, Severity};
use core_io::sanitize_terminal_text;

use crate::batch_hints::finding_priority;
use crate::organize::{classify_finding, group_key};
use crate::render_opts::{RenderOptions, Verbosity, finding_to_json};

/// Renders findings as clean, grouped GitHub-flavored Markdown tables.
#[must_use]
pub(crate) fn render_check_markdown(
    findings: &[Finding],
    summary: &AuditSummary,
    opts: &RenderOptions,
) -> String {
    let mut out = String::new();
    let fp_total = findings
        .iter()
        .filter(|f| classify_finding(f).possible_false_positive)
        .count();
    let verdict = if summary.errors > 0 {
        "FAIL"
    } else if summary.warnings > 0 {
        "WARN"
    } else {
        "PASS"
    };
    out.push_str(&format!(
        "## deslop {verdict} — score {}/100 ({}E · {}W · {}FP? · {} files · {}ms)\n\n",
        summary.score,
        summary.errors,
        summary.warnings,
        fp_total,
        summary.files_scanned,
        summary.duration_ms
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
        if opts.verbosity == Verbosity::Quiet {
            out.push_str("| Prio | Sev | Rule | Loc | Fix |\n|---|---|---|---|---|\n");
            for f in items {
                let (prio, _, _) = finding_priority(f);
                let sev = short_sev(f.severity);
                out.push_str(&format!(
                    "| {prio} | {sev} | `{}` | `{}:{}` | {} |\n",
                    escape_md(&f.rule_id),
                    escape_md(&f.file),
                    f.line,
                    escape_md(&f.fix),
                ));
            }
        } else {
            out.push_str("| Prio | Sev | Rule | Loc | Type | Tool | Cert | FP? | Fix |\n|---|---|---|---|---|---|---|---|---|\n");
            for f in items {
                let (prio, _, _) = finding_priority(f);
                let fac = classify_finding(f);
                let sev = short_sev(f.severity);
                let fp = if fac.possible_false_positive {
                    "possible"
                } else {
                    "no"
                };
                out.push_str(&format!(
                    "| {prio} | {sev} | `{}` | `{}:{}` | {} | {} | {} | {fp} | {} |\n",
                    escape_md(&f.rule_id),
                    escape_md(&f.file),
                    f.line,
                    fac.finding_type,
                    fac.tool,
                    fac.certainty,
                    escape_md(&f.fix),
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
        out.push_str("prio\tsev\trule_id\tfile\tline\tcert\tfp\tfix\n");
        for f in findings {
            let (prio, _, _) = finding_priority(f);
            let fac = classify_finding(f);
            out.push_str(&format!(
                "{prio}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                short_sev(f.severity),
                clean_tsv(&f.rule_id),
                clean_tsv(&f.file),
                f.line,
                fac.certainty,
                if fac.possible_false_positive {
                    "fp?"
                } else {
                    "real"
                },
                clean_tsv(&f.fix),
            ));
        }
        return out;
    }

    out.push_str("prio\tsev\trule_id\ttype\ttool\tlang\tstage\tcomplexity\tcert\tfp\tworkspace\tdirectory\tfile\tline\twhat\tfix\n");
    for f in findings {
        let (prio, _, _) = finding_priority(f);
        let fac = classify_finding(f);
        out.push_str(&format!(
            "{prio}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            short_sev(f.severity),
            clean_tsv(&f.rule_id),
            fac.finding_type,
            fac.tool,
            f.lang.as_str(),
            fac.stage,
            fac.complexity,
            fac.certainty,
            if fac.possible_false_positive {
                "fp?"
            } else {
                "real"
            },
            clean_tsv(&fac.workspace),
            clean_tsv(&fac.directory),
            clean_tsv(&f.file),
            f.line,
            clean_tsv(&f.what),
            clean_tsv(&f.fix),
        ));
    }
    out
}

/// Renders findings in ultra-dense pipe-delimited format with a 1-line `#schema:` header.
#[must_use]
pub(crate) fn render_check_compact(findings: &[Finding], summary: &AuditSummary) -> String {
    let mut out = String::from("#schema:sev|prio|rule|file:line|tool|cert|fp|fix\n");
    for f in findings {
        let (prio, _, _) = finding_priority(f);
        let fac = classify_finding(f);
        out.push_str(&format!(
            "{}|{prio}|{}|{}:{}|{}|{}|{}|{}\n",
            short_sev(f.severity),
            clean_pipe(&f.rule_id),
            clean_pipe(&f.file),
            f.line,
            fac.tool,
            fac.certainty,
            if fac.possible_false_positive {
                "fp?"
            } else {
                "real"
            },
            clean_pipe(&f.fix),
        ));
    }
    out.push_str(&format!(
        "#summary:{}E|{}W|score:{}/100|files:{}|{}ms\n",
        summary.errors, summary.warnings, summary.score, summary.files_scanned, summary.duration_ms
    ));
    out
}

fn short_sev(sev: Severity) -> &'static str {
    match sev {
        Severity::Error => "ERR",
        Severity::Warning => "WRN",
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
