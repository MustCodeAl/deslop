//! Flagship Rust verification pack: 47 fast D0 static rules (including BeautifulRust checks), lockfile/timing analysis, D1 build gate, doctor, and init.

mod ast;
pub mod build_gate;
pub mod crate_context;
mod crate_context_meta;
mod crate_guides;
pub mod deps;
mod doctor_cache;
pub mod doctor_init;
pub mod local_api;
pub mod rules_catalog;
pub mod scan;
pub mod strip;
pub mod timings;

pub use scan::{manifest as scan_manifest, source as scan_source};

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use core_contract::hash::fnv1a_64_hex;
use core_contract::types::{Lang, RuleProbe, RuleSpec, StepResult};
use core_io::probe_tool;
use core_runner::pack::{
    DoctorCheck, GateContext, InitAction, LanguagePack, PackScan, ScanContext,
};
use core_scanner::workspace_roots::WorkspaceRoots;

/// Rust verification pack.
#[derive(Debug, Clone, Copy, Default)]
pub struct RustPack;

impl LanguagePack for RustPack {
    fn lang(&self) -> Lang {
        Lang::Rust
    }

    fn rules(&self) -> &'static [RuleSpec] {
        rules_catalog::RUST_RULES
    }

    fn rule_probes(&self) -> &'static [RuleProbe] {
        rules_catalog::RUST_PROBES
    }

    fn detect(&self, root: &Path) -> bool {
        root.join("Cargo.toml").is_file()
            || !WorkspaceRoots::discover_on_disk(root)
                .rust_roots()
                .is_empty()
    }

    fn scan_static(&self, ctx: &ScanContext<'_>) -> PackScan {
        let mut scan = scan::source::scan_rust_sources(ctx.root, ctx.files);
        scan.findings
            .extend(scan::manifest::scan_cargo_manifests(ctx.root, ctx.files));
        scan
    }

    fn collect_provenance(
        &self,
        root: &Path,
    ) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        let mut tools = BTreeMap::new();
        if let Some(rustc) = probe_tool("rustc", "--version", root) {
            tools.insert("rustc".to_string(), rustc);
        }
        if let Some(cargo) = probe_tool("cargo", "--version", root) {
            tools.insert("cargo".to_string(), cargo);
        }
        if let Some(deslopfy) = probe_tool("cargo-deslopfy", "--version", root) {
            tools.insert("cargo-deslopfy".to_string(), deslopfy);
        }
        if let Some(mbx) = probe_tool("mbx", "--version", root) {
            tools.insert("mbx".to_string(), mbx);
        }
        for extra in [
            "cargo-audit",
            "cargo-geiger",
            "cargo-llvm-cov",
            "cargo-careful",
            "cargo-mutants",
            "cargo-anneal",
            "cargo-hakari",
            "cargo-vet",
        ] {
            if let Some(ver) = probe_tool(extra, "--version", root) {
                tools.insert(extra.to_string(), ver);
            }
        }
        let mut locks = BTreeMap::new();
        for sub in WorkspaceRoots::discover_on_disk(root).rust_roots() {
            let lock_path = if sub.is_empty() {
                root.join("Cargo.lock")
            } else {
                root.join(sub).join("Cargo.lock")
            };
            if let Ok(bytes) = fs::read(&lock_path) {
                let key = if sub.is_empty() {
                    "Cargo.lock".to_string()
                } else {
                    format!("{sub}/Cargo.lock")
                };
                locks.insert(key, fnv1a_64_hex(&bytes));
            }
        }
        (tools, locks)
    }

    fn run_build_steps(&self, ctx: &GateContext<'_>) -> Vec<StepResult> {
        build_gate::run_rust_build_steps(ctx)
    }

    fn doctor_probes(&self, root: &Path) -> Vec<DoctorCheck> {
        doctor_init::probe_rust_environment(root)
    }

    fn init_actions(&self, root: &Path) -> Vec<InitAction> {
        doctor_init::plan_rust_init(root)
    }
}
