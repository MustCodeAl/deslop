//! Lifecycle shortcut commands (`pre-commit`, `post-build`, `pre-pr`, `status`, `plan`, `rules`, `waivers`).

use std::path::PathBuf;

use core_contract::types::{Lang, OutputFormat, Phase, StrictMode};
use core_receipt::organize::GroupBy;
use core_receipt::render_opts::Verbosity;
use core_runner::pack::FailFastMode;
use core_runner::runner::ScanScope;
use usage_rs::{Args, Subcommands};

use super::args_mcp::{CliOutput, TaintPolicy};
use super::args_types::Command;

/// Shared quiet/verbose output-detail flags (keeps structs <= 3 bools).
#[derive(Debug, Args)]
pub(crate) struct VerbosityFlags {
    /// Short/quiet 1-line output.
    #[usage(short = 'q', long, alias = "short")]
    pub(crate) quiet: bool,
    /// Verbose diagnostic output.
    #[usage(short = 'v', long)]
    pub(crate) verbose: bool,
}

impl VerbosityFlags {
    pub(crate) fn into_verbosity(self) -> Result<Verbosity, String> {
        if self.quiet && self.verbose {
            return Err("Cannot pass both `--quiet` (`-q`) and `--verbose` (`-v`).".to_string());
        }
        Ok(if self.quiet {
            Verbosity::Quiet
        } else if self.verbose {
            Verbosity::Verbose
        } else {
            Verbosity::Normal
        })
    }
}

/// Shared output flag for lifecycle gates (keeps `LifecycleGateArgs` <= 3 bools).
#[derive(Debug, Args)]
pub(crate) struct LifecycleJsonFlag {
    /// Emit structured JSON receipt.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop pre-commit`.
#[derive(Debug, Args)]
#[usage(
    effect = "read",
    example(
        "deslop pre-commit --changed --strict",
        help = "Fast D0 static check before committing"
    )
)]
pub(crate) struct PreCommitArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Scan only uncommitted/untracked files (default: true when omitted? pass `--changed` to scope).
    #[usage(long)]
    pub(crate) changed: bool,
    /// Fail on warnings as well as errors.
    #[usage(long)]
    pub(crate) strict: bool,
    /// Language filter (`rust`, `go`, `typescript`, `ts`, `wire`).
    #[usage(long, choices("rust", "go", "typescript", "ts", "wire"))]
    pub(crate) lang: Option<String>,
    /// Output format (`human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`).
    #[usage(long)]
    pub(crate) format: Option<String>,
    /// Shorthand for `--format json`.
    #[usage(long)]
    pub(crate) json: bool,
    /// Verbosity flags (`-q`/`--quiet`, `-v`/`--verbose`).
    #[usage(flatten)]
    pub(crate) detail: VerbosityFlags,
}

/// Arguments for `deslop post-build` and `deslop pre-pr`.
#[derive(Debug, Args)]
#[usage(effect = "read")]
pub(crate) struct LifecycleGateArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Treat warnings or degraded optional steps as failure.
    #[usage(long)]
    pub(crate) strict: bool,
    /// Fail if the resulting receipt is TAINTED.
    #[usage(long)]
    pub(crate) fail_on_taint: bool,
    /// Stop at the first failing verification step.
    #[usage(long)]
    pub(crate) fail_fast: bool,
    /// Language filter (`rust`, `go`, `typescript`, `ts`, `wire`).
    #[usage(long, choices("rust", "go", "typescript", "ts", "wire"))]
    pub(crate) lang: Option<String>,
    /// Comma-separated step names to skip (marks receipt TAINTED).
    #[usage(long, delimiter = ',')]
    pub(crate) skip: Vec<String>,
    /// Comma-separated deep Rust tools to include (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
    #[usage(long, delimiter = ',')]
    pub(crate) with: Vec<String>,
    /// Receipt output path (defaults to `.deslop/receipt.json` on `pre-pr`).
    #[usage(long, value_hint = ValueHint::FilePath)]
    pub(crate) receipt: Option<String>,
    /// Output encoding flag (`--json`).
    #[usage(flatten)]
    pub(crate) out: LifecycleJsonFlag,
}

/// Arguments for `deslop status`.
#[derive(Debug, Args)]
#[usage(
    effect = "read",
    example(
        "deslop status --json",
        help = "Unified doctor + check + receipt + waivers + sync snapshot"
    )
)]
pub(crate) struct StatusArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit structured JSON status snapshot.
    #[usage(long)]
    pub(crate) json: bool,
    /// Emit GitHub-flavored Markdown status summary.
    #[usage(long)]
    pub(crate) md: bool,
    /// Verbosity flags (`-q`/`--quiet`, `-v`/`--verbose`).
    #[usage(flatten)]
    pub(crate) detail: VerbosityFlags,
}

