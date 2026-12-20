//! Deep Rust security, unsafe-audit, coverage, UB-checking, and mutation-testing gate steps
//! (`cargo-audit`, `cargo-geiger`, `cargo-llvm-cov`, `cargo-careful`, `cargo-mutants`).

use std::path::Path;

use core_contract::types::{Layer, Phase, RepoConfig, Status, StepResult};
use core_io::probe_tool;
use core_runner::pack::{FailFastMode, GateContext, missing_tool_step};
use core_runner::step_exec::{qualify_step_name, run_bounded_step, should_skip_step};

use super::helpers::feature_args;

/// Runs optional and `pre-pr` deep Rust verification steps for one Cargo workspace root.
///
/// Returns `true` when `fail_fast == StopOnFailure` and a step failed.
pub(super) fn run_extra_rust_steps(
    ctx: &GateContext<'_>,
    sub: &str,
    target_root: &Path,
    steps: &mut Vec<StepResult>,
) -> bool {
    let has_lock = target_root.join("Cargo.lock").is_file();
    let wanted = |key: &str| ctx.config.rust_deep_checks.iter().any(|item| item == key);

    let audit_due = (ctx.phase == Phase::PrePr && has_lock) || wanted("audit");
    if audit_due
        && push_step(
            ctx,
            sub,
            "rust_audit",
            || run_audit_step(target_root),
            steps,
        )
    {
        return true;
    }

    if wanted("geiger")
        && push_step(
            ctx,
            sub,
            "rust_geiger",
            || run_geiger_step(target_root, ctx.config),
            steps,
        )
    {
        return true;
    }

    let cov_due = wanted("llvm-cov")
        || (ctx.phase == Phase::PrePr && ctx.config.rust_min_coverage_lines.is_some());
    if cov_due
        && push_step(
            ctx,
            sub,
            "rust_llvm_cov",
            || run_llvm_cov_step(target_root, ctx.config),
            steps,
        )
    {
        return true;
    }

    if wanted("careful")
        && push_step(
            ctx,
            sub,
            "rust_careful",
            || run_careful_step(target_root, ctx.config),
            steps,
        )
    {
        return true;
    }

    if wanted("mutants")
        && push_step(
            ctx,
            sub,
            "rust_mutants",
            || run_mutants_step(target_root, ctx.config),
            steps,
        )
    {
        return true;
    }

    let hakari_due = wanted("hakari")
        || (ctx.phase == Phase::PrePr && target_root.join(".config/hakari.toml").is_file());
    if hakari_due
        && push_step(
            ctx,
            sub,
            "rust_hakari",
            || run_hakari_step(target_root),
            steps,
        )
    {
        return true;
    }

    let vet_due = wanted("vet")
        || (ctx.phase == Phase::PrePr && target_root.join("supply-chain/config.toml").is_file());
    if vet_due && push_step(ctx, sub, "rust_vet", || run_vet_step(target_root), steps) {
        return true;
    }

    let anneal_due = wanted("anneal")
        || (ctx.phase == Phase::PrePr && target_root.join("anneal.toml").is_file());
    anneal_due
        && push_step(
            ctx,
            sub,
            "rust_anneal",
            || run_anneal_step(target_root),
            steps,
        )
}

fn push_step<F>(
    ctx: &GateContext<'_>,
    sub: &str,
    base_name: &str,
    run: F,
    steps: &mut Vec<StepResult>,
) -> bool
where
    F: FnOnce() -> StepResult,
{
    let qualified = qualify_step_name(base_name, sub);
    if should_skip_step(ctx.skip_steps, base_name, &qualified) {
        return false;
    }
    let mut res = run();
    res.name = qualified;
    let failed = res.status == Status::Fail;
    steps.push(res);
    failed && ctx.fail_fast == FailFastMode::StopOnFailure
}

fn missing_d2_step(name: &str, install_hint: &str) -> StepResult {
    let mut step = missing_tool_step(name, install_hint);
    step.layer = Layer::RuntimeD2;
    step
}

fn run_audit_step(root: &Path) -> StepResult {
    if !root.join("Cargo.lock").is_file() {
        return StepResult {
            name: "rust_audit".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "No `Cargo.lock` found; cargo-audit requires a lockfile to inspect RustSec advisories.".to_string(),
            details: vec!["Run `cargo generate-lockfile` first.".to_string()],
            test_counts: None,
        };
    }
    if probe_tool("cargo-audit", "--version", root).is_none() {
        return missing_tool_step("rust_audit", "cargo install cargo-audit --locked");
    }
    run_bounded_step(
        "rust_audit",
        "cargo",
        &["audit"],
        root,
        "cargo-audit found zero known RustSec vulnerabilities in Cargo.lock",
        "cargo-audit detected one or more RustSec security advisories in Cargo.lock.",
    )
}

