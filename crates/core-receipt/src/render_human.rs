//! Human-readable and quiet-mode terminal renderers for `deslop check`.

use core_contract::types::{AuditSummary, Finding, Severity};
use core_io::{Style, Tone, sanitize_terminal_text};
use serde_json::Value;

use crate::batch_hints::{build_batch_hints, finding_priority};
use crate::concurrency::build_concurrency_plan_json;
use crate::organize::{GroupBy, classify_finding, group_key};
use crate::render_opts::{RenderOptions, Verbosity, priority_tone, score_colored};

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
    let grouped = group_findings_sorted(findings, opts.group_by);
    let fp_total = findings
        .iter()
        .filter(|f| classify_finding(f).possible_false_positive)
        .count();

    for (bucket, items) in grouped {
        let errs = items
            .iter()
            .filter(|f| f.severity == Severity::Error)
            .count();
        let warns = items.len().saturating_sub(errs);
        let counts = format!(
            "{} {}",
            style.paint(Tone::Red, &format!("{errs}E")),
            style.paint(Tone::Yellow, &format!("{warns}W"))
        );
        out.push_str(&format!(
            "{} {} {}\n",
            style.paint(Tone::BlueBold, "▸"),
            style.paint(Tone::CyanBold, &sanitize_terminal_text(&bucket)),
            style.paint(Tone::Dim, &format!("({}: {counts})", items.len()))
        ));
        for f in items {
            render_finding_block(&mut out, style, f, opts.verbosity);
        }
        out.push('\n');
    }

    render_batch_section(&mut out, style, findings, opts.verbosity);

    if opts.verbosity == Verbosity::Verbose {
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
    let score_str = score_colored(
        style,
        summary.errors,
        summary.warnings,
        &format!("{}/100", summary.score),
    );
    let fp_part = if fp_total > 0 {
        format!(
            " · {}",
            style.paint(Tone::MagentaBold, &format!("{fp_total} possible-fp"))
        )
    } else {
        String::new()
    };
    out.push_str(&format!(
        "{verdict}  {} · {} · {} waived{fp_part} · {} files · {} ms · score {score_str}\n",
        style.paint(Tone::RedBold, &format!("{}E", summary.errors)),
        style.paint(Tone::YellowBold, &format!("{}W", summary.warnings)),
        style.paint(Tone::Dim, &summary.waived_count.to_string()),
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

fn render_pass_line(style: Style, summary: &AuditSummary, verbosity: Verbosity) -> String {
    if verbosity == Verbosity::Quiet {
        return format!(
            "{} {}f 0E 0W score:{}/100 {}ms\n",
            style.paint(Tone::GreenBold, "PASS"),
            summary.files_scanned,
            summary.score,
            summary.duration_ms
        );
    }
    format!(
        "{} {} files · {} · {} · {} waived · {} ms · score {}\n",
        style.paint(Tone::GreenBold, "PASS"),
        style.paint(Tone::Cyan, &summary.files_scanned.to_string()),
        style.paint(Tone::Green, "0E"),
        style.paint(Tone::Green, "0W"),
        style.paint(Tone::Dim, &summary.waived_count.to_string()),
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
    let grouped = group_findings_sorted(findings, group_by);
    let mut fp_total = 0usize;
    for (bucket, items) in grouped {
        if group_by != GroupBy::File {
            out.push_str(&format!(
                "{} {}\n",
                style.paint(Tone::BlueBold, "#"),
                style.paint(Tone::CyanBold, &sanitize_terminal_text(&bucket))
            ));
        }
        for f in items {
            let (prio, _, _) = finding_priority(f);
            let fac = classify_finding(f);
            if fac.possible_false_positive {
                fp_total += 1;
            }
            let sev = match f.severity {
                Severity::Error => style.paint(Tone::RedBold, "ERR"),
                Severity::Warning => style.paint(Tone::YellowBold, "WRN"),
            };
            let fp = if fac.possible_false_positive {
                format!(" {}", style.paint(Tone::MagentaBold, "[fp?]"))
            } else {
                String::new()
            };
            out.push_str(&format!(
                "{sev} {} {} {}:{}{fp} — {}\n",
                style.paint(priority_tone(prio), prio),
                style.paint(Tone::Bold, &f.rule_id),
                style.paint(Tone::Cyan, &sanitize_terminal_text(&f.file)),
                style.paint(Tone::Bold, &f.line.to_string()),
                style.paint(Tone::Green, &sanitize_terminal_text(&f.fix)),
            ));
        }
    }
    let score_str = score_colored(
        style,
        summary.errors,
        summary.warnings,
        &format!("{}/100", summary.score),
    );
    out.push_str(&format!(
        "{} {} {} score:{score_str} {}ms\n",
        style.paint(Tone::RedBold, &format!("{}E", summary.errors)),
        style.paint(Tone::YellowBold, &format!("{}W", summary.warnings)),
        style.paint(Tone::Magenta, &format!("{fp_total}FP")),
        summary.duration_ms
    ));
    out
}

fn render_finding_block(out: &mut String, style: Style, f: &Finding, verbosity: Verbosity) {
    let (prio, _, _) = finding_priority(f);
    let fac = classify_finding(f);
    let sev = match f.severity {
        Severity::Error => style.paint(Tone::RedBold, "ERR"),
        Severity::Warning => style.paint(Tone::YellowBold, "WRN"),
    };
    let loc = format!(
        "{}:{}",
        style.paint(Tone::Cyan, &sanitize_terminal_text(&f.file)),
        style.paint(Tone::Bold, &f.line.to_string())
    );
    let meta = style.paint(
        Tone::Blue,
        &format!("[{} · {} · {}]", fac.finding_type, fac.tool, fac.certainty),
    );
    let fp_badge = if fac.possible_false_positive {
        format!(" {}", style.paint(Tone::MagentaBold, "[possible-fp]"))
    } else {
        String::new()
    };
    out.push_str(&format!(
        "  {sev} {} {}  {loc}  {meta}{fp_badge}\n",
        style.paint(priority_tone(prio), prio),
        style.paint(Tone::Bold, &f.rule_id),
    ));
    out.push_str(&format!(
        "      {} {}\n",
        style.paint(Tone::Dim, "What:"),
        sanitize_terminal_text(&f.what)
    ));
    out.push_str(&format!(
        "      {} {}\n",
        style.paint(Tone::Yellow, "Why :"),
        sanitize_terminal_text(&f.why)
    ));
    out.push_str(&format!(
        "      {} {}\n",
        style.paint(Tone::GreenBold, "Fix :"),
        style.paint(Tone::Green, &sanitize_terminal_text(&f.fix))
    ));
    if verbosity == Verbosity::Verbose {
        if let Some(reason) = fac.false_positive_reason {
            out.push_str(&format!(
                "      {} {}\n",
                style.paint(Tone::MagentaBold, "FP? :"),
                style.paint(Tone::Magenta, reason)
            ));
        }
        out.push_str(&format!(
            "      {} {}\n",
            style.paint(Tone::Dim, "Meta:"),
            style.paint(
                Tone::Blue,
                &format!(
                    "ws={} dir={} stage={} complexity={} cert={}",
                    fac.workspace, fac.directory, fac.stage, fac.complexity, fac.certainty
                )
            )
        ));
        if !f.snippet.trim().is_empty() {
            out.push_str(&format!(
                "      {} {}\n",
                style.paint(Tone::Dim, "Code:"),
                style.paint(Tone::Dim, &sanitize_terminal_text(f.snippet.trim()))
            ));
        }
    }
}

fn render_batch_section(
    out: &mut String,
    style: Style,
    findings: &[Finding],
    verbosity: Verbosity,
) {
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
        if verbosity == Verbosity::Verbose {
            out.push_str(&format!(
                "  {} {} {} ({}) -> {} | {}\n",
                style.paint(priority_tone(h.priority), h.priority),
                style.paint(Tone::Bold, &h.rule_id),
                style.paint(Tone::Dim, &format!("×{}", h.count)),
                style.paint(Tone::Cyan, h.strategy),
                style.paint(Tone::Cyan, &locs.join("; ")),
                style.paint(Tone::Green, &sanitize_terminal_text(&h.fix)),
            ));
        } else {
            out.push_str(&format!(
                "  {} {} {} ({}) -> {}\n",
                style.paint(priority_tone(h.priority), h.priority),
                style.paint(Tone::Bold, &h.rule_id),
                style.paint(Tone::Dim, &format!("×{}", h.count)),
                style.paint(Tone::Cyan, h.strategy),
                style.paint(Tone::Cyan, &locs.join("; ")),
            ));
        }
    }
    out.push('\n');
}

fn group_findings_sorted<'a>(
    findings: &'a [Finding],
    group_by: GroupBy,
) -> Vec<(String, Vec<&'a Finding>)> {
    let mut map: std::collections::BTreeMap<String, Vec<&'a Finding>> =
        std::collections::BTreeMap::new();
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
