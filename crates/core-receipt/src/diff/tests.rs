#![cfg(test)]

use std::collections::BTreeMap;

use super::*;
use crate::builder::{GitDirtyState, ReceiptInput, build_receipt};
use core_contract::types::{AuditSummary, CodeAssumptions};

#[test]
fn diff_catches_new_waiver_and_taint_regression() {
    let base = build_receipt(ReceiptInput {
        generated_at: "2026-12-10T10:00:00Z".to_string(),
        git_head: Some("aaa".to_string()),
        git_dirty: GitDirtyState::Clean,
        toolchain_versions: BTreeMap::new(),
        lockfile_hashes: BTreeMap::new(),
        steps: Vec::new(),
        skipped_steps: Vec::new(),
        assumptions: CodeAssumptions::default(),
        audit: AuditSummary::default(),
    });
    let head = build_receipt(ReceiptInput {
        generated_at: "2026-12-10T10:05:00Z".to_string(),
        git_head: Some("bbb".to_string()),
        git_dirty: GitDirtyState::Clean,
        toolchain_versions: BTreeMap::new(),
        lockfile_hashes: BTreeMap::new(),
        steps: Vec::new(),
        skipped_steps: Vec::new(),
        assumptions: CodeAssumptions {
            waived_count: 1,
            ..CodeAssumptions::default()
        },
        audit: AuditSummary::default(),
    });

    let diff = diff_receipts(&base, &head);
    assert!(diff.regressed);
    assert_eq!(diff.waived_delta, 1);
    assert!(!diff.base_tainted);
    assert!(diff.head_tainted);
}

#[test]
fn diff_catches_test_count_shrink_and_ignored_creep() {
    use core_contract::types::{Layer, Status, StepResult, TestCounts};

    let mk = |passed: usize, ignored: usize| {
        build_receipt(ReceiptInput {
            generated_at: "2026-12-10T10:00:00Z".to_string(),
            git_head: Some("aaa".to_string()),
            git_dirty: GitDirtyState::Clean,
            toolchain_versions: BTreeMap::new(),
            lockfile_hashes: BTreeMap::new(),
            steps: vec![StepResult {
                name: "rust_test".to_string(),
                layer: Layer::BuildD1,
                status: Status::Pass,
                duration_ms: 10,
                summary: "ok".to_string(),
                details: Vec::new(),
                test_counts: Some(TestCounts { passed, ignored }),
            }],
            skipped_steps: Vec::new(),
            assumptions: CodeAssumptions::default(),
            audit: AuditSummary::default(),
        })
    };

    let base = mk(20, 0);
    let shrunk = mk(15, 0);
    let diff_shrink = diff_receipts(&base, &shrunk);
    assert!(diff_shrink.regressed);
    assert_eq!(diff_shrink.tests_passed_delta, -5);

    let ignored = mk(20, 2);
    let diff_ignore = diff_receipts(&base, &ignored);
    assert!(diff_ignore.regressed);
    assert_eq!(diff_ignore.tests_ignored_delta, 2);

    let same = diff_receipts(&base, &mk(20, 0));
    assert!(!same.regressed);

    let json_str = diff_to_json(&diff_shrink);
    let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert_eq!(parsed["regressed"], true);
    assert_eq!(parsed["tests_passed_delta"], -5);
    assert!(!parsed["regression_reasons"].as_array().unwrap().is_empty());
}

#[test]
fn diff_ignores_metric_improvements_and_already_tainted_base() {
    use core_contract::types::{Layer, Status, StepResult};

    let degraded_step = |name: &str| StepResult {
        name: name.to_string(),
        layer: Layer::BuildD1,
        status: Status::Degraded,
        duration_ms: 1,
        summary: "missing".to_string(),
        details: Vec::new(),
        test_counts: None,
    };
    let base = build_receipt(ReceiptInput {
        generated_at: "2026-12-10T10:00:00Z".to_string(),
        git_head: Some("aaa".to_string()),
        git_dirty: GitDirtyState::Dirty,
        toolchain_versions: BTreeMap::new(),
        lockfile_hashes: BTreeMap::new(),
        steps: vec![degraded_step("cargo_deny")],
        skipped_steps: vec!["rust_audit".to_string()],
        assumptions: CodeAssumptions {
            waived_count: 2,
            expired_waivers: 2,
            allow_attributes: 2,
            unsafe_blocks: 2,
            ffi_externs: 2,
            inline_asm: 2,
            capabilities: BTreeMap::new(),
            project_waivers: Vec::new(),
        },
        audit: AuditSummary {
            files_scanned: 5,
            errors: 2,
            warnings: 2,
            waived_count: 2,
            stale_waivers: 0,
            score: 80,
            duration_ms: 5,
        },
    });
    let head = build_receipt(ReceiptInput {
        generated_at: "2026-12-10T10:05:00Z".to_string(),
        git_head: Some("bbb".to_string()),
        git_dirty: GitDirtyState::Dirty,
        toolchain_versions: BTreeMap::new(),
        lockfile_hashes: BTreeMap::new(),
        steps: Vec::new(),
        skipped_steps: Vec::new(),
        assumptions: CodeAssumptions::default(),
        audit: AuditSummary {
            files_scanned: 5,
            errors: 0,
            warnings: 0,
            waived_count: 0,
            stale_waivers: 0,
            score: 100,
            duration_ms: 5,
        },
    });
    assert!(base.tainted);
    assert!(head.tainted);
    let diff = diff_receipts(&base, &head);
    assert!(!diff.regressed);
    assert!(diff.regression_reasons.is_empty());
    assert_eq!(diff.waived_delta, -2);
    assert_eq!(diff.unsafe_blocks_delta, -2);
    assert_eq!(diff.errors_delta, -2);
    assert_eq!(diff.warnings_delta, -2);
}

#[test]
fn diff_catches_newly_introduced_capability_surfaces_and_ignores_existing_ones() {
    let mk_caps = |caps: &[(&str, usize)]| {
        let mut map = BTreeMap::new();
        for (k, v) in caps {
            map.insert((*k).to_string(), *v);
        }
        build_receipt(ReceiptInput {
            generated_at: "2026-12-10T10:00:00Z".to_string(),
            git_head: Some("aaa".to_string()),
            git_dirty: GitDirtyState::Clean,
            toolchain_versions: BTreeMap::new(),
            lockfile_hashes: BTreeMap::new(),
            steps: Vec::new(),
            skipped_steps: Vec::new(),
            assumptions: CodeAssumptions {
                capabilities: map,
                ..CodeAssumptions::default()
            },
            audit: AuditSummary::default(),
        })
    };

    let base = mk_caps(&[("exec", 2)]);
    let same_plus_more_exec = mk_caps(&[("exec", 5), ("network", 0)]);
    let no_creep = diff_receipts(&base, &same_plus_more_exec);
    assert!(
        !no_creep.regressed,
        "unexpected creep: {:?}",
        no_creep.regression_reasons
    );
    assert!(no_creep.added_capabilities.is_empty());

    let added_net = mk_caps(&[("exec", 2), ("network", 1)]);
    let creep = diff_receipts(&base, &added_net);
    assert!(creep.regressed);
    assert_eq!(creep.added_capabilities, vec!["network".to_string()]);
    let json_val: serde_json::Value = serde_json::from_str(&diff_to_json(&creep)).unwrap();
    assert_eq!(
        json_val["added_capabilities"],
        serde_json::json!(["network"])
    );
}