fn run_geiger_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    if probe_tool("cargo-geiger", "--version", root).is_none() {
        return missing_tool_step("rust_geiger", "cargo install cargo-geiger --locked");
    }
    let mut owned = vec!["geiger".to_string(), "--all-targets".to_string()];
    owned.extend(feature_args(cfg));
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    run_bounded_step(
        "rust_geiger",
        "cargo",
        &refs,
        root,
        "cargo-geiger completed unsafe-code surface audit cleanly",
        "cargo-geiger reported an error or forbidden unsafe-code policy violation.",
    )
}

fn run_llvm_cov_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    if probe_tool("cargo-llvm-cov", "--version", root).is_none() {
        return missing_d2_step(
            "rust_llvm_cov",
            "cargo install cargo-llvm-cov --locked && rustup component add llvm-tools-preview",
        );
    }
    let mut owned = vec![
        "llvm-cov".to_string(),
        "--workspace".to_string(),
        "--summary-only".to_string(),
    ];
    owned.extend(feature_args(cfg));
    let threshold_msg = if let Some(min_lines) = cfg.rust_min_coverage_lines {
        owned.push("--fail-under-lines".to_string());
        owned.push(min_lines.to_string());
        format!("cargo-llvm-cov met minimum {min_lines}% line coverage threshold")
    } else {
        "cargo-llvm-cov collected workspace coverage summary cleanly".to_string()
    };
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut res = run_bounded_step(
        "rust_llvm_cov",
        "cargo",
        &refs,
        root,
        &threshold_msg,
        "cargo-llvm-cov failed tests or fell below the configured line coverage threshold.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

fn run_careful_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    if probe_tool("cargo-careful", "--version", root).is_none() {
        return missing_d2_step(
            "rust_careful",
            "cargo install cargo-careful --locked && rustup component add rust-src --toolchain nightly",
        );
    }
    let mut owned = vec![
        "careful".to_string(),
        "test".to_string(),
        "--workspace".to_string(),
    ];
    owned.extend(feature_args(cfg));
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut res = run_bounded_step(
        "rust_careful",
        "cargo",
        &refs,
        root,
        "cargo-careful test suite passed with extra std debug and UB checks enabled",
        "cargo-careful detected a test failure or undefined-behavior assertion violation.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

fn run_mutants_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    if probe_tool("cargo-mutants", "--version", root).is_none() {
        return missing_d2_step("rust_mutants", "cargo install cargo-mutants --locked");
    }
    let mut owned = vec![
        "mutants".to_string(),
        "--workspace".to_string(),
        "--no-times".to_string(),
    ];
    owned.extend(feature_args(cfg));
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut res = run_bounded_step(
        "rust_mutants",
        "cargo",
        &refs,
        root,
        "cargo-mutants verified test suite killed all generated mutants",
        "cargo-mutants found surviving (missed) mutants — strengthen tests for the mutated paths.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

fn run_hakari_step(root: &Path) -> StepResult {
    if !root.join(".config/hakari.toml").is_file() {
        return StepResult {
            name: "rust_hakari".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "No `.config/hakari.toml` found; run `cargo hakari init` to configure workspace-hack unification.".to_string(),
            details: Vec::new(),
            test_counts: None,
        };
    }
    if probe_tool("cargo-hakari", "--version", root).is_none() {
        return missing_tool_step("rust_hakari", "cargo install cargo-hakari --locked");
    }
    run_bounded_step(
        "rust_hakari",
        "cargo",
        &["hakari", "verify"],
        root,
        "cargo-hakari verified workspace-hack feature unification cleanly",
        "cargo-hakari reported workspace-hack drift — run `cargo hakari generate && cargo hakari manage-deps`.",
    )
}

fn run_vet_step(root: &Path) -> StepResult {
    if !root.join("supply-chain/config.toml").is_file() {
        return StepResult {
            name: "rust_vet".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "No `supply-chain/config.toml` found; run `cargo vet init` to enable supply-chain audits.".to_string(),
            details: Vec::new(),
            test_counts: None,
        };
    }
    if probe_tool("cargo-vet", "--version", root).is_none() {
        return missing_tool_step("rust_vet", "cargo install cargo-vet --locked");
    }
    run_bounded_step(
        "rust_vet",
        "cargo",
        &["vet", "--locked"],
        root,
        "cargo-vet verified all third-party crates against supply-chain audits",
        "cargo-vet found unaudited or uncertified crates in Cargo.lock.",
    )
}

fn run_anneal_step(root: &Path) -> StepResult {
    if probe_tool("cargo-anneal", "--version", root).is_none() {
        return missing_d2_step(
            "rust_anneal",
            "cargo install --locked cargo-anneal && cargo anneal setup",
        );
    }
    let mut res = run_bounded_step(
        "rust_anneal",
        "cargo",
        &["anneal", "verify"],
        root,
        "cargo-anneal verified Lean 4 formal contracts and unsafe obligations cleanly",
        "cargo-anneal reported failing or unproven Lean 4 verification obligations.",
    );
    res.layer = Layer::RuntimeD2;
    res
}
