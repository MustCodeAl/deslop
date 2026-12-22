//! Typed contracts shared across all `deslop` layers.

mod enums;

use std::collections::BTreeMap;

pub use enums::{
    DefaultFeaturesMode, FileScope, Lang, Layer, OutputFormat, Phase, RustFeatureSelection,
    Severity, Status, StrictMode,
};
use serde::{Deserialize, Serialize};

/// Static specification of a registered rule with mandatory self-explanatory copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleSpec {
    /// Globally unique uppercase rule code, e.g. `RUST_PROD_UNWRAP`.
    pub id: &'static str,
    /// Target language pack owning this rule.
    pub lang: Lang,
    /// Verification layer.
    pub layer: Layer,
    /// Default finding severity.
    pub default_severity: Severity,
    /// Plain-language description of what this rule detects.
    pub summary: &'static str,
    /// Plain-language explanation of the real harm or bug this causes.
    pub why: &'static str,
    /// Concrete, actionable fix instruction.
    pub fix: &'static str,
}

/// Planted broken + clean fixture pair proving one rule fires on bad code and stays silent on clean code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleProbe {
    /// Rule ID that must fire on `bad_files` and stay silent on `good_files`.
    pub rule_id: &'static str,
    /// Repo-relative `(path, contents)` files written for the broken variant (include manifests/config such as `deslop.toml` when needed).
    pub bad_files: &'static [(&'static str, &'static str)],
    /// Repo-relative `(path, contents)` files written for the clean variant.
    pub good_files: &'static [(&'static str, &'static str)],
}

/// Concrete issue emitted during static or structural inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Rule identifier from `RuleSpec`.
    pub rule_id: String,
    /// Language pack that emitted the finding.
    pub lang: Lang,
    /// Verification layer.
    pub layer: Layer,
    /// Effective severity.
    pub severity: Severity,
    /// Workspace-relative POSIX path, or `.` for workspace-level issues.
    pub file: String,
    /// 1-based line number (`1` for file-level checks).
    pub line: usize,
    /// Plain-language statement of what failed on this line/file.
    pub what: String,
    /// Plain-language statement of why it matters.
    pub why: String,
    /// Concrete fix instruction.
    pub fix: String,
    /// Sanitized single-line source excerpt.
    pub snippet: String,
}

/// Recorded project-level waiver stored in `.deslop/waivers.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiver {
    /// Exact rule identifier being waived.
    pub rule: String,
    /// Substantive technical justification.
    pub reason: String,
    /// Optional workspace-relative file path limiting waiver scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// UTC ISO-8601 timestamp when recorded.
    pub added_at: String,
    /// Optional `YYYY-MM-DD` expiration date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_on: Option<String>,
}

/// Aggregate test counts captured during a build gate test step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TestCounts {
    /// Total tests executed and passed across unit, integration, and doc suites.
    pub passed: usize,
    /// Total tests marked `#[ignore]` or skipped.
    pub ignored: usize,
}

/// Result of a single verification step inside `deslop gate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepResult {
    /// Step name (e.g. `static_audit`, `rust_fmt`, `rust_clippy`).
    pub name: String,
    /// Verification layer.
    pub layer: Layer,
    /// Pass, Fail, or Degraded.
    pub status: Status,
    /// Execution duration in milliseconds.
    pub duration_ms: u64,
    /// Self-explanatory summary for operators.
    pub summary: String,
    /// Optional truncated details or remediation commands.
    pub details: Vec<String>,
    /// Optional executed/ignored test counts parsed from test runner output.
    pub test_counts: Option<TestCounts>,
}

/// Aggregate counters from `deslop check`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuditSummary {
    /// Total source and manifest files inspected.
    pub files_scanned: usize,
    /// Active error count after waivers.
    pub errors: usize,
    /// Active warning count after waivers.
    pub warnings: usize,
    /// Findings suppressed by valid inline or project waivers.
    pub waived_count: usize,
    /// Project waivers that matched zero active findings or missing files.
    pub stale_waivers: usize,
    /// Health score from 0 to 100.
    pub score: u32,
    /// Wall-clock scan duration in milliseconds.
    pub duration_ms: u64,
}

/// Codebase assumptions recorded into a verification receipt so reviewers spot hidden escape hatches.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeAssumptions {
    /// Active waivers suppressing findings.
    pub waived_count: usize,
    /// Project waivers whose `expires_on` date has passed.
    pub expired_waivers: usize,
    /// `#[allow(...)]` or lint disable annotations found in production code.
    pub allow_attributes: usize,
    /// `unsafe` blocks or items in production code.
    pub unsafe_blocks: usize,
    /// `extern "..."` FFI boundaries in production code.
    pub ffi_externs: usize,
    /// Inline assembly invocations in production code.
    pub inline_asm: usize,
    /// Static production capability surface counts (`exec`, `network`, `ffi_cgo`, `dynamic_eval`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capabilities: BTreeMap<String, usize>,
    /// Human-readable descriptions of active project waivers.
    pub project_waivers: Vec<String>,
}

fn default_schema_version() -> u32 {
    1
}

