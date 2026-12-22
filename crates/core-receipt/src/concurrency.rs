//! Deadlock-avoidance and parallel wave planner for concurrent subagent remediation.

use std::collections::{BTreeMap, BTreeSet};

use core_contract::types::Finding;
use serde_json::{Value, json};

use crate::batch_hints::finding_priority;

struct FileWork<'a> {
    priority: &'static str,
    priority_rank: u8,
    rules: BTreeSet<&'a str>,
    count: usize,
    has_structural: bool,
    is_lock_file: bool,
}

fn is_manifest_or_root_lock(path: &str) -> bool {
    let base = path.rsplit('/').next().unwrap_or(path);
    matches!(
        base,
        "Cargo.toml"
            | "Cargo.lock"
            | "deslop.toml"
            | "package.json"
            | "tsconfig.json"
            | "go.mod"
            | "go.sum"
            | "lib.rs"
            | "mod.rs"
    )
}

fn is_structural_rule(rule_id: &str) -> bool {
    rule_id.contains("TOO_LONG")
        || rule_id.contains("CYCLE")
        || rule_id.contains("SHALLOW")
        || rule_id.contains("LAYER")
}

/// Builds a deadlock-safe parallel wave plan and contention hazard report for subagents.
///
/// Guarantees:
/// - Every parallel shard owns a strictly disjoint set of files (`owned_files`), preventing write races.
/// - Multiple rules hitting the same file are merged into one shard (`shared_file_contention` mitigated).
/// - Manifests, module roots (`lib.rs`/`mod.rs`), and structural splits are isolated into a serial barrier wave.
#[must_use]
pub fn build_concurrency_plan_json(findings: &[Finding]) -> Value {
    if findings.is_empty() {
        return json!({
            "max_safe_parallelism": 0,
            "coordinator_rule": "No open findings.",
            "hazards": [],
            "waves": [],
        });
    }

    let mut per_file: BTreeMap<&str, FileWork<'_>> = BTreeMap::new();
    for f in findings {
        let (prio, rank, _) = finding_priority(f);
        let entry = per_file.entry(f.file.as_str()).or_insert_with(|| FileWork {
            priority: prio,
            priority_rank: rank,
            rules: BTreeSet::new(),
            count: 0,
            has_structural: false,
            is_lock_file: is_manifest_or_root_lock(&f.file),
        });
        if rank < entry.priority_rank {
            entry.priority = prio;
            entry.priority_rank = rank;
        }
        entry.rules.insert(f.rule_id.as_str());
        entry.count += 1;
        if is_structural_rule(&f.rule_id) {
            entry.has_structural = true;
        }
    }

    let mut hazards: Vec<Value> = Vec::new();
    let mut serial_files: Vec<(&str, &FileWork<'_>)> = Vec::new();
    let mut parallel_files: Vec<(&str, &FileWork<'_>)> = Vec::new();

    for (file, work) in &per_file {
        if work.rules.len() >= 2 {
            hazards.push(json!({
                "kind": "shared_file_contention",
                "severity": "mitigated",
                "file": file,
                "rules": work.rules.iter().copied().collect::<Vec<_>>(),
                "reason": "Multiple rules touch this file; merged into one exclusive shard to prevent write races.",
            }));
        }
        if work.is_lock_file {
            hazards.push(json!({
                "kind": "manifest_or_root_lock",
                "severity": "blocking",
                "file": file,
                "rules": work.rules.iter().copied().collect::<Vec<_>>(),
                "reason": "Manifest or module-root file locks builds/imports across crates; isolated in serial barrier wave.",
            }));
        }
        if work.has_structural {
            hazards.push(json!({
                "kind": "structural_refactor_barrier",
                "severity": "blocking",
                "file": file,
                "rules": work.rules.iter().copied().collect::<Vec<_>>(),
                "reason": "Structural split or cycle fix moves symbols across files; isolated in serial barrier wave.",
            }));
        }

        if work.is_lock_file || work.has_structural {
            serial_files.push((*file, work));
        } else {
            parallel_files.push((*file, work));
        }
    }

    let sort_work = |a: &(&str, &FileWork<'_>), b: &(&str, &FileWork<'_>)| {
        a.1.priority_rank
            .cmp(&b.1.priority_rank)
            .then_with(|| b.1.count.cmp(&a.1.count))
            .then_with(|| a.0.cmp(b.0))
    };
    serial_files.sort_by(sort_work);
    parallel_files.sort_by(sort_work);

    let mut waves: Vec<Value> = Vec::new();
    let mut wave_num = 1usize;

    if !serial_files.is_empty() {
        let shards: Vec<Value> = serial_files
            .iter()
            .enumerate()
            .map(|(idx, (file, w))| {
                json!({
                    "shard_id": format!("serial-{}", idx + 1),
                    "priority": w.priority,
                    "priority_rank": w.priority_rank,
                    "owned_files": [file],
                    "rules": w.rules.iter().copied().collect::<Vec<_>>(),
                    "finding_count": w.count,
                    "verify_scope": "run coordinator gate after structural/root edit before spawning parallel workers",
                })
            })
            .collect();
        waves.push(json!({
            "wave": wave_num,
            "mode": "serial",
            "max_parallel": 1,
            "reason": "Barrier wave for manifests, module roots, or structural splits that would deadlock parallel workers",
            "shards": shards,
        }));
        wave_num += 1;
    }

    let max_parallel = parallel_files.len();
    if !parallel_files.is_empty() {
        let shards: Vec<Value> = parallel_files
            .iter()
            .enumerate()
            .map(|(idx, (file, w))| {
                json!({
                    "shard_id": format!("parallel-{}", idx + 1),
                    "priority": w.priority,
                    "priority_rank": w.priority_rank,
                    "owned_files": [file],
                    "rules": w.rules.iter().copied().collect::<Vec<_>>(),
                    "finding_count": w.count,
                    "verify_scope": "edit-only (do not run concurrent cargo builds or write receipts; coordinator verifies after wave)",
                })
            })
            .collect();
        waves.push(json!({
            "wave": wave_num,
            "mode": "parallel",
            "max_parallel": max_parallel,
            "reason": "Pairwise-disjoint file shards safe for concurrent subagents",
            "shards": shards,
        }));
    }

    json!({
        "max_safe_parallelism": max_parallel.max(usize::from(!serial_files.is_empty())),
        "coordinator_rule": "Subagents edit only their owned_files; never run concurrent cargo builds or write .deslop/receipt.json from parallel workers. Run one coordinator `deslop check --changed --strict` after each wave.",
        "hazards": hazards,
        "waves": waves,
    })
}

#[cfg(test)]
mod tests {
    use core_contract::types::{Lang, Layer, Severity};

    use super::*;

    fn mk(rule_id: &str, file: &str, line: usize, severity: Severity) -> Finding {
        Finding {
            rule_id: rule_id.to_string(),
            lang: Lang::Rust,
            layer: Layer::StaticD0,
            severity,
            file: file.to_string(),
            line,
            what: "sample".to_string(),
            why: "reason".to_string(),
            fix: "fix".to_string(),
            snippet: String::new(),
        }
    }

    #[test]
    fn isolates_structural_and_root_locks_and_shards_disjoint_files() {
        let findings = vec![
            mk(
                "RUST_UNWRAP_PROD",
                "crates/api/src/auth.rs",
                19,
                Severity::Error,
            ),
            mk("CORE_TODO", "crates/api/src/auth.rs", 64, Severity::Warning),
            mk(
                "RUST_UNWRAP_PROD",
                "crates/api/src/handler.rs",
                42,
                Severity::Error,
            ),
            mk(
                "RUST_FILE_TOO_LONG",
                "crates/worker/src/exec.rs",
                512,
                Severity::Warning,
            ),
            mk(
                "SEC_SHELL_INJECTION",
                "crates/api/src/lib.rs",
                10,
                Severity::Error,
            ),
        ];

        let plan = build_concurrency_plan_json(&findings);
        assert_eq!(plan["max_safe_parallelism"], 2);
        let waves = plan["waves"].as_array();
        assert_eq!(waves.map(Vec::len), Some(2));
        if let Some(w) = waves {
            assert_eq!(w[0]["mode"], "serial");
            assert_eq!(w[0]["shards"].as_array().map(Vec::len), Some(2));
            assert_eq!(w[0]["shards"][0]["priority"], "P0");
            assert_eq!(w[1]["mode"], "parallel");
            assert_eq!(w[1]["max_parallel"], 2);
            assert_eq!(w[1]["shards"].as_array().map(Vec::len), Some(2));
        }

        let hazards = plan["hazards"].as_array();
        assert!(hazards.is_some_and(|h| h.iter().any(|x| x["kind"] == "shared_file_contention")));
        assert!(hazards.is_some_and(|h| h.iter().any(|x| x["kind"] == "manifest_or_root_lock")));
        assert!(
            hazards.is_some_and(|h| h.iter().any(|x| x["kind"] == "structural_refactor_barrier"))
        );
    }

    #[test]
    fn empty_findings_produce_zero_waves() {
        let plan = build_concurrency_plan_json(&[]);
        assert_eq!(plan["max_safe_parallelism"], 0);
        assert_eq!(plan["waves"], json!([]));
    }
}
