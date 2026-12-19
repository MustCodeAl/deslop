//! Target-triggered `tla-ts` D2 gate step, discovery, and doctor probe tests.

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use core_contract::types::{Layer, Phase, RepoConfig, Status};
use core_runner::pack::{FailFastMode, GateContext, LanguagePack, ProbeLevel};
use pack_ts::TypeScriptPack;
use pack_ts::tla::{discover_tla_specs, repo_has_tla_specs};

static TLA_TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn d1_skips() -> Vec<String> {
    ["ts_typecheck", "ts_lint", "ts_knip"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

fn fresh_temp_dir(label: &str) -> std::path::PathBuf {
    let id = TLA_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("deslop-tla-{label}-{}-{id}", std::process::id()))
}

#[test]
fn discovers_tla_ts_and_cfg_paired_tla_specs_while_ignoring_vendor_and_bare_tla() {
    let dir = fresh_temp_dir("discover");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("specs")).unwrap();
    fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
    fs::create_dir_all(dir.join("dist")).unwrap();

    fs::write(dir.join("package.json"), "{\"name\":\"demo\"}\n").unwrap();
    fs::write(
        dir.join("node_modules/pkg/ignored.tla.ts"),
        "export const inv = () => true;\n",
    )
    .unwrap();
    fs::write(
        dir.join("dist/ignored.tla.ts"),
        "export const inv = () => true;\n",
    )
    .unwrap();
    fs::write(
        dir.join("specs/Helper.tla"),
        "---- MODULE Helper ----\n====\n",
    )
    .unwrap();

    assert!(discover_tla_specs(&dir, &[]).is_empty());
    assert!(!repo_has_tla_specs(&dir));

    fs::write(
        dir.join("src/counter.tla.ts"),
        "let n = 0;\nexport const inc = () => { n += 1; };\nexport const ok = () => n < 3;\n",
    )
    .unwrap();
    fs::write(dir.join("specs/Lock.tla"), "---- MODULE Lock ----\n====\n").unwrap();
    fs::write(dir.join("specs/Lock.cfg"), "SPECIFICATION Spec\n").unwrap();
    fs::write(dir.join("src/state.ts"), "export const x = 1;\n").unwrap();

    let configured = vec!["src/state.ts".to_string(), "src/missing.ts".to_string()];
    assert_eq!(
        discover_tla_specs(&dir, &configured),
        vec![
            "specs/Lock.tla".to_string(),
            "src/counter.tla.ts".to_string(),
            "src/state.ts".to_string(),
        ]
    );

    fs::write(
        dir.join("deslop.toml"),
        "ts_tla_specs = [\"src/state.ts\"]\n",
    )
    .unwrap();
    assert!(repo_has_tla_specs(&dir));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn triggers_only_on_pre_pr_and_honors_skip_and_degraded_missing_tool() {
    let dir = fresh_temp_dir("phase");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("package.json"), "{\"name\":\"demo\"}\n").unwrap();
    fs::write(dir.join("src/app.ts"), "export const ok = true;\n").unwrap();

    let cfg = RepoConfig::default();
    let skips = d1_skips();
    let empty_pre_pr = GateContext {
        root: &dir,
        phase: Phase::PrePr,
        skip_steps: &skips,
        fail_fast: FailFastMode::RunAll,
        config: &cfg,
    };
    assert!(TypeScriptPack.run_build_steps(&empty_pre_pr).is_empty());

    fs::write(
        dir.join("src/counter.tla.ts"),
        "export const ok = () => true;\n",
    )
    .unwrap();

    let post_build_ctx = GateContext {
        root: &dir,
        phase: Phase::PostBuild,
        skip_steps: &skips,
        fail_fast: FailFastMode::RunAll,
        config: &cfg,
    };
    assert!(TypeScriptPack.run_build_steps(&post_build_ctx).is_empty());

    let pre_pr_ctx = GateContext {
        root: &dir,
        phase: Phase::PrePr,
        skip_steps: &skips,
        fail_fast: FailFastMode::RunAll,
        config: &cfg,
    };
    let steps = TypeScriptPack.run_build_steps(&pre_pr_ctx);
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].name, "ts_tla");
    assert_eq!(steps[0].layer, Layer::RuntimeD2);
    assert!(matches!(
        steps[0].status,
        Status::Degraded | Status::Pass | Status::Fail
    ));

    let mut skip_tla = skips;
    skip_tla.push("ts_tla".to_string());
    let skipped_ctx = GateContext {
        root: &dir,
        phase: Phase::PrePr,
        skip_steps: &skip_tla,
        fail_fast: FailFastMode::RunAll,
        config: &cfg,
    };
    assert!(TypeScriptPack.run_build_steps(&skipped_ctx).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn mock_tla_binary_passes_and_fails_loudly_with_counterexample() {
    use std::os::unix::fs::PermissionsExt;

    let dir = fresh_temp_dir("mock");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("node_modules/.bin")).unwrap();
    fs::write(dir.join("package.json"), "{\"name\":\"demo\"}\n").unwrap();
    fs::write(
        dir.join("src/counter.tla.ts"),
        "let n = 0;\nexport const inc = () => { n += 1; };\nexport const ok = () => n < 3;\n",
    )
    .unwrap();

    let bin_path = dir.join("node_modules/.bin/tla");
    fs::write(
        &bin_path,
        "#!/bin/sh\nif [ \"$1\" = \"tlapm\" ] && [ \"$2\" = \"--version\" ]; then\n  echo \"tla-ts 0.0.22\"\n  exit 0\nfi\necho \"args:$*\"\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755)).unwrap();

    let doctor = TypeScriptPack.doctor_probes(&dir);
    let tla_check = doctor.iter().find(|c| c.name == "tla").unwrap();
    assert_eq!(tla_check.level, ProbeLevel::Healthy);
    assert_eq!(tla_check.observation, "tla-ts 0.0.22");

    let cfg = RepoConfig::default();
    let skips = d1_skips();
    let ctx = GateContext {
        root: &dir,
        phase: Phase::PrePr,
        skip_steps: &skips,
        fail_fast: FailFastMode::RunAll,
        config: &cfg,
    };
    let ok_steps = TypeScriptPack.run_build_steps(&ctx);
    assert_eq!(ok_steps.len(), 1);
    assert_eq!(ok_steps[0].status, Status::Pass);
    assert_eq!(ok_steps[0].layer, Layer::RuntimeD2);

    fs::write(
        &bin_path,
        "#!/bin/sh\nif [ \"$1\" = \"tlapm\" ] && [ \"$2\" = \"--version\" ]; then\n  echo \"tla-ts 0.0.22\"\n  exit 0\nfi\necho \"Error: Invariant ok is violated.\"\necho \"State 3: <inc line 2> n = 3\"\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755)).unwrap();

    let fail_steps = TypeScriptPack.run_build_steps(&ctx);
    assert_eq!(fail_steps.len(), 1);
    assert_eq!(fail_steps[0].status, Status::Fail);
    assert_eq!(fail_steps[0].layer, Layer::RuntimeD2);
    assert!(
        fail_steps[0]
            .details
            .iter()
            .any(|l| l.contains("Invariant ok is violated")),
        "details: {:?}",
        fail_steps[0].details
    );

    let _ = fs::remove_dir_all(&dir);
}
