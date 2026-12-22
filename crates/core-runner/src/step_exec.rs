//! Shared bounded subprocess step execution and multi-root `--skip` matching for `deslop gate`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use core_contract::types::{Lang, Layer, Status, StepResult};
use core_io::{CommandOutput, probe_tool, run_command_bounded_env};
use core_ratchet::ratchet::{evaluate_ratchet, parse_baseline_json};

use crate::pack::InitAction;

/// Default timeout applied to individual build/lint/test gate steps (10 minutes).
pub const GATE_STEP_TIMEOUT_MS: u64 = 600_000;

static GATE_TIMEOUT_OVERRIDE_MS: AtomicU64 = AtomicU64::new(0);
static GATE_ONLY_STEPS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Sets an explicit per-step timeout override (in seconds) for the current `deslop gate` run.
pub fn set_gate_timeout_override_secs(secs: Option<u64>) {
    let ms = secs
        .filter(|&s| s > 0)
        .map_or(0, |s| s.saturating_mul(1_000));
    GATE_TIMEOUT_OVERRIDE_MS.store(ms, Ordering::Relaxed);
}

/// Resolves the active per-step gate timeout in milliseconds, honoring `--timeout` first,
/// then `DESLOP_GATE_TIMEOUT_SECS`, then `GATE_STEP_TIMEOUT_MS` (600 s).
#[must_use]
pub fn gate_step_timeout_ms() -> u64 {
    let cli_ms = GATE_TIMEOUT_OVERRIDE_MS.load(Ordering::Relaxed);
    if cli_ms > 0 {
        return cli_ms;
    }
    std::env::var("DESLOP_GATE_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&secs| secs > 0)
        .map_or(GATE_STEP_TIMEOUT_MS, |secs| secs.saturating_mul(1_000))
}

/// Restricts the current `deslop gate` run to only the listed step names (empty = run all).
pub fn set_gate_only_steps(only_steps: Vec<String>) {
    if let Ok(mut guard) = GATE_ONLY_STEPS.lock() {
        *guard = only_steps;
    }
}

/// Returns `true` when `skip_steps` matches either the bare step name or the monorepo-qualified name,
/// or when `--only` is active and does not include this step.
#[must_use]
pub fn should_skip_step(skip_steps: &[String], base_name: &str, qualified_name: &str) -> bool {
    if skip_steps
        .iter()
        .any(|s| s == base_name || s == qualified_name)
    {
        return true;
    }
    if let Ok(guard) = GATE_ONLY_STEPS.lock()
        && !guard.is_empty()
    {
        return !guard.iter().any(|s| s == base_name || s == qualified_name);
    }
    false
}

/// Qualifies `base_name` with `(sub_prefix)` when running inside a nested monorepo root.
#[must_use]
pub fn qualify_step_name(base_name: &str, sub_prefix: &str) -> String {
    if sub_prefix.is_empty() {
        base_name.to_string()
    } else {
        format!("{base_name}({sub_prefix})")
    }
}

/// Executes `program` cleanly with `GATE_STEP_TIMEOUT_MS` and builds a `Layer::BuildD1` `StepResult`.
#[must_use]
pub fn run_bounded_step(
    name: &str,
    program: &str,
    args: &[&str],
    root: &Path,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    run_bounded_step_env(name, program, args, &[], root, ok_summary, fail_summary)
}

/// Executes `program` with custom `envs` and builds a `Layer::BuildD1` `StepResult`.
#[must_use]
pub fn run_bounded_step_env(
    name: &str,
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    root: &Path,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded_env(program, args, envs, root, timeout_ms);
    step_from_command_output(name, program, timeout_ms, outcome, ok_summary, fail_summary)
}

/// Converts bounded command execution output into a uniform `Layer::BuildD1` `StepResult`.
#[must_use]
pub fn step_from_command_output(
    name: &str,
    program: &str,
    timeout_ms: u64,
    outcome: Result<CommandOutput, String>,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    match outcome {
        Ok(out) if out.timed_out => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: out.duration_ms,
            summary: format!(
                "Step timed out after {}s while running `{program}` (override with `--timeout <secs>` or `DESLOP_GATE_TIMEOUT_SECS`).",
                timeout_ms / 1_000
            ),
            details: Vec::new(),
            test_counts: None,
        },
        Ok(out) if out.exit_code == Some(0) => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Pass,
            duration_ms: out.duration_ms,
            summary: ok_summary.to_string(),
            details: Vec::new(),
            test_counts: None,
        },
        Ok(out) => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: out.duration_ms,
            summary: fail_summary.to_string(),
            details: collect_failure_tail(&out.stdout, &out.stderr),
            test_counts: None,
        },
        Err(err) => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: 0,
            summary: err,
            details: Vec::new(),
            test_counts: None,
        },
    }
}