/// Arguments for `deslop plan`.
#[derive(Debug, Args)]
#[usage(
    effect = "read",
    example(
        "deslop plan --json",
        help = "Emit prioritized concurrency waves and batch-edit schedule"
    )
)]
pub(crate) struct PlanArgs {
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Plan only for changed/untracked files.
    #[usage(long)]
    pub(crate) changed: bool,
    /// Language filter (`rust`, `go`, `typescript`, `ts`, `wire`).
    #[usage(long, choices("rust", "go", "typescript", "ts", "wire"))]
    pub(crate) lang: Option<String>,
    /// Grouping dimension for organized buckets (`file`, `workspace`, `type`, `tool`, `certainty`, etc.).
    #[usage(long)]
    pub(crate) group_by: Option<String>,
    /// Emit structured JSON plan (`concurrency_plan`, `batch_hints`, `facets`, `organized`).
    #[usage(long)]
    pub(crate) json: bool,
    /// Emit Markdown plan.
    #[usage(long)]
    pub(crate) md: bool,
    /// Verbosity flags (`-q`/`--quiet`, `-v`/`--verbose`).
    #[usage(flatten)]
    pub(crate) detail: VerbosityFlags,
}

/// Arguments for `deslop rules`.
#[derive(Debug, Args)]
#[usage(effect = "read")]
pub(crate) struct RulesArgs {
    /// Subcommand (`list` or `show`). Defaults to `list` when omitted.
    #[usage(subcommand)]
    pub(crate) action: Option<RulesSubcommand>,
    /// Language filter when listing rules directly (`deslop rules --lang rust`).
    #[usage(long, choices("rust", "go", "typescript", "ts", "wire", "agnostic"))]
    pub(crate) lang: Option<String>,
    /// Case-insensitive keyword filter.
    #[usage(long)]
    pub(crate) query: Option<String>,
    /// Emit JSON catalog.
    #[usage(long)]
    pub(crate) json: bool,
    /// Emit Markdown table.
    #[usage(long)]
    pub(crate) md: bool,
}

/// Subcommands under `deslop rules`.
#[derive(Debug, Subcommands)]
pub(crate) enum RulesSubcommand {
    /// List deterministic rules (filterable by `--lang` and `--query`).
    List(RulesListArgs),
    /// Show complete details, rationale, and fix for one rule ID.
    Show(RulesShowArgs),
}

/// Arguments for `deslop rules list`.
#[derive(Debug, Args)]
pub(crate) struct RulesListArgs {
    #[usage(long, choices("rust", "go", "typescript", "ts", "wire", "agnostic"))]
    pub(crate) lang: Option<String>,
    #[usage(long)]
    pub(crate) query: Option<String>,
    #[usage(long)]
    pub(crate) json: bool,
    #[usage(long)]
    pub(crate) md: bool,
}

