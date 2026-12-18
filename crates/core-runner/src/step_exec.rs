//! Shared bounded subprocess step execution and multi-root `--skip` matching for `deslop gate`.

use std::path::Path;

use core_contract::types::{Layer, Status, StepResult};
use core_io::{CommandOutput, run_command_bounded_env};

/// Standard timeout applied to individual build/lint/test gate steps (3 minutes).
pub const GATE_STEP_TIMEOUT_MS: u64 = 180_000;

/// Returns `true` when `skip_steps` matches either the bare step name or the monorepo-qualified name.
#[must_use]
pub fn should_skip_step(skip_steps: &[String], base_name: &str, qualified_name: &str) -> bool {
    skip_steps
        .iter()
        .any(|s| s == base_name || s == qualified_name)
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
    let outcome = run_command_bounded_env(program, args, envs, root, GATE_STEP_TIMEOUT_MS);
    step_from_command_output(
        name,
        program,
        GATE_STEP_TIMEOUT_MS,
        outcome,
        ok_summary,
        fail_summary,
    )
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
            summary: format!("Step timed out after {timeout_ms} ms while running `{program}`."),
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

/// Extracts up to the last 25 non-empty lines from stderr followed by stdout.
#[must_use]
pub fn collect_failure_tail(stdout: &str, stderr: &str) -> Vec<String> {
    let mut lines: Vec<String> = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .map(ToString::to_string)
        .collect();
    if lines.len() > 25 {
        lines.drain(0..lines.len() - 25);
    }
    lines
}
