//! Actionable, hotspot-ranked Batch-Fix Plan renderer for `deslop check`.

use core_contract::types::Finding;
use core_io::{Style, Tone, sanitize_terminal_text};
use serde_json::Value;

use crate::batch_hints::{BatchEditHint, build_batch_hints, summarize_by_file};
use crate::concurrency::build_concurrency_plan_json;
use crate::organize::classify_finding;
use crate::render_opts::{Verbosity, priority_tone};

/// Renders an actionable, hotspot-ranked Batch-Fix Plan with concrete commands,
/// parallelism safety, P0/P1 vs P2/P3 wave separation, top target files, cross-rule
/// hotspots, and a verify command.
pub(crate) fn render_batch_plan(
    out: &mut String,
    style: Style,
    findings: &[Finding],
    verbosity: Verbosity,
) {
    let mut actionable: Vec<Finding> = Vec::with_capacity(findings.len());
    let mut excluded_fp = 0usize;
    for f in findings {
        if classify_finding(f).possible_false_positive {
            excluded_fp += 1;
        } else {
            actionable.push(f.clone());
        }
    }

    let source: &[Finding] = if actionable.is_empty() {
        findings
    } else {
        &actionable
    };
    let hints = build_batch_hints(source);
    let repeatable: Vec<&BatchEditHint> = hints.iter().filter(|h| h.count >= 2).collect();
    if repeatable.is_empty() {
        return;
    }

    let plan = build_concurrency_plan_json(source);
    let waves = plan
        .get("waves")
        .and_then(Value::as_array)
        .map_or(1, Vec::len)
        .max(1);
    let max_p = plan
        .get("max_safe_parallelism")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1);
    let fp_note = if excluded_fp > 0 && !actionable.is_empty() {
        format!(" · {excluded_fp} ~fp excluded")
    } else {
        String::new()
    };

    out.push_str(&format!(
        "{} {} {}\n\n",
        style.paint(Tone::BlueBold, "▸"),
        style.paint(Tone::Bold, "Batch-Fix Plan"),
        style.paint(
            Tone::Dim,
            &format!("({waves} wave(s) · up to {max_p} parallel worker(s){fp_note})")
        ),
    ));

    let blockers: Vec<&BatchEditHint> = repeatable
        .iter()
        .copied()
        .filter(|h| matches!(h.priority, "P0" | "P1"))
        .collect();
    let cleanup: Vec<&BatchEditHint> = repeatable
        .iter()
        .copied()
        .filter(|h| !matches!(h.priority, "P0" | "P1"))
        .collect();

    let mut step_num = 1usize;
    if !blockers.is_empty() && !cleanup.is_empty() {
        out.push_str(&format!(
            "  {}\n",
            style.paint(Tone::RedBold, "Wave A · Blockers (P0/P1)")
        ));
        render_hint_items(out, style, &blockers, verbosity, &mut step_num);
        out.push_str(&format!(
            "  {}\n",
            style.paint(Tone::YellowBold, "Wave B · Cleanup & Style (P2/P3)")
        ));
        render_hint_items(out, style, &cleanup, verbosity, &mut step_num);
    } else {
        render_hint_items(out, style, &repeatable, verbosity, &mut step_num);
    }

    let hotspots = summarize_by_file(source);
    let top_hotspots: Vec<String> = hotspots
        .iter()
        .filter(|s| s.errors + s.warnings >= 2)
        .take(5)
        .map(|s| {
            let total = s.errors + s.warnings;
            let rule_count = s.rules.len();
            format!(
                "{} ({total} hits, {rule_count} {})",
                sanitize_terminal_text(&s.file),
                if rule_count == 1 { "rule" } else { "rules" }
            )
        })
        .collect();
    if !top_hotspots.is_empty() {
        out.push_str(&format!(
            "  {} {}\n",
            style.paint(Tone::YellowBold, "Hotspots:"),
            style.paint(Tone::Cyan, &top_hotspots.join(", ")),
        ));
    }

    if let Some(first) = repeatable.first() {
        out.push_str(&format!(
            "  {} {}\n",
            style.paint(Tone::BlueBold, "Verify  :"),
            style.paint(Tone::Green, &first.verify_cmd),
        ));
    }
    out.push('\n');
}

fn render_hint_items(
    out: &mut String,
    style: Style,
    items: &[&BatchEditHint],
    verbosity: Verbosity,
    step_num: &mut usize,
) {
    for h in items {
        let mode_badge = if h.parallel_safe {
            style.paint(Tone::Green, "parallel-safe")
        } else {
            style.paint(Tone::YellowBold, "sequential")
        };
        let file_count = h.targets.len();
        let file_label = if file_count == 1 { "file" } else { "files" };

        out.push_str(&format!(
            "  {}. [{} · {} · {mode_badge}] {} {} ({file_count} {file_label})\n",
            *step_num,
            style.paint(priority_tone(h.priority), h.priority),
            style.paint(Tone::Blue, h.patch_kind),
            style.paint(Tone::Bold, &h.rule_id),
            style.paint(Tone::Dim, &format!("×{}", h.count)),
        ));
        *step_num += 1;

        let playbook = actionable_playbook(h);
        out.push_str(&format!(
            "     {} {}\n",
            style.paint(Tone::GreenBold, "plan :"),
            style.paint(Tone::Green, &playbook),
        ));

        let top_targets = format_top_targets(h, verbosity);
        out.push_str(&format!(
            "     {} {}\n\n",
            style.paint(Tone::Dim, "start:"),
            style.paint(Tone::Cyan, &top_targets),
        ));
    }
}