/// Tamper-evident record of a `deslop gate` run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReceipt {
    /// Receipt format version (`1`).
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// UTC ISO-8601 timestamp when generated.
    pub generated_at: String,
    /// Git commit SHA at `HEAD`, if inside a git repository.
    #[serde(default)]
    pub git_head: Option<String>,
    /// True if tracked or untracked changes existed when the gate ran.
    #[serde(default)]
    pub git_dirty: bool,
    /// Versions of compilers/tools invoked.
    #[serde(default)]
    pub toolchain_versions: BTreeMap<String, String>,
    /// FNV-1a-64 hashes of lockfiles (`Cargo.lock`, `go.sum`, etc.).
    #[serde(default)]
    pub lockfile_hashes: BTreeMap<String, String>,
    /// Overall gate status.
    pub status: Status,
    /// True if verification was weakened (skipped steps, missing tools, waivers, dirty tree, unverified unsafe).
    pub tainted: bool,
    /// Plain-language reasons explaining why `tainted` is true.
    #[serde(default)]
    pub taint_reasons: Vec<String>,
    /// Steps that passed cleanly.
    #[serde(default)]
    pub verified_steps: Vec<String>,
    /// Steps that exited non-zero or timed out during the gate run.
    #[serde(default)]
    pub failed_steps: Vec<String>,
    /// Steps degraded due to missing optional external tools.
    #[serde(default)]
    pub degraded_steps: Vec<String>,
    /// Steps explicitly skipped via `--skip`.
    #[serde(default)]
    pub skipped_steps: Vec<String>,
    /// Recorded waivers and safety escape hatches.
    pub assumptions: CodeAssumptions,
    /// Static audit metrics from the run.
    pub audit: AuditSummary,
    /// Aggregated executed and ignored test counts from test steps.
    #[serde(default)]
    pub tests: TestCounts,
}

/// Validated project-specific static rule defined in `deslop.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomRule {
    /// Uppercase rule identifier (for example `PROJ_NO_RAW_SQL`).
    pub id: String,
    /// Optional language filter (`None` matches any scanned file language).
    pub lang: Option<Lang>,
    /// Finding severity (`Warning` by default).
    pub severity: Severity,
    /// Exact forbidden substrings matched on non-comment production lines (from `forbid` and/or `forbid_any`).
    pub forbid_patterns: Vec<String>,
    /// Optional relative path glob restricting which files this rule checks.
    pub glob: Option<String>,
    /// Relative path globs excluding files from this rule (from `exclude_glob` and/or `exclude_globs`).
    pub exclude_globs: Vec<String>,
    /// Self-explanatory summary (`>= 16` chars).
    pub summary: String,
    /// Self-explanatory rationale (`>= 16` chars).
    pub why: String,
    /// Concrete remediation hint (`>= 16` chars).
    pub fix: String,
}

/// Repository-level `deslop.toml` settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoConfig {
    /// Explicitly enabled language packs (empty means auto-detect).
    pub languages: Vec<Lang>,
    /// Maximum allowed lines for production source files.
    pub max_prod_file_lines: usize,
    /// Optional per-language overrides for `max_prod_file_lines` (e.g. `go = 450`).
    pub max_prod_file_lines_by_lang: BTreeMap<Lang, usize>,
    /// Expected strictly lower-triangular crate prefix order (e.g. `["core", "pack", "ai", "mcp", "cli"]`).
    pub layer_order: Vec<String>,
    /// Optional explicit crate order enforcing a strictly lower-triangular DSM within and across layers.
    pub crate_order: Vec<String>,
    /// Relative directory names skipped during scanning.
    pub exclude_dirs: Vec<String>,
    /// Explicitly disabled rule IDs.
    pub disabled_rules: Vec<String>,
    /// Protocol struct names requiring exhaustive destructuring in wire checks.
    pub wire_dto_types: Vec<String>,
    /// Relative directories permitted to issue raw backend transport calls.
    pub wire_client_dirs: Vec<String>,
    /// Mutually exclusive Cargo feature selection passed to `cargo clippy` / `test` / `doc`.
    pub rust_feature_selection: RustFeatureSelection,
    /// Optional deep Rust verification tools enabled in `deslop gate`/`pre-pr` (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`).
    pub rust_deep_checks: Vec<String>,
    /// Optional minimum line-coverage percentage (`1..=100`) enforced via `cargo llvm-cov --fail-under-lines`.
    pub rust_min_coverage_lines: Option<u8>,
    /// Optional strictly lower-triangular TypeScript directory layer order (e.g. `["domain", "app", "ui"]`).
    pub ts_layer_order: Vec<String>,
    /// Optional TypeScript/TLA+ spec paths checked by `tla-ts` on `pre-pr` (in addition to auto-discovered `*.tla.ts` and `*.tla`+`.cfg`).
    pub ts_tla_specs: Vec<String>,
    /// Optional project-specific declarative rules from `[[custom_rules]]`.
    pub custom_rules: Vec<CustomRule>,
}

impl RepoConfig {
    /// Returns the effective production file line limit for `lang`.
    #[must_use]
    pub fn max_lines_for(&self, lang: Lang) -> usize {
        self.max_prod_file_lines_by_lang
            .get(&lang)
            .copied()
            .unwrap_or(self.max_prod_file_lines)
    }
}

impl Default for RepoConfig {
    fn default() -> Self {
        Self {
            languages: Vec::new(),
            max_prod_file_lines: 800,
            max_prod_file_lines_by_lang: BTreeMap::new(),
            layer_order: Vec::new(),
            crate_order: Vec::new(),
            exclude_dirs: Vec::new(),
            disabled_rules: Vec::new(),
            wire_dto_types: Vec::new(),
            wire_client_dirs: Vec::new(),
            rust_feature_selection: RustFeatureSelection::Default,
            rust_deep_checks: Vec::new(),
            rust_min_coverage_lines: None,
            ts_layer_order: Vec::new(),
            ts_tla_specs: Vec::new(),
            custom_rules: Vec::new(),
        }
    }
}
