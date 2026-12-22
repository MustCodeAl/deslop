//! Integration tests for `cargo-audit`, `cargo-geiger`, `cargo-llvm-cov`, `cargo-careful`, and `cargo-mutants`.

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use core_contract::types::{Layer, Phase, RepoConfig, Status};
use core_runner::pack::{FailFastMode, GateContext, LanguagePack};
use pack_rust::RustPack;

static EXTRA_TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn base_d1_skips() -> Vec<String> {
    [
        "rust_fmt",
        "rust_clippy",
        "rust_test",
        "rust_doc",
        "rust_deny",
        "rust_machete",
        "rust_deslop_please",
        "rust_deslopfy",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

#[test]
fn doctor_probes_include_all_five_deep_rust_tools() {
    let id = EXTRA_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("deslop-doctor-extra-{}-{id}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();

    let probes = RustPack.doctor_probes(&dir);
    for expected in [
        "cargo-audit",
        "cargo-geiger",
        "cargo-llvm-cov",
        "cargo-careful",
        "cargo-mutants",
        "cargo-anneal",
        "cargo-hakari",
        "cargo-vet",
    ] {
        assert!(
            probes.iter().any(|p| p.name == expected),
            "expected doctor probe for {expected}, got: {:?}",
            probes.iter().map(|p| &p.name).collect::<Vec<_>>()
        );
    }

    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn deep_rust_tools_trigger_via_config_and_coverage_threshold_and_respect_skip() {
    let id = EXTRA_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("deslop-extra-gate-{}-{id}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"extra-demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), "pub fn ok() -> u32 { 42 }\n").unwrap();
    fs::write(dir.join("Cargo.lock"), "# mock lockfile\nversion = 4\n").unwrap();

    let skips = base_d1_skips();

    // 1. In PrePr with Cargo.lock and rust_min_coverage_lines set, audit + llvm-cov trigger automatically.
    let cov_cfg = RepoConfig {
        rust_min_coverage_lines: Some(80),
        ..RepoConfig::default()
    };
    let cov_ctx = GateContext {
        root: &dir,
        phase: Phase::PrePr,
        skip_steps: &skips,
        fail_fast: FailFastMode::RunAll,
        config: &cov_cfg,
    };
    let cov_steps = RustPack.run_build_steps(&cov_ctx);
    let cov_names: Vec<&str> = cov_steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(cov_names, vec!["rust_audit", "rust_llvm_cov"]);
    assert_eq!(cov_steps[0].layer, Layer::BuildD1);
    assert_eq!(cov_steps[1].layer, Layer::RuntimeD2);

    // 2. Enabling all 5 in rust_deep_checks runs all 5 steps in deterministic order.
    let all_cfg = RepoConfig {
        rust_deep_checks: vec![
            "audit".to_string(),
            "geiger".to_string(),
            "llvm-cov".to_string(),
            "careful".to_string(),
            "mutants".to_string(),
        ],
        ..RepoConfig::default()
    };
    let all_ctx = GateContext {
        root: &dir,
        phase: Phase::PostBuild,
        skip_steps: &skips,
        fail_fast: FailFastMode::RunAll,
        config: &all_cfg,
    };
    let all_steps = RustPack.run_build_steps(&all_ctx);
    let all_names: Vec<&str> = all_steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        all_names,
        vec![
            "rust_audit",
            "rust_geiger",
            "rust_llvm_cov",
            "rust_careful",
            "rust_mutants",
        ]
    );
    assert_eq!(all_steps[0].layer, Layer::BuildD1);
    assert_eq!(all_steps[1].layer, Layer::BuildD1);
    assert_eq!(all_steps[2].layer, Layer::RuntimeD2);
    assert_eq!(all_steps[3].layer, Layer::RuntimeD2);
    assert_eq!(all_steps[4].layer, Layer::RuntimeD2);
    for step in &all_steps {
        assert!(matches!(
            step.status,
            Status::Degraded | Status::Pass | Status::Fail
        ));
    }

    // 3. Skipping all 5 leaves zero extra steps.
    let mut skip_all = skips;
    for name in [
        "rust_audit",
        "rust_geiger",
        "rust_llvm_cov",
        "rust_careful",
        "rust_mutants",
    ] {
        skip_all.push(name.to_string());
    }
    let skipped_ctx = GateContext {
        root: &dir,
        phase: Phase::PrePr,
        skip_steps: &skip_all,
        fail_fast: FailFastMode::RunAll,
        config: &all_cfg,
    };
    assert!(RustPack.run_build_steps(&skipped_ctx).is_empty());

    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
}
