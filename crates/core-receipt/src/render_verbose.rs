//! Full per-finding verbose terminal renderer for `deslop check -v` / `--verbose`.

use core_contract::types::{Finding, Severity};
use core_io::{Style, Tone, sanitize_terminal_text};

use crate::batch_hints::finding_priority;
use crate::organize::classify_finding;
use crate::render_opts::priority_tone;

/// Renders every finding in `group` with full diagnostic metadata (`What`, `Why`, `Fix`,
/// `FP?`, `Meta`, `Code`, and full facet tags) for `--verbose` inspection.
pub(crate) fn render_verbose_group(
    out: &mut String,
    style: Style,
    group: &[&Finding],
    indent: &str,
) {
    for (idx, f) in group.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        render_verbose_finding(out, style, f, indent);
    }
}

fn render_verbose_finding(out: &mut String, style: Style, f: &Finding, indent: &str) {
    let (prio, _, prio_reason) = finding_priority(f);
    let fac = classify_finding(f);
    let sev = match f.severity {
        Severity::Error => style.paint(Tone::RedBold, "ERROR"),
        Severity::Warning => style.paint(Tone::YellowBold, "WARN"),
    };
    let loc = format!(
        "{}:{}",
        style.paint(Tone::Cyan, &sanitize_terminal_text(&f.file)),
        style.paint(Tone::Bold, &f.line.to_string())
    );
    let facets = style.paint(
        Tone::Blue,
        &format!(
            "[{} · {} · {} · {} · {}]",
            fac.finding_type, fac.tool, fac.stage, fac.complexity, fac.certainty
        ),
    );
    let fp_badge = if fac.possible_false_positive {
        format!(" {}", style.paint(Tone::MagentaBold, "[likely-fp]"))
    } else {
        String::new()
    };

    out.push_str(&format!(
        "{indent}{sev} {} {}  {loc}  {facets}{fp_badge}\n",
        style.paint(priority_tone(prio), prio),
        style.paint(Tone::Bold, &f.rule_id),
    ));
    out.push_str(&format!(
        "{indent}    {} {}\n",
        style.paint(Tone::Dim, "What:"),
        sanitize_terminal_text(f.what.trim())
    ));
    if !f.why.trim().is_empty() {
        out.push_str(&format!(
            "{indent}    {} {}\n",
            style.paint(Tone::Yellow, "Why :"),
            sanitize_terminal_text(f.why.trim())
        ));
    }
    if !f.fix.trim().is_empty() {
        out.push_str(&format!(
            "{indent}    {} {}\n",
            style.paint(Tone::GreenBold, "Fix :"),
            style.paint(Tone::Green, &sanitize_terminal_text(f.fix.trim()))
        ));
    }
    if let Some(reason) = fac.false_positive_reason {
        out.push_str(&format!(
            "{indent}    {} {}\n",
            style.paint(Tone::MagentaBold, "FP? :"),
            style.paint(Tone::Magenta, reason)
        ));
    }
    out.push_str(&format!(
        "{indent}    {} {}\n",
        style.paint(Tone::Dim, "Meta:"),
        style.paint(
            Tone::Blue,
            &format!(
                "lang={} layer={} ws={} dir={} priority={} ({prio_reason})",
                f.lang.as_str(),
                f.layer.as_str(),
                fac.workspace,
                fac.directory,
                prio,
            )
        )
    ));
    if !f.snippet.trim().is_empty() {
        out.push_str(&format!(
            "{indent}    {} {}\n",
            style.paint(Tone::Dim, "Code:"),
            style.paint(Tone::Dim, &sanitize_terminal_text(f.snippet.trim()))
        ));
    }
}
