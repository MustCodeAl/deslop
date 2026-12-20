//! Post-build D1 Rust verification steps (`fmt`, `clippy`, `test`, `doc`, `deny`, `machete`, `deslop-please`, `deslopfy`) and target-triggered `rust_kani`.

mod extra_tools;
mod helpers;
pub use helpers::{repo_has_kani_proofs, repo_has_semver_target};

use std::path::{Path, PathBuf};

use core_contract::types::{Layer, Phase, RepoConfig, Status, StepResult};
use core_io::{probe_tool, run_command_bounded};
use core_runner::pack::{FailFastMode, GateContext, missing_tool_step};
use core_runner::step_exec::{
    gate_step_timeout_ms, qualify_step_name, run_bounded_step, run_bounded_step_env,
    should_skip_step, step_from_command_output,
};
use core_scanner::workspace_roots::WorkspaceRoots;

use self::helpers::{combine_test_counts, feature_args, parse_cargo_test_counts};

/// Runs Rust D1 build verification checks across root or nested Cargo roots honoring `--skip`, `--fail-fast`, and `deslop.toml` feature flags.
#[must_use]
pub fn run_rust_build_steps(ctx: &GateContext<'_>) -> Vec<StepResult> {
    let discovered = WorkspaceRoots::discover_on_disk(ctx.root);
    let rust_roots = discovered.rust_roots();
    let targets: Vec<(String, PathBuf)> = if rust_roots.is_empty() {
        vec![(String::new(), ctx.root.to_path_buf())]
    } else {
        rust_roots
            .iter()
            .map(|sub| {
                let path = if sub.is_empty() {
                    ctx.root.to_path_buf()
                } else {
                    ctx.root.join(sub)
                };
                (sub.clone(), path)
            })
            .collect()
    };

    type GateStepFn = fn(&Path, &RepoConfig) -> StepResult;
    let planned: &[(&str, GateStepFn)] = &[
        ("rust_fmt", run_fmt_step),
        ("rust_clippy", run_clippy_step),
        ("rust_test", run_test_step),
        ("rust_doc", run_doc_step),
        ("rust_deny", run_deny_step),
        ("rust_machete", run_machete_step),
        ("rust_deslop_please", run_deslop_please_step),
        ("rust_deslopfy", run_deslopfy_step),
    ];

    let mut steps = Vec::new();
    for (sub, target_root) in &targets {
        for (name, func) in planned {
            let qualified = qualify_step_name(name, sub);
            if should_skip_step(ctx.skip_steps, name, &qualified) {
                continue;
            }
            let mut res = func(target_root, ctx.config);
            res.name = qualified;
            let failed = res.status == Status::Fail;
            steps.push(res);
            if failed && ctx.fail_fast == FailFastMode::StopOnFailure {
                return steps;
            }
        }

        let kani_name = qualify_step_name("rust_kani", sub);
        if ctx.phase == Phase::PrePr
            && !should_skip_step(ctx.skip_steps, "rust_kani", &kani_name)
            && repo_has_kani_proofs(target_root)
        {
            let mut res = run_kani_step(target_root);
            res.name = kani_name;
            let failed = res.status == Status::Fail;
            steps.push(res);
            if failed && ctx.fail_fast == FailFastMode::StopOnFailure {
                return steps;
            }
        }

        let semver_name = qualify_step_name("rust_semver_checks", sub);
        if ctx.phase == Phase::PrePr
            && !should_skip_step(ctx.skip_steps, "rust_semver_checks", &semver_name)
            && repo_has_semver_target(target_root)
        {
            let mut res = run_semver_checks_step(target_root);
            res.name = semver_name;
            let failed = res.status == Status::Fail;
            steps.push(res);
            if failed && ctx.fail_fast == FailFastMode::StopOnFailure {
                return steps;
            }
        }

        if extra_tools::run_extra_rust_steps(ctx, sub, target_root, &mut steps) {
            return steps;
        }
    }

    steps
}

fn run_semver_checks_step(root: &Path) -> StepResult {
    if probe_tool("cargo-semver-checks", "--version", root).is_none() {
        return missing_tool_step(
            "rust_semver_checks",
            "cargo install cargo-semver-checks --locked",
        );
    }
    run_bounded_step(
        "rust_semver_checks",
        "cargo",
        &["semver-checks", "check-release"],
        root,
        "Public library API passed semver compatibility checks",
        "cargo-semver-checks detected a semver-breaking public API change.",
    )
}