/// Arguments for `deslop rules show <RULE_ID>`.
#[derive(Debug, Args)]
pub(crate) struct RulesShowArgs {
    /// Exact rule ID (case-insensitive).
    pub(crate) rule_id: String,
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop waivers`.
#[derive(Debug, Args)]
#[usage(effect = "read")]
pub(crate) struct WaiversArgs {
    /// Subcommand (`list` or `check`). Defaults to `list` when omitted.
    #[usage(subcommand)]
    pub(crate) action: Option<WaiversSubcommand>,
    /// Target repository directory (default: `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit structured JSON.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Subcommands under `deslop waivers`.
#[derive(Debug, Subcommands)]
pub(crate) enum WaiversSubcommand {
    /// List active, expired, and stale waivers from `.deslop/waivers.json`.
    List(WaiversLeafArgs),
    /// Verify zero expired or stale waivers (exits 2 if any exist).
    Check(WaiversLeafArgs),
}

/// Shared leaf arguments for `deslop waivers list|check`.
#[derive(Debug, Args)]
pub(crate) struct WaiversLeafArgs {
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    #[usage(long)]
    pub(crate) json: bool,
}

pub(crate) fn convert_pre_commit(a: PreCommitArgs) -> Result<Command, String> {
    let verbosity = a.detail.into_verbosity()?;
    let lang = parse_opt_lang(a.lang)?;
    let format = if let Some(raw) = a.format {
        core_receipt::render_opts::parse_output_format(&raw).ok_or_else(|| {
            format!("Unknown format '{raw}'. Supported: human, json, jsonl, md, tsv, compact, sarif, github.")
        })?
    } else if a.json {
        OutputFormat::Json
    } else {
        OutputFormat::Human
    };
    Ok(Command::Check {
        root: a.cwd,
        scope: if a.changed {
            ScanScope::ChangedOnly
        } else {
            ScanScope::FullRepo
        },
        strict: if a.strict {
            StrictMode::Strict
        } else {
            StrictMode::Standard
        },
        lang,
        format,
        out_file: None,
        filter: Box::default(),
        render: core_receipt::render_opts::RenderOptions {
            verbosity,
            ..core_receipt::render_opts::RenderOptions::default()
        },
    })
}

pub(crate) fn convert_lifecycle_gate(
    a: LifecycleGateArgs,
    phase: Phase,
) -> Result<Command, String> {
    let lang = parse_opt_lang(a.lang)?;
    let receipt = a.receipt.or_else(|| {
        if phase == Phase::PrePr {
            Some(".deslop/receipt.json".to_string())
        } else {
            None
        }
    });
    Ok(Command::Gate {
        root: a.cwd,
        phase,
        strict: if a.strict {
            StrictMode::Strict
        } else {
            StrictMode::Standard
        },
        taint: if a.fail_on_taint {
            TaintPolicy::Reject
        } else {
            TaintPolicy::Allow
        },
        fail_fast: if a.fail_fast {
            FailFastMode::StopOnFailure
        } else {
            FailFastMode::RunAll
        },
        lang,
        skip: a.skip,
        only: Vec::new(),
        timeout_secs: None,
        with: a.with,
        receipt,
        output: if a.out.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    })
}

pub(crate) fn convert_status(a: StatusArgs) -> Result<Command, String> {
    let verbosity = a.detail.into_verbosity()?;
    let format = if a.json {
        OutputFormat::Json
    } else if a.md {
        OutputFormat::Markdown
    } else {
        OutputFormat::Human
    };
    Ok(Command::Status {
        root: a.cwd,
        format,
        verbosity,
    })
}

pub(crate) fn convert_plan(a: PlanArgs) -> Result<Command, String> {
    let verbosity = a.detail.into_verbosity()?;
    let lang = parse_opt_lang(a.lang)?;
    let group_by = match a.group_by {
        Some(raw) => GroupBy::parse(&raw).ok_or_else(|| {
            format!("Unknown `--group-by` value '{raw}'. Supported: type, file, directory, workspace, tool, severity, language, complexity, stage, certainty, false-positive, priority, rule.")
        })?,
        None => GroupBy::File,
    };
    let format = if a.json {
        OutputFormat::Json
    } else if a.md {
        OutputFormat::Markdown
    } else {
        OutputFormat::Human
    };
    Ok(Command::Plan {
        root: a.cwd,
        scope: if a.changed {
            ScanScope::ChangedOnly
        } else {
            ScanScope::FullRepo
        },
        lang,
        group_by,
        format,
        verbosity,
    })
}

pub(crate) fn convert_rules(a: RulesArgs) -> Result<Command, String> {
    match a.action {
        Some(RulesSubcommand::Show(s)) => Ok(Command::RulesShow {
            rule_id: s.rule_id,
            output: if s.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        Some(RulesSubcommand::List(l)) => Ok(Command::RulesList {
            lang: parse_opt_lang(l.lang)?,
            query: l.query,
            format: if l.json {
                OutputFormat::Json
            } else if l.md {
                OutputFormat::Markdown
            } else {
                OutputFormat::Human
            },
        }),
        None => Ok(Command::RulesList {
            lang: parse_opt_lang(a.lang)?,
            query: a.query,
            format: if a.json {
                OutputFormat::Json
            } else if a.md {
                OutputFormat::Markdown
            } else {
                OutputFormat::Human
            },
        }),
    }
}

pub(crate) fn convert_waivers(a: WaiversArgs) -> Command {
    match a.action {
        Some(WaiversSubcommand::Check(c)) => Command::WaiversCheck {
            root: c.cwd,
            output: if c.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        Some(WaiversSubcommand::List(l)) => Command::WaiversList {
            root: l.cwd,
            output: if l.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
        None => Command::WaiversList {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        },
    }
}

fn parse_opt_lang(raw: Option<String>) -> Result<Option<Lang>, String> {
    match raw {
        Some(r) => Lang::parse(&r).map(Some).ok_or_else(|| {
            format!("Unknown language '{r}' for `--lang`. Supported: rust, go, typescript, ts, wire, agnostic.")
        }),
        None => Ok(None),
    }
}