/// Extracts up to 25 high-signal diagnostic lines from stderr/stdout, preserving `build.rs`
/// `--- stderr` / `CMake Error` / compiler error headers instead of only trailing backtraces.
#[must_use]
pub fn collect_failure_tail(stdout: &str, stderr: &str) -> Vec<String> {
    let all: Vec<String> = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .map(ToString::to_string)
        .collect();
    if all.len() <= 25 {
        return all;
    }
    if let Some(pos) = all.iter().position(|l| {
        l.contains("--- stderr")
            || l.contains("CMake Error")
            || l.contains("error: failed to run custom build command")
    }) {
        let mut focused: Vec<String> = all[pos..].iter().take(18).cloned().collect();
        let tail_start = all.len().saturating_sub(7);
        if tail_start > pos + focused.len() {
            focused.push("...".to_string());
            focused.extend(all[tail_start..].iter().cloned());
        }
        return focused;
    }
    all[all.len() - 25..].to_vec()
}

/// Computes a smooth, density-normalized 0..=100 audit health score so large repositories
/// show measurable progress between e.g. 116 errors and 23 errors instead of clamping to 0.
#[must_use]
pub fn compute_audit_score(errors: usize, warnings: usize, files_scanned: usize) -> u32 {
    if errors == 0 && warnings == 0 {
        return 100;
    }
    let penalty = (errors as f64).mul_add(15.0, (warnings as f64) * 5.0);
    let scale = ((files_scanned.max(1) as f64) * 4.0).clamp(60.0, 600.0);
    let raw = 100.0 / (1.0 + penalty / scale);
    let rounded = raw.round().clamp(1.0, 99.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 1.0..=99.0"
    )]
    let score = rounded as u32;
    score
}

/// Merges duplicate `deslop.toml` init actions across multiple detected language packs so
/// mixed-language repositories (e.g. Rust + TypeScript) list every detected language.
#[must_use]
pub fn merge_init_actions(actions: Vec<InitAction>, enabled_langs: &[Lang]) -> Vec<InitAction> {
    let mut lang_names: Vec<&'static str> = enabled_langs
        .iter()
        .filter_map(|l| match l {
            Lang::Rust => Some("rust"),
            Lang::Go => Some("go"),
            Lang::TypeScript => Some("typescript"),
            Lang::Agnostic | Lang::CrossWire => None,
        })
        .collect();
    lang_names.sort_unstable();
    lang_names.dedup();
    let langs_line = format!(
        "languages = [{}]",
        lang_names
            .iter()
            .map(|n| format!("\"{n}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut merged = Vec::with_capacity(actions.len());
    for mut action in actions {
        if !seen.insert(action.rel_path.clone()) {
            continue;
        }
        if action.rel_path == "deslop.toml" && !lang_names.is_empty() {
            let replaced: Vec<String> = action
                .content
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("languages = [") {
                        langs_line.clone()
                    } else {
                        line.to_string()
                    }
                })
                .collect();
            action.content = format!(
                "{}
",
                replaced.join(
                    "
"
                )
            );
        }
        merged.push(action);
    }
    merged
}

/// Returns `true` when `.github/workflows` contains at least one `.yml` or `.yaml` workflow file.
#[must_use]
pub fn repo_has_gha_workflows(root: &Path) -> bool {
    let wf_dir = root.join(".github/workflows");
    let Ok(entries) = std::fs::read_dir(&wf_dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.ends_with(".yml") || n.ends_with(".yaml"))
    })
}

/// Runs `zizmor --offline .github/workflows` when installed, or emits a `Degraded` step with install hint.
#[must_use]
pub fn run_gha_zizmor_step(root: &Path) -> StepResult {
    if probe_tool("zizmor", "--version", root).is_none() {
        return StepResult {
            name: "gha_zizmor".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "GitHub Actions workflows found, but `zizmor` is missing.".to_string(),
            details: vec![
                "Install: brew install zizmor or cargo install zizmor --locked".to_string(),
            ],
            test_counts: None,
        };
    }
    run_bounded_step(
        "gha_zizmor",
        "zizmor",
        &["--offline", ".github/workflows"],
        root,
        "`zizmor --offline .github/workflows` passed cleanly",
        "zizmor detected GitHub Actions workflow security findings.",
    )
}

/// Evaluates `.deslop/baseline.json` regressions against `findings` when a baseline file exists.
///
/// # Errors
/// Returns an error if reading or parsing `.deslop/baseline.json` fails.
pub fn evaluate_optional_baseline(
    root: &Path,
    findings: &[core_contract::types::Finding],
    existing_files: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let baseline_path = root.join(".deslop/baseline.json");
    if !baseline_path.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&baseline_path).map_err(|err| {
        format!(
            "Failed reading ratchet baseline '{}': {err}.",
            baseline_path.display()
        )
    })?;
    let baseline = parse_baseline_json(&raw)?;
    let mut current: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for f in findings {
        *current
            .entry(f.rule_id.clone())
            .or_default()
            .entry(f.file.clone())
            .or_insert(0) += 1;
    }
    let report = evaluate_ratchet(&baseline, &current, existing_files, &BTreeSet::new());
    Ok(report.regressions)
}