fn run_kani_step(root: &Path) -> StepResult {
    if probe_tool("cargo-kani", "--version", root).is_none() {
        return StepResult {
            name: "rust_kani".to_string(),
            layer: Layer::RuntimeD2,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "Kani proof harnesses detected, but `cargo-kani` is not installed."
                .to_string(),
            details: vec![
                "Install: cargo install --locked kani-verifier && cargo kani setup".to_string(),
            ],
            test_counts: None,
        };
    }
    let mut res = run_bounded_step(
        "rust_kani",
        "cargo",
        &["kani", "--workspace"],
        root,
        "Kani bounded model-checking proofs verified cleanly",
        "Kani reported failing formal proof harnesses.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

fn run_fmt_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    run_bounded_step(
        "rust_fmt",
        "cargo",
        &["fmt", "--all", "--", "--check"],
        root,
        "All Rust files are properly formatted",
        "Formatting issues detected — run `cargo fmt --all` to fix them.",
    )
}

/// Detects whether `mbx` (`mr-boxington`) can accelerate Rust build-gate steps
/// without conflicting with an explicit `RUSTC_WRAPPER` or `DESLOP_DISABLE_MBX`.
fn cargo_driver(root: &Path) -> &'static str {
    if std::env::var_os("DESLOP_DISABLE_MBX").is_some() {
        return "cargo";
    }
    if std::env::var_os("RUSTC_WRAPPER").is_some_and(|v| !v.is_empty()) {
        return "cargo";
    }
    if probe_tool("mbx", "--version", root).is_some() {
        "mbx"
    } else {
        "cargo"
    }
}

fn run_clippy_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    let driver = cargo_driver(root);
    let mut owned = vec![
        "clippy".to_string(),
        "--workspace".to_string(),
        "--all-targets".to_string(),
    ];
    owned.extend(feature_args(cfg));
    owned.extend(["--".to_string(), "-D".to_string(), "warnings".to_string()]);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let ok_msg = if driver == "mbx" {
        "Clippy passed with zero warnings (via mbx cache)"
    } else {
        "Clippy passed with zero warnings"
    };
    run_bounded_step(
        "rust_clippy",
        driver,
        &refs,
        root,
        ok_msg,
        "Clippy reported warnings or errors — fix them before proceeding.",
    )
}

fn run_test_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    let feat = feature_args(cfg);
    if probe_tool("cargo-nextest", "--version", root).is_some() {
        let mut nextest_args = vec![
            "nextest".to_string(),
            "run".to_string(),
            "--workspace".to_string(),
            "--no-tests=warn".to_string(),
        ];
        nextest_args.extend(feat.iter().cloned());
        let nextest_refs: Vec<&str> = nextest_args.iter().map(String::as_str).collect();
        let nextest = run_test_cmd_step(
            "rust_test",
            "cargo",
            &nextest_refs,
            root,
            "Workspace tests passed via cargo-nextest",
            "Tests failed via cargo-nextest.",
        );
        if nextest.status != Status::Pass {
            return nextest;
        }
        if is_binary_only_single_crate(root) {
            return nextest;
        }
        let mut doc_args = vec![
            "test".to_string(),
            "--workspace".to_string(),
            "--doc".to_string(),
        ];
        doc_args.extend(feat);
        let doc_refs: Vec<&str> = doc_args.iter().map(String::as_str).collect();
        let driver = cargo_driver(root);
        let ok_doc = if driver == "mbx" {
            "Workspace unit, integration, and doc tests passed cleanly (via mbx cache)"
        } else {
            "Workspace unit, integration, and doc tests passed cleanly"
        };
        let mut doc = run_test_cmd_step(
            "rust_test",
            driver,
            &doc_refs,
            root,
            ok_doc,
            "cargo-nextest passed, but doctests failed.",
        );
        if doc.status == Status::Fail
            && doc
                .details
                .iter()
                .any(|d| d.contains("no library targets found"))
        {
            let mut ok = nextest;
            ok.summary =
                "Workspace tests passed via cargo-nextest (no library targets for doctests)"
                    .to_string();
            return ok;
        }
        doc.duration_ms = doc.duration_ms.saturating_add(nextest.duration_ms);
        doc.test_counts = combine_test_counts(nextest.test_counts, doc.test_counts);
        return doc;
    }

    let driver = cargo_driver(root);
    let ok_test = if driver == "mbx" {
        "All workspace unit, integration, and doc tests passed (via mbx cache)"
    } else {
        "All workspace unit, integration, and doc tests passed"
    };
    let mut test_args = vec!["test".to_string(), "--workspace".to_string()];
    test_args.extend(feat);
    let test_refs: Vec<&str> = test_args.iter().map(String::as_str).collect();
    run_test_cmd_step(
        "rust_test",
        driver,
        &test_refs,
        root,
        ok_test,
        "Cargo tests failed.",
    )
}

fn run_doc_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    let driver = cargo_driver(root);
    let ok_doc = if driver == "mbx" {
        "Rustdoc built cleanly with zero broken links or doc warnings (via mbx cache)"
    } else {
        "Rustdoc built cleanly with zero broken links or doc warnings"
    };
    let mut doc_args = vec![
        "doc".to_string(),
        "--workspace".to_string(),
        "--no-deps".to_string(),
    ];
    doc_args.extend(feature_args(cfg));
    let refs: Vec<&str> = doc_args.iter().map(String::as_str).collect();
    run_bounded_step_env(
        "rust_doc",
        driver,
        &refs,
        &[("RUSTDOCFLAGS", "-D warnings")],
        root,
        ok_doc,
        "Rustdoc reported broken intra-doc links or warnings (`RUSTDOCFLAGS=-D warnings`).",
    )
}

