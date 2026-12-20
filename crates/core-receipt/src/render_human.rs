//! Human-readable and quiet-mode terminal renderers for `deslop check`.

use std::collections::BTreeMap;

use core_contract::types::{AuditSummary, Finding, Severity};
use core_io::{Style, Tone, sanitize_terminal_text};
use serde_json::Value;

use crate::batch_hints::{build_batch_hints, finding_priority};
use crate::concurrency::build_concurrency_plan_json;
use crate::organize::{GroupBy, classify_finding, group_key};
use crate::render_opts::{RenderOptions, Verbosity, priority_tone, score_colored};

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocMode {
    LineOnly,
    FileAndLine,
}

pub(crate) fn render_check_human(
    findings: &[Finding],
    summary: &AuditSummary,
    opts: &RenderOptions,
) -> String {
    let style = Style::stdout();
    if findings.is_empty() {
        return render_pass_line(style, summary, opts.verbosity);
    }

    if opts.verbosity == Verbosity::Quiet {
        return render_check_quiet(style, findings, summary, opts.group_by);
    }

    let mut out = String::new();
    out.push_str(&format!(
        "{}\n\n",
        style.paint(
            Tone::Dim,
            "Legend: ERROR=blocking · WARN=review · P0-P3=priority (0=highest)"
        )
    ));

    if opts.group_by == GroupBy::Rule {
        render_rule_grouped_human(&mut out, style, findings, opts.verbosity);
    } else {
        let grouped = group_findings_sorted(findings, opts.group_by);
        let loc_mode = if opts.group_by == GroupBy::File {
            LocMode::LineOnly
        } else {
            LocMode::FileAndLine
        };
        for (bucket, items) in grouped {
            let errs = items
                .iter()
                .filter(|f| f.severity == Severity::Error)
                .count();
            let warns = items.len().saturating_sub(errs);
            let counts = format_counts(style, errs, warns);
            out.push_str(&format!(
                "{} {} ({counts})\n",
                style.paint(Tone::BlueBold, "▸"),
                style.paint(Tone::CyanBold, &sanitize_terminal_text(&bucket)),
            ));
            render_bucket_rules(&mut out, style, &items, loc_mode, opts.verbosity);
            out.push('\n');
        }
    }

    if opts.verbosity == Verbosity::Verbose {
        render_batch_section(&mut out, style, findings);
        let plan = build_concurrency_plan_json(findings);
        if let Some(waves) = plan.get("total_waves").and_then(Value::as_u64) {
            let max_p = plan
                .get("max_parallel_agents")
                .and_then(Value::as_u64)
                .unwrap_or(1);
            out.push_str(&format!(
                "{} {} wave(s), max {} parallel agent(s)\n",
                style.paint(Tone::BlueBold, "Concurrency:"),
                style.paint(Tone::Bold, &waves.to_string()),
                style.paint(Tone::CyanBold, &max_p.to_string()),
            ));
        }
    }

    let verdict = if summary.errors > 0 {
        style.paint(Tone::RedBold, "FAIL")
    } else {
        style.paint(Tone::YellowBold, "WARN")
    };
    let counts = format_counts(style, summary.errors, summary.warnings);
    let waived_part = if summary.waived_count > 0 {
        format!(
            " · {}",
            style.paint(Tone::Dim, &format!("{} waived", summary.waived_count))
        )
    } else {
        String::new()
    };
    let score_str = score_colored(
        style,
        summary.errors,
        summary.warnings,
        &format!("{}/100", summary.score),
    );
    out.push_str(&format!(
        "{verdict}  {counts}{waived_part} · {} files · {} ms · score {score_str}\n",
        style.paint(Tone::Cyan, &summary.files_scanned.to_string()),
        style.paint(Tone::Dim, &summary.duration_ms.to_string()),
    ));
    if opts.verbosity == Verbosity::Verbose && (summary.errors > 0 || summary.warnings > 0) {
        out.push_str(&format!(
            "{} {}\n",
            style.paint(Tone::Dim, "Waive:"),
            style.paint(
                Tone::Cyan,
                "deslop waive <RULE_ID> --reason \"<concrete invariant >= 12 chars>\""
            )
        ));
    }
    out
}

