//! Command handlers for `deslop rules` and `deslop waivers`.

use std::path::Path;

use core_contract::time::{ExpiryCheck, check_expiry, today_ymd};
use core_contract::types::{Lang, OutputFormat, RuleSpec};
use core_io::{Style, Tone, sanitize_terminal_text};
use core_ratchet::load_project_waivers;
use core_runner::pack::LanguagePack;
use serde_json::{Value, json};

use crate::args::CliOutput;
use crate::io_out::{write_err, write_out};

/// Lists deterministic rules (`deslop rules list`).
pub(crate) fn handle_rules_list(
    lang: Option<Lang>,
    query: Option<&str>,
    format: OutputFormat,
    packs: &[&dyn LanguagePack],
) -> i32 {
    let q = query.map(str::to_ascii_lowercase);
    let mut rules: Vec<&RuleSpec> = Vec::new();
    for spec in core_scanner::rules::CORE_RULES {
        rules.push(spec);
    }
    for pack in packs {
        for spec in pack.rules() {
            rules.push(spec);
        }
    }
    rules.retain(|r| {
        let lang_ok = lang.is_none_or(|l| r.lang == l);
        let q_ok = q.as_deref().is_none_or(|needle| {
            r.id.to_ascii_lowercase().contains(needle)
                || r.summary.to_ascii_lowercase().contains(needle)
                || r.why.to_ascii_lowercase().contains(needle)
                || r.fix.to_ascii_lowercase().contains(needle)
        });
        lang_ok && q_ok
    });

    if format == OutputFormat::Json {
        let vals: Vec<Value> = rules
            .iter()
            .map(|r| {
                json!({
                    "id": r.id,
                    "lang": r.lang.as_str(),
                    "layer": r.layer.as_str(),
                    "severity": r.default_severity.as_str(),
                    "summary": r.summary,
                    "why": r.why,
                    "fix": r.fix,
                })
            })
            .collect();
        let root = json!({ "total": vals.len(), "rules": vals });
        write_out(&format!("{root:#}\n"));
    } else if format == OutputFormat::Markdown {
        let mut out = format!(
            "## deslop rules ({})\n\n| ID | Lang | Sev | Summary |\n|---|---|---|---|\n",
            rules.len()
        );
        for r in &rules {
            out.push_str(&format!(
                "| `{}` | {} | {} | {} |\n",
                r.id,
                r.lang.as_str(),
                r.default_severity.as_str(),
                r.summary
            ));
        }
        write_out(&out);
    } else {
        let style = Style::stdout();
        let mut out = style.section(&format!("Deterministic Rules ({})", rules.len()));
        for r in &rules {
            out.push_str(&format!(
                "  {} [{} · {}] — {}\n",
                style.paint(Tone::Bold, r.id),
                style.paint(Tone::Cyan, r.lang.as_str()),
                style.paint(Tone::Yellow, r.default_severity.as_str()),
                r.summary,
            ));
        }
        write_out(&out);
    }
    0
}

/// Shows one deterministic rule in full (`deslop rules show <RULE_ID>`).
pub(crate) fn handle_rules_show(
    rule_id: &str,
    output: CliOutput,
    packs: &[&dyn LanguagePack],
) -> i32 {
    let mut found: Option<&RuleSpec> = core_scanner::rules::CORE_RULES
        .iter()
        .find(|r| r.id.eq_ignore_ascii_case(rule_id));
    if found.is_none() {
        for pack in packs {
            if let Some(r) = pack
                .rules()
                .iter()
                .find(|r| r.id.eq_ignore_ascii_case(rule_id))
            {
                found = Some(r);
                break;
            }
        }
    }
    let Some(r) = found else {
        write_err(&format!(
            "Unknown rule '{rule_id}'. Run `deslop rules list` to inspect valid rule IDs.\n"
        ));
        return 1;
    };
    if output == CliOutput::Json {
        let val = json!({
            "id": r.id,
            "lang": r.lang.as_str(),
            "layer": r.layer.as_str(),
            "severity": r.default_severity.as_str(),
            "summary": r.summary,
            "why": r.why,
            "fix": r.fix,
        });
        write_out(&format!("{val:#}\n"));
    } else {
        let style = Style::stdout();
        write_out(&format!(
            "{} [{} · {} · {}]\n  {} {}\n  {} {}\n  {} {}\n",
            style.paint(Tone::Bold, r.id),
            style.paint(Tone::Cyan, r.lang.as_str()),
            style.paint(Tone::Blue, r.layer.as_str()),
            style.paint(Tone::Yellow, r.default_severity.as_str()),
            style.paint(Tone::Dim, "What:"),
            r.summary,
            style.paint(Tone::Yellow, "Why :"),
            r.why,
            style.paint(Tone::GreenBold, "Fix :"),
            style.paint(Tone::Green, r.fix),
        ));
    }
    0
}

/// Lists or validates `.deslop/waivers.json` (`deslop waivers list|check`).
pub(crate) fn handle_waivers(root: &Path, check_mode: WaiversMode, output: CliOutput) -> i32 {
    let (waivers, _parse_findings) = load_project_waivers(root);
    let today = today_ymd();
    let mut expired = 0usize;
    let rows: Vec<Value> = waivers
        .iter()
        .map(|w| {
            let is_exp = w
                .expires_on
                .as_deref()
                .is_some_and(|d| check_expiry(d, &today) == ExpiryCheck::Expired);
            if is_exp {
                expired += 1;
            }
            json!({
                "rule": w.rule,
                "file": w.file,
                "reason": w.reason,
                "added_at": w.added_at,
                "expires_on": w.expires_on,
                "expired": is_exp,
            })
        })
        .collect();

    if output == CliOutput::Json {
        let val = json!({
            "total": rows.len(),
            "expired": expired,
            "waivers": rows,
        });
        write_out(&format!("{val:#}\n"));
    } else {
        let style = Style::stdout();
        if waivers.is_empty() {
            write_out(&format!(
                "{} 0 active waivers in `.deslop/waivers.json`.\n",
                style.paint(Tone::GreenBold, "WAIVERS")
            ));
        } else {
            let mut out = style.section(&format!("Project Waivers ({})", waivers.len()));
            for w in &waivers {
                let is_exp = w
                    .expires_on
                    .as_deref()
                    .is_some_and(|d| check_expiry(d, &today) == ExpiryCheck::Expired);
                let tag = if is_exp {
                    style.paint(Tone::RedBold, "[EXPIRED]")
                } else {
                    style.paint(Tone::GreenBold, "[ACTIVE ]")
                };
                let scope = w.file.as_deref().unwrap_or("(repo-wide)");
                out.push_str(&format!(
                    "  {tag} {} {} — {}\n",
                    style.paint(Tone::Bold, &w.rule),
                    style.paint(Tone::Cyan, scope),
                    sanitize_terminal_text(&w.reason)
                ));
            }
            write_out(&out);
        }
    }

    if check_mode == WaiversMode::Check && expired > 0 {
        2
    } else {
        0
    }
}

/// Whether `deslop waivers` is listing or enforcing zero expired waivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaiversMode {
    List,
    Check,
}