fn format_top_targets(h: &BatchEditHint, verbosity: Verbosity) -> String {
    let mut sorted: Vec<_> = h.targets.iter().collect();
    sorted.sort_by(|a, b| {
        b.lines
            .len()
            .cmp(&a.lines.len())
            .then_with(|| a.file.cmp(&b.file))
    });

    let limit = if verbosity == Verbosity::Verbose {
        sorted.len()
    } else {
        4
    };
    let mut parts: Vec<String> = sorted
        .iter()
        .take(limit)
        .map(|t| {
            let file = sanitize_terminal_text(&t.file);
            if verbosity == Verbosity::Verbose {
                let ls: Vec<String> = t.lines.iter().map(ToString::to_string).collect();
                format!("{file}:{}", ls.join(","))
            } else if t.lines.len() > 1 {
                format!("{file} (×{})", t.lines.len())
            } else {
                file
            }
        })
        .collect();

    if sorted.len() > limit {
        parts.push(format!("+{} more", sorted.len() - limit));
    }
    parts.join(", ")
}

fn actionable_playbook(h: &BatchEditHint) -> String {
    let id = h.rule_id.as_str();
    if let Some(cmd) = cli_tool_playbook(id) {
        return cmd.to_string();
    }
    if let Some(guide) = structural_or_safety_playbook(id) {
        return guide.to_string();
    }
    match h.patch_kind {
        "mechanical-replace" => {
            "Remove or replace in one bottom-up pass per file; shard disjoint files in parallel."
                .to_string()
        }
        "structural-split" => {
            "Extract cohesive submodules/helpers in top hotspots first; avoid blind regex edits."
                .to_string()
        }
        _ => {
            let trimmed = h.fix.trim();
            if trimmed.is_empty() {
                "Inspect ±2 lines around each hit and edit bottom-up per file.".to_string()
            } else {
                format!("{trimmed} (edit bottom-up per file).")
            }
        }
    }
}

fn cli_tool_playbook(id: &str) -> Option<&'static str> {
    if id.starts_with("CARGO_AUDIT_") {
        Some(
            "Run `cargo audit fix` or `cargo update -p <crate>`, then re-run `deslop pre-pr --with audit`.",
        )
    } else if id.starts_with("CARGO_HAKARI_") {
        Some(
            "Run `cargo hakari generate && cargo hakari manage-deps` to resync the workspace-hack crate.",
        )
    } else if id.starts_with("CARGO_VET_") {
        Some(
            "Run `cargo vet suggest` and record audits with `cargo vet certify <crate> <version>`.",
        )
    } else if id.starts_with("CARGO_LLVM_COV_") {
        Some(
            "Run `cargo llvm-cov --workspace --show-missing-lines` and add unit tests for uncovered branches.",
        )
    } else if id.starts_with("CARGO_MUTANTS_") {
        Some(
            "Run `cargo mutants --in-diff git-diff` and add assertions that kill surviving mutants.",
        )
    } else if id.starts_with("CARGO_ANNEAL_") {
        Some("Strengthen Lean 4 contracts/invariants and re-verify with `cargo anneal verify`.")
    } else if id.starts_with("RUST_ANYTHING_") {
        Some(
            "Inspect parity mismatches via `rust-anything diff` and re-check with `rust-anything obligations . --check`.",
        )
    } else if id.starts_with("FAST_ANYTHING_") {
        Some("Run `fast-anything plan --auto` to benchmark candidate speedups before applying.")
    } else {
        None
    }
}

fn structural_or_safety_playbook(id: &str) -> Option<&'static str> {
    if id.contains("CYCLIC") || id.contains("CYCLE") {
        Some(
            "Break import cycle first by moving shared types into a lower-layer leaf module (run sequentially before parallel refactors).",
        )
    } else if id.contains("ALLOW_OVER_EXPECT") {
        Some(
            "Replace `#[allow(lint)]` with `#[expect(lint, reason = \"...\")]` so stale suppressions warn automatically (parallel-safe).",
        )
    } else if id.contains("ALLOW_WITHOUT_REASON") || id.contains("BROAD_ALLOW") {
        Some(
            "Narrow to specific lints and attach `reason = \"...\"` using `#[expect(...)]` (parallel-safe).",
        )
    } else if id.contains("COMPLEXITY") || id.contains("FUNCTION_LINES") {
        Some(
            "Extract cohesive helper functions in the top hotspot files (edit bottom-up per file; shard disjoint files in parallel).",
        )
    } else if id.contains("LARGE_FILE") || id.contains("TOO_LONG") {
        Some(
            "Split each oversized file into focused sibling submodules and re-export the public surface.",
        )
    } else if id.contains("FAN_IN") || id.contains("FAN_OUT") {
        Some(
            "Narrow module surface or split responsibilities so callers depend on smaller leaf modules.",
        )
    } else if id.contains("UNWRAP") || id.contains("PROD_EXPECT") {
        Some(
            "Propagate with `?` or handle None/Err explicitly (edit bottom-up per file; safe to parallelize across files).",
        )
    } else if id.contains("DBG") || id.contains("CONSOLE") {
        Some(
            "Strip debug print statements in one bottom-up pass across listed files (parallel-safe).",
        )
    } else {
        None
    }
}
