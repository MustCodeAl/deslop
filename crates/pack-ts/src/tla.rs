//! Target-triggered `tla-ts` (`tla`) D2 formal verification discovery, probing, and execution.

use std::collections::BTreeSet;
use std::path::Path;

use core_contract::config::load_repo_config;
use core_contract::types::{Layer, RepoConfig, Status, StepResult};
use core_io::{normalize_rel_path, run_command_bounded, sanitize_terminal_text};
use core_runner::step_exec::run_bounded_step;
use core_scanner::walker::discover_files;

const TLA_INSTALL_HINT: &str = "Install: bun add -d tla (or npm install -D tla)";

/// Discovers `*.tla.ts` models, `*.tla` specs paired with a sibling `.cfg`, and configured `ts_tla_specs`.
#[must_use]
pub fn discover_tla_specs(target_root: &Path, configured_specs: &[String]) -> Vec<String> {
    let mut specs = BTreeSet::new();
    let files = discover_files(target_root, &RepoConfig::default());
    for file in files {
        if file.rel_path.ends_with(".tla.ts")
            || (file.rel_path.ends_with(".tla") && file.abs_path.with_extension("cfg").is_file())
        {
            specs.insert(file.rel_path);
        }
    }
    for raw in configured_specs {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let candidate = target_root.join(trimmed);
        if candidate.is_file()
            && let Some(rel) = normalize_rel_path(target_root, &candidate)
        {
            specs.insert(rel);
        }
    }
    specs.into_iter().collect()
}

/// Returns `true` when `root` contains auto-discovered or configured `tla-ts` formal specs.
#[must_use]
pub fn repo_has_tla_specs(root: &Path) -> bool {
    let cfg = load_repo_config(root).unwrap_or_default();
    !discover_tla_specs(root, &cfg.ts_tla_specs).is_empty()
}

/// Resolves a local or global `tla` executable without ever downloading from the network.
pub(crate) fn resolve_tla_binary(
    workspace_root: &Path,
    target_root: &Path,
) -> Option<(String, String)> {
    let mut candidates = Vec::new();
    let local_bin = target_root.join("node_modules/.bin/tla");
    if local_bin.is_file() {
        candidates.push(local_bin.to_string_lossy().into_owned());
    }
    let ws_bin = workspace_root.join("node_modules/.bin/tla");
    if ws_bin != local_bin && ws_bin.is_file() {
        candidates.push(ws_bin.to_string_lossy().into_owned());
    }
    candidates.push("tla".to_string());

    for bin in candidates {
        if let Some(obs) = probe_tla_bin(&bin, target_root) {
            return Some((bin, obs));
        }
    }
    None
}

fn probe_tla_bin(bin: &str, cwd: &Path) -> Option<String> {
    if let Ok(out) = run_command_bounded(bin, &["tlapm", "--version"], cwd, 4_000)
        && !out.timed_out
        && out.exit_code == Some(0)
        && let Some(line) = out
            .stdout
            .lines()
            .chain(out.stderr.lines())
            .find(|l| !l.trim().is_empty())
    {
        return Some(sanitize_terminal_text(line.trim()));
    }
    // `tla -h` prints usage and exits with status 1, matching TLC.
    if let Ok(out) = run_command_bounded(bin, &["-h"], cwd, 4_000)
        && !out.timed_out
        && (out.stdout.contains("Usage: tla") || out.stderr.contains("Usage: tla"))
    {
        return Some("tla-ts CLI".to_string());
    }
    None
}

/// Runs `tla-ts` model checking over `specs` at tier `Layer::RuntimeD2`.
pub(crate) fn run_tla_step(
    workspace_root: &Path,
    target_root: &Path,
    specs: &[String],
) -> StepResult {
    let Some((bin, _obs)) = resolve_tla_binary(workspace_root, target_root) else {
        return StepResult {
            name: "ts_tla".to_string(),
            layer: Layer::RuntimeD2,
            status: Status::Degraded,
            duration_ms: 0,
            summary: format!(
                "TLA-ts formal specs detected ({} file(s)), but `tla` is not installed.",
                specs.len()
            ),
            details: vec![TLA_INSTALL_HINT.to_string()],
            test_counts: None,
        };
    };

    let spec_refs: Vec<&str> = specs.iter().map(String::as_str).collect();
    let ok_summary = format!(
        "TLA-ts formally verified {} spec(s) with zero invariant or temporal violations",
        specs.len()
    );
    let fail_summary =
        "TLA-ts reported a formal invariant, deadlock, or temporal violation.".to_string();
    let mut res = run_bounded_step(
        "ts_tla",
        &bin,
        &spec_refs,
        target_root,
        &ok_summary,
        &fail_summary,
    );
    res.layer = Layer::RuntimeD2;
    res
}