/// Renders all findings grouped by unique `rule_id` (zero repeated rule names or fixes).
fn render_rule_grouped_human(
    out: &mut String,
    style: Style,
    findings: &[Finding],
    verbosity: Verbosity,
) {
    let mut by_rule: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        by_rule.entry(f.rule_id.as_str()).or_default().push(f);
    }
    let mut groups: Vec<Vec<&Finding>> = by_rule.into_values().collect();
    groups.sort_by(|a, b| {
        finding_priority(a[0])
            .1
            .cmp(&finding_priority(b[0]).1)
            .then_with(|| b.len().cmp(&a.len()))
            .then_with(|| a[0].rule_id.cmp(&b[0].rule_id))
    });

    for group in groups {
        render_rule_entry(out, style, &group, LocMode::FileAndLine, "", verbosity);
    }
    out.push('\n');
}

/// Groups findings within a bucket by `rule_id` so identical issues share one header and one fix.
fn render_bucket_rules(
    out: &mut String,
    style: Style,
    items: &[&Finding],
    loc_mode: LocMode,
    verbosity: Verbosity,
) {
    let mut by_rule: Vec<(&str, Vec<&Finding>)> = Vec::new();
    for f in items {
        if let Some((_, list)) = by_rule.iter_mut().find(|(id, _)| *id == f.rule_id.as_str()) {
            list.push(f);
        } else {
            by_rule.push((f.rule_id.as_str(), vec![f]));
        }
    }

    for (_, group) in by_rule {
        render_rule_entry(out, style, &group, loc_mode, "  ", verbosity);
    }
}

fn render_rule_entry(
    out: &mut String,
    style: Style,
    group: &[&Finding],
    loc_mode: LocMode,
    indent: &str,
    verbosity: Verbosity,
) {
    let first = group[0];
    let (prio, _, _) = finding_priority(first);
    let fac = classify_finding(first);
    let sev = match first.severity {
        Severity::Error => style.paint(Tone::RedBold, "ERROR"),
        Severity::Warning => style.paint(Tone::YellowBold, "WARN"),
    };
    let tool_tag = if fac.tool != "deslop" {
        format!(" {}", style.paint(Tone::Blue, &format!("[{}]", fac.tool)))
    } else {
        String::new()
    };

    if group.len() == 1 {
        let loc = if loc_mode == LocMode::LineOnly {
            format!(":{}", style.paint(Tone::Bold, &first.line.to_string()))
        } else {
            format!(
                "{}:{}",
                style.paint(Tone::Cyan, &sanitize_terminal_text(&first.file)),
                style.paint(Tone::Bold, &first.line.to_string())
            )
        };
        out.push_str(&format!(
            "{indent}{sev} {} {} {loc}{tool_tag} — {}\n",
            style.paint(priority_tone(prio), prio),
            style.paint(Tone::Bold, &first.rule_id),
            sanitize_terminal_text(&first.what),
        ));
    } else {
        let locs = format_collapsed_locations(style, group, loc_mode);
        out.push_str(&format!(
            "{indent}{sev} {} {} {} · {locs}{tool_tag}\n",
            style.paint(priority_tone(prio), prio),
            style.paint(Tone::Bold, &first.rule_id),
            style.paint(Tone::Dim, &format!("×{}", group.len())),
        ));
        if verbosity == Verbosity::Verbose {
            for f in group {
                let loc = if loc_mode == LocMode::LineOnly {
                    format!(":{}", f.line)
                } else {
                    format!("{}:{}", sanitize_terminal_text(&f.file), f.line)
                };
                out.push_str(&format!(
                    "{indent}  {} {}\n",
                    style.paint(Tone::Cyan, &loc),
                    sanitize_terminal_text(&f.what),
                ));
            }
        }
    }

    if !first.fix.trim().is_empty() {
        out.push_str(&format!(
            "{indent}  {} {}\n",
            style.paint(Tone::GreenBold, "fix:"),
            style.paint(Tone::Green, &sanitize_terminal_text(&first.fix))
        ));
    }

    if verbosity == Verbosity::Verbose {
        if !first.why.trim().is_empty() {
            out.push_str(&format!(
                "{indent}  {} {}\n",
                style.paint(Tone::Yellow, "why:"),
                sanitize_terminal_text(&first.why)
            ));
        }
        out.push_str(&format!(
            "{indent}  {} {}\n",
            style.paint(Tone::Dim, "meta:"),
            style.paint(
                Tone::Blue,
                &format!(
                    "type={} ws={} dir={} stage={} complexity={} cert={}",
                    fac.finding_type,
                    fac.workspace,
                    fac.directory,
                    fac.stage,
                    fac.complexity,
                    fac.certainty
                )
            )
        ));
        if group.len() == 1 && !first.snippet.trim().is_empty() {
            out.push_str(&format!(
                "{indent}  {} {}\n",
                style.paint(Tone::Dim, "code:"),
                style.paint(Tone::Dim, &sanitize_terminal_text(first.snippet.trim()))
            ));
        }
    }
}