fn find_deny_config(root: &Path) -> Option<PathBuf> {
    let mut cur = Some(root);
    for _ in 0..=4 {
        let dir = cur?;
        let candidate = dir.join("deny.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        cur = dir.parent();
    }
    None
}

fn is_binary_only_single_crate(root: &Path) -> bool {
    if root.join("src/lib.rs").is_file() {
        return false;
    }
    let Ok(toml) = std::fs::read_to_string(root.join("Cargo.toml")) else {
        return false;
    };
    !toml.contains("[workspace]") && !toml.contains("[lib]")
}

fn run_deny_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    let Some(deny_cfg) = find_deny_config(root) else {
        return StepResult {
            name: "rust_deny".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "No `deny.toml` found in crate or parent directories; license and advisory checks were skipped. Run `deslop init --apply` to create one.".to_string(),
            details: Vec::new(),
            test_counts: None,
        };
    };
    if probe_tool("cargo-deny", "--version", root).is_none() {
        return missing_tool_step("rust_deny", "cargo install cargo-deny --locked");
    }
    let cfg_str = deny_cfg.to_string_lossy().to_string();
    let args: Vec<&str> = if deny_cfg.parent() == Some(root) {
        vec!["deny", "check"]
    } else {
        vec!["deny", "--config", cfg_str.as_str(), "check"]
    };
    run_bounded_step(
        "rust_deny",
        "cargo",
        &args,
        root,
        "cargo-deny passed licenses, advisories, bans, and sources",
        "cargo-deny reported license, ban, or security issues.",
    )
}

fn run_machete_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    if probe_tool("cargo-shear", "--version", root).is_some()
        || run_command_bounded("cargo", &["shear", "--version"], root, 2_000)
            .is_ok_and(|o| o.exit_code == Some(0))
    {
        return run_bounded_step(
            "rust_machete",
            "cargo",
            &["shear"],
            root,
            "No unused Cargo dependencies found (cargo-shear)",
            "Unused dependencies found by cargo-shear — remove them to speed up builds.",
        );
    }
    if probe_tool("cargo-machete", "--version", root).is_none() {
        return missing_tool_step(
            "rust_machete",
            "cargo install cargo-shear --locked (or cargo-machete)",
        );
    }
    run_bounded_step(
        "rust_machete",
        "cargo-machete",
        &["."],
        root,
        "No unused Cargo dependencies found",
        "Unused dependencies found in Cargo.toml — remove them to speed up builds.",
    )
}

fn run_deslop_please_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    let available = probe_tool("deslop-please", "--version", root).is_some()
        || run_command_bounded("deslop-please", &["--help"], root, 3_000)
            .is_ok_and(|out| out.exit_code == Some(0));
    if !available {
        return missing_tool_step("rust_deslop_please", "cargo install deslop-please --locked");
    }
    let mut owned = vec!["--lang".to_string(), "rust".to_string()];
    owned.extend(feature_args(cfg));
    if root.join(".deslop-please.allow").is_file() {
        owned.push("--allow".to_string());
        owned.push(".deslop-please.allow".to_string());
    }
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded("deslop-please", &refs, root, timeout_ms);
    let notes: Vec<String> = outcome
        .as_ref()
        .ok()
        .filter(|o| !o.timed_out && o.exit_code == Some(0))
        .map(|o| {
            o.stdout
                .lines()
                .chain(o.stderr.lines())
                .map(str::trim)
                .filter(|l| l.starts_with("note:") || l.contains("allowed entries"))
                .take(8)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let mut step = step_from_command_output(
        "rust_deslop_please",
        "deslop-please",
        timeout_ms,
        outcome,
        "No module cycles, tangles, field leaks, shallow modules, wide dirs, long files, or time-in-test issues",
        "Structural architecture lints failed in deslop-please.",
    );
    if step.status == Status::Pass && !notes.is_empty() {
        step.details = notes;
    }
    step
}

fn run_deslopfy_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    let available = probe_tool("cargo-deslopfy", "--version", root).is_some()
        || run_command_bounded("cargo", &["deslopfy", "--help"], root, 3_000)
            .is_ok_and(|out| out.exit_code == Some(0));
    if !available {
        return missing_tool_step("rust_deslopfy", "cargo install deslopfy --locked");
    }
    run_bounded_step(
        "rust_deslopfy",
        "cargo",
        &["deslopfy"],
        root,
        "deslopfy passed with zero AI-slop or bug-prone Rust findings",
        "deslopfy reported AI-slop or bug-prone Rust patterns — fix the findings or configure deslopfy.toml.",
    )
}

fn run_test_cmd_step(
    name: &str,
    program: &str,
    args: &[&str],
    root: &Path,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded(program, args, root, timeout_ms);
    let counts = outcome
        .as_ref()
        .ok()
        .filter(|out| !out.timed_out && out.exit_code == Some(0))
        .and_then(|out| parse_cargo_test_counts(&out.stdout, &out.stderr));
    let mut step =
        step_from_command_output(name, program, timeout_ms, outcome, ok_summary, fail_summary);
    step.test_counts = counts;
    step
}
