//! Parsed CLI command AST shared between `usage-rs` argument parsers and dispatch handlers.

use std::path::PathBuf;

use ai_harness::hooks::{HookMode, HookProvider};
use ai_harness::sync::SyncMode;
use core_contract::types::{Lang, OutputFormat, Phase, StrictMode};
use core_receipt::organize::{FindingFilter, GroupBy};
use core_receipt::render_opts::{RenderOptions, Verbosity};
use core_runner::pack::FailFastMode;
use core_runner::runner::{ApplyMode, ScanScope};
use core_runner::selftest::SelftestKeepMode;
use usage_rs::complete::Shell;

use super::args_mcp::{CliOutput, McpAction, TaintPolicy};

/// Whether `deslop ai crate-context` prints only or writes `.deslop/crate-context.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CrateContextMode {
    PrintOnly,
    WriteFile,
}

/// Parsed command ready for execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// Print top-level or subcommand help.
    Help(Option<String>),
    /// Print binary version.
    Version,
    /// Check local tools and configuration conflicts (`deslop doctor`).
    Doctor { root: PathBuf, output: CliOutput },
    /// Preview or create starter guardrails (`deslop init`).
    Init {
        root: PathBuf,
        apply: ApplyMode,
        output: CliOutput,
    },
    /// Run sub-second static D0 checks (`deslop check`).
    Check {
        root: PathBuf,
        scope: ScanScope,
        strict: StrictMode,
        lang: Option<Lang>,
        format: OutputFormat,
        out_file: Option<PathBuf>,
        filter: Box<FindingFilter>,
        render: RenderOptions,
    },
    /// Unified single-shot repo health snapshot (`deslop status`).
    Status {
        root: PathBuf,
        format: OutputFormat,
        verbosity: Verbosity,
    },
    /// Prioritized concurrency wave & batch-edit remediation plan (`deslop plan`).
    Plan {
        root: PathBuf,
        scope: ScanScope,
        lang: Option<Lang>,
        group_by: GroupBy,
        format: OutputFormat,
        verbosity: Verbosity,
    },
    /// List deterministic rules (`deslop rules list`).
    RulesList {
        lang: Option<Lang>,
        query: Option<String>,
        format: OutputFormat,
    },
    /// Show full specification for one rule (`deslop rules show <RULE_ID>`).
    RulesShow { rule_id: String, output: CliOutput },
    /// List project waivers (`deslop waivers list`).
    WaiversList { root: PathBuf, output: CliOutput },
    /// Validate zero expired waivers (`deslop waivers check`).
    WaiversCheck { root: PathBuf, output: CliOutput },
    /// Run staged verification (`D0` + `D1`) and emit a receipt (`deslop gate`).
    Gate {
        root: PathBuf,
        phase: Phase,
        strict: StrictMode,
        taint: TaintPolicy,
        fail_fast: FailFastMode,
        lang: Option<Lang>,
        skip: Vec<String>,
        only: Vec<String>,
        timeout_secs: Option<u64>,
        with: Vec<String>,
        receipt: Option<String>,
        output: CliOutput,
    },
    /// Read a receipt or diff base vs. head receipts for regressions (`deslop inspect`).
    Inspect {
        root: PathBuf,
        receipt: PathBuf,
        diff: Option<(PathBuf, PathBuf)>,
        output: CliOutput,
    },
    /// Record an explicit, justified rule waiver (`deslop waive`).
    Waive {
        root: PathBuf,
        rule: String,
        reason: String,
        file: Option<String>,
        expires_on: Option<String>,
        output: CliOutput,
    },
    /// Inspect `Cargo.lock` duplicate crate versions and native TLS crates (`deslop deps`).
    Deps { root: PathBuf, output: CliOutput },
    /// Print workspace Dependency Structure Matrix and coupling metrics (`deslop dsm`).
    Dsm { root: PathBuf, output: CliOutput },
    /// Parse `cargo build --timings` HTML and highlight slow duplicate crates (`deslop timings`).
    Timings {
        root: PathBuf,
        file: Option<PathBuf>,
        output: CliOutput,
    },
    /// Generate or drift-check Antigravity/Claude/Codex/Cursor plugin files (`deslop ai sync`).
    AiSync {
        out: PathBuf,
        mode: SyncMode,
        output: CliOutput,
    },
    /// Build a blinded copy-clarity review packet across help, rules, and skills (`deslop ai review-copy`).
    AiReviewCopy { output: CliOutput },
    /// Generate offline crate-context guidance from Cargo.toml and Cargo.lock (`deslop ai crate-context`).
    AiCrateContext {
        root: PathBuf,
        crate_name: Option<String>,
        mode: CrateContextMode,
        output: CliOutput,
    },
    /// Install or preview verification hooks for Claude Code, Codex, Cursor, Antigravity, or Git (`deslop ai hooks`).
    AiHooks {
        root: PathBuf,
        provider: HookProvider,
        mode: HookMode,
        output: CliOutput,
    },
    /// Run live planted-defect verification across static rules and receipt diffs (`deslop selftest`).
    Selftest {
        keep: SelftestKeepMode,
        output: CliOutput,
    },
    /// Run or configure the stdio JSON-RPC 2.0 MCP server (`deslop mcp`).
    Mcp(McpAction),
    /// Generate shell completion scripts via `usage-rs` (`deslop completions <shell>`).
    Completions { shell: Shell },
    /// Print the portable Usage KDL CLI specification (`deslop spec`).
    Spec,
}