fn format_collapsed_locations(style: Style, group: &[&Finding], loc_mode: LocMode) -> String {
    if loc_mode == LocMode::LineOnly {
        let mut lines: Vec<usize> = group.iter().map(|f| f.line).collect();
        lines.sort_unstable();
        lines.dedup();
        let joined: Vec<String> = lines.iter().map(ToString::to_string).collect();
        return format!("lines {}", style.paint(Tone::Bold, &joined.join(", ")));
    }

    let mut by_file: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for f in group {
        by_file.entry(f.file.as_str()).or_default().push(f.line);
    }
    let parts: Vec<String> = by_file
        .into_iter()
        .map(|(file, mut lines)| {
            lines.sort_unstable();
            lines.dedup();
            let ls: Vec<String> = lines.iter().map(ToString::to_string).collect();
            format!(
                "{}:{}",
                style.paint(Tone::Cyan, &sanitize_terminal_text(file)),
                style.paint(Tone::Bold, &ls.join(","))
            )
        })
        .collect();
    parts.join("; ")
}

fn format_counts(style: Style, errs: usize, warns: usize) -> String {
    let err_label = if errs == 1 { "error" } else { "errors" };
    let warn_label = if warns == 1 { "warning" } else { "warnings" };
    match (errs, warns) {
        (0, 0) => style.paint(Tone::Green, "0 issues"),
        (e, 0) => style.paint(Tone::RedBold, &format!("{e} {err_label}")),
        (0, w) => style.paint(Tone::YellowBold, &format!("{w} {warn_label}")),
        (e, w) => format!(
            "{}, {}",
            style.paint(Tone::RedBold, &format!("{e} {err_label}")),
            style.paint(Tone::YellowBold, &format!("{w} {warn_label}")),
        ),
    }
}

fn render_pass_line(style: Style, summary: &AuditSummary, verbosity: Verbosity) -> String {
    let waived_part = if summary.waived_count > 0 {
        format!(
            " · {}",
            style.paint(Tone::Dim, &format!("{} waived", summary.waived_count))
        )
    } else {
        String::new()
    };
    if verbosity == Verbosity::Quiet {
        return format!(
            "{} {} files{waived_part} · score {}/100 · {}ms\n",
            style.paint(Tone::GreenBold, "PASS"),
            summary.files_scanned,
            summary.score,
            summary.duration_ms
        );
    }
    format!(
        "{} {} files{waived_part} · {} ms · score {}\n",
        style.paint(Tone::GreenBold, "PASS"),
        style.paint(Tone::Cyan, &summary.files_scanned.to_string()),
        style.paint(Tone::Dim, &summary.duration_ms.to_string()),
        style.paint(Tone::GreenBold, &format!("{}/100", summary.score)),
    )
}

