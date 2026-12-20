//! Human-readable and quiet-mode terminal renderers for `deslop check`.

use std::collections::{BTreeMap, BTreeSet};

use crate::batch_hints::finding_priority;
use crate::organize::{GroupBy, classify_finding, group_key};
use crate::render_batch::render_batch_plan;
use crate::render_opts::{RenderOptions, Verbosity, priority_tone, score_colored};
use crate::render_verbose::render_verbose_group;
use core_contract::types::{AuditSummary, Finding, Severity};
use core_io::{Style, Tone, sanitize_terminal_text};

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

    let fp_total = findings
        .iter()
        .filter(|f| classify_finding(f).possible_false_positive)
        .count();

    let has_new = findings.iter().any(|f| f.what.starts_with("+ "));
    let has_worsened = findings.iter().any(|f| f.what.starts_with("↑ "));
    let mut legend_parts = vec![
        "ERROR=blocking",
        "WARN=review",
        "P0-P3=priority (0=highest)",
    ];
    if has_new {
        legend_parts.push("+=new");
    }
    if has_worsened {
        legend_parts.push("↑=worsened");
    }
    if fp_total > 0 {
        legend_parts.push("~=likely false positive");
    }
    let legend = format!("Legend: {}", legend_parts.join(" · "));

    let mut out = String::new();
    out.push_str(&format!("{}\n\n", style.paint(Tone::Dim, &legend)));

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
            out.push_str("\n\n");
        }
    }

    render_batch_plan(&mut out, style, findings, opts.verbosity);

    let verdict = if summary.errors > 0 {
        style.paint(Tone::RedBold, "FAIL")
    } else {
        style.paint(Tone::YellowBold, "WARN")
    };
    let counts = format_counts(style, summary.errors, summary.warnings);
    let fp_part = if fp_total > 0 {
        format!(
            " {}",
            style.paint(Tone::Magenta, &format!("({fp_total} likely-fp)"))
        )
    } else {
        String::new()
    };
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
        "{verdict}  {counts}{fp_part}{waived_part} · {} files · {} ms · score {score_str}\n",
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

/// Renders all findings grouped by unique `rule_id` so `why`, `fix`, and `complexity` appear once.
fn render_rule_grouped_human(
    out: &mut String,
    style: Style,
    findings: &[Finding],
    verbosity: Verbosity,
) {
    let mut by_rule: BTreeMap<(&str, &str), Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        by_rule
            .entry((f.rule_id.as_str(), f.fix.trim()))
            .or_default()
            .push(f);
    }
    let mut groups: Vec<Vec<&Finding>> = by_rule.into_values().collect();
    for group in &mut groups {
        group.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.line.cmp(&b.line)));
    }
    groups.sort_by(|a, b| {
        finding_priority(a[0])
            .1
            .cmp(&finding_priority(b[0]).1)
            .then_with(|| b.len().cmp(&a.len()))
            .then_with(|| a[0].rule_id.cmp(&b[0].rule_id))
    });

    for (idx, group) in groups.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n");
        }
        render_rule_entry(out, style, group, LocMode::FileAndLine, "", verbosity);
    }
    out.push_str("\n\n");
}

/// Groups findings within a bucket by `rule_id` so identical issues share `why` and `fix`.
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

    for (idx, (_, group)) in by_rule.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        render_rule_entry(out, style, group, loc_mode, "  ", verbosity);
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
    if verbosity == Verbosity::Verbose {
        render_verbose_group(out, style, group, indent);
        return;
    }
    let first = group[0];
    let (prio, _, _) = finding_priority(first);
    let fac = classify_finding(first);
    let sev = match first.severity {
        Severity::Error => style.paint(Tone::RedBold, "ERROR"),
        Severity::Warning => style.paint(Tone::YellowBold, "WARN"),
    };
    let meta_summary = if fac.tool != "deslop" {
        format!("{} · {} · {}", group.len(), fac.complexity, fac.tool)
    } else {
        format!("{} · {}", group.len(), fac.complexity)
    };
    out.push_str(&format!(
        "{indent}{sev} {} {} {}\n",
        style.paint(priority_tone(prio), prio),
        style.paint(Tone::Bold, &first.rule_id),
        style.paint(Tone::Blue, &format!("({meta_summary})")),
    ));

    let first_why = first.why.trim();
    let shared_why = !first_why.is_empty() && group.iter().all(|f| f.why.trim() == first_why);
    let first_fix = first.fix.trim();
    let shared_fix = !first_fix.is_empty() && group.iter().all(|f| f.fix.trim() == first_fix);

    if shared_why {
        out.push_str(&format!(
            "{indent}  {} {}\n",
            style.paint(Tone::Yellow, "why:"),
            sanitize_terminal_text(first_why)
        ));
    }
    if shared_fix {
        out.push_str(&format!(
            "{indent}  {} {}\n",
            style.paint(Tone::GreenBold, "fix:"),
            style.paint(Tone::Green, &sanitize_terminal_text(first_fix))
        ));
    }
    if shared_why || shared_fix {
        out.push('\n');
    }

    let sample_cap: usize = 8;
    let shown = if group.len() > sample_cap {
        sample_cap
    } else {
        group.len()
    };
    for f in &group[..shown] {
        let item_fac = classify_finding(f);
        let loc = if loc_mode == LocMode::LineOnly {
            format!(":{}", style.paint(Tone::Bold, &f.line.to_string()))
        } else {
            format!(
                "{}:{}",
                style.paint(Tone::Cyan, &sanitize_terminal_text(&f.file)),
                style.paint(Tone::Bold, &f.line.to_string())
            )
        };
        let fp_mark = if item_fac.possible_false_positive {
            format!(" {}", style.paint(Tone::MagentaBold, "~"))
        } else {
            String::new()
        };
        let clean_what = if item_fac.possible_false_positive {
            f.what.replace(" [unmatched rename/move]", "")
        } else {
            f.what.clone()
        };
        out.push_str(&format!(
            "{indent}  - {loc}{fp_mark} — {}\n",
            sanitize_terminal_text(clean_what.trim()),
        ));
        if !shared_why && !f.why.trim().is_empty() {
            out.push_str(&format!(
                "{indent}      {} {}\n",
                style.paint(Tone::Yellow, "why:"),
                sanitize_terminal_text(f.why.trim())
            ));
        }
        if !shared_fix && !f.fix.trim().is_empty() {
            out.push_str(&format!(
                "{indent}      {} {}\n",
                style.paint(Tone::GreenBold, "fix:"),
                style.paint(Tone::Green, &sanitize_terminal_text(f.fix.trim()))
            ));
        }
    }
    if group.len() > shown {
        let hidden = group.len() - shown;
        let hidden_files: BTreeSet<&str> = group[shown..].iter().map(|f| f.file.as_str()).collect();
        let fl = if hidden_files.len() == 1 {
            "file"
        } else {
            "files"
        };
        out.push_str(&format!(
            "{indent}  {}\n",
            style.paint(
                Tone::Dim,
                &format!(
                    "… +{hidden} more in {} {fl} (pass `-v` / `--verbose` to show all)",
                    hidden_files.len()
                )
            )
        ));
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