fn render_check_quiet(
    style: Style,
    findings: &[Finding],
    summary: &AuditSummary,
    group_by: GroupBy,
) -> String {
    let mut out = String::new();
    let mut by_rule: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        by_rule.entry(f.rule_id.as_str()).or_default().push(f);
    }
    let mut groups: Vec<Vec<&Finding>> = by_rule.into_values().collect();
    groups.sort_by(|a, b| {
        finding_priority(a[0])
            .1
            .cmp(&finding_priority(b[0]).1)
            .then_with(|| b.len().cmp(&a.len()))
            .then_with(|| a[0].rule_id.cmp(&b[0].rule_id))
    });
    let _ = group_by;
    for group in groups {
        let first = group[0];
        let (prio, _, _) = finding_priority(first);
        let sev = match first.severity {
            Severity::Error => style.paint(Tone::RedBold, "ERROR"),
            Severity::Warning => style.paint(Tone::YellowBold, "WARN"),
        };
        let locs = format_collapsed_locations(style, &group, LocMode::FileAndLine);
        out.push_str(&format!(
            "{sev} {} {} {locs} — {}\n",
            style.paint(priority_tone(prio), prio),
            style.paint(Tone::Bold, &first.rule_id),
            style.paint(Tone::Green, &sanitize_terminal_text(&first.fix)),
        ));
    }
    let counts = format_counts(style, summary.errors, summary.warnings);
    let score_str = score_colored(
        style,
        summary.errors,
        summary.warnings,
        &format!("{}/100", summary.score),
    );
    out.push_str(&format!(
        "{counts} · score {score_str} · {}ms\n",
        summary.duration_ms
    ));
    out
}

fn render_batch_section(out: &mut String, style: Style, findings: &[Finding]) {
    let hints = build_batch_hints(findings);
    let repeatable: Vec<_> = hints.iter().filter(|h| h.count >= 2).collect();
    if repeatable.is_empty() {
        return;
    }
    out.push_str(&format!(
        "{} {}\n",
        style.paint(Tone::BlueBold, "▸"),
        style.paint(Tone::Bold, "Batch-Edit Hints")
    ));
    for h in repeatable {
        let locs: Vec<String> = h
            .targets
            .iter()
            .map(|t| {
                let ls: Vec<String> = t.lines.iter().map(ToString::to_string).collect();
                format!("{}:{}", t.file, ls.join(","))
            })
            .collect();
        out.push_str(&format!(
            "  {} {} {} ({}) -> {} | {}\n",
            style.paint(priority_tone(h.priority), h.priority),
            style.paint(Tone::Bold, &h.rule_id),
            style.paint(Tone::Dim, &format!("×{}", h.count)),
            style.paint(Tone::Cyan, h.strategy),
            style.paint(Tone::Cyan, &locs.join("; ")),
            style.paint(Tone::Green, &sanitize_terminal_text(&h.fix)),
        ));
    }
    out.push('\n');
}

fn group_findings_sorted<'a>(
    findings: &'a [Finding],
    group_by: GroupBy,
) -> Vec<(String, Vec<&'a Finding>)> {
    let mut map: BTreeMap<String, Vec<&'a Finding>> = BTreeMap::new();
    for f in findings {
        map.entry(group_key(f, group_by)).or_default().push(f);
    }
    let mut rows: Vec<(String, Vec<&'a Finding>)> = map.into_iter().collect();
    for (_, items) in &mut rows {
        items.sort_by(|a, b| {
            let ap = finding_priority(a).1;
            let bp = finding_priority(b).1;
            ap.cmp(&bp)
                .then_with(|| a.file.cmp(&b.file))
                .then_with(|| a.line.cmp(&b.line))
        });
    }
    rows
}
