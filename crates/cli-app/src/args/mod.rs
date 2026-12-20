//! Typed CLI argument parser powered by `usage-rs` with strict unknown-flag rejection.

mod args_check;
mod args_gate;
use args_gate::{GateArgs, convert_gate};
mod args_lifecycle;
mod args_mcp;
mod args_sub;
mod args_types;

pub(crate) use self::args_mcp::{
    McpAction, McpClientFilter, McpDryRun, McpProvider, McpScope, McpTokensaveMode,
};

use std::ffi::OsStr;
use std::path::PathBuf;

use core_contract::types::{Lang, OutputFormat, Phase, StrictMode};
use core_runner::runner::{ApplyMode, ScanScope};
use usage_rs::complete::Shell;
use usage_rs::{Args, Cli, Subcommands};

use self::args_check::{CheckFormatFlags, CheckTriageArgs, convert_check_triage};
use self::args_lifecycle::{
    LifecycleGateArgs, PlanArgs, PreCommitArgs, RulesArgs, StatusArgs, WaiversArgs,
    convert_lifecycle_gate, convert_plan, convert_pre_commit, convert_rules, convert_status,
    convert_waivers,
};
pub(crate) use self::args_mcp::{CliOutput, TaintPolicy};
use self::args_mcp::{McpArgs, convert_mcp_args};
use self::args_sub::{
    AiArgs, CompletionsArgs, InspectArgs, RootOutputArgs, SelftestArgs, TimingsArgs, WaiveArgs,
    convert_ai, convert_completions, convert_inspect, convert_selftest, convert_waive,
};
pub(crate) use self::args_types::{Command, CrateContextMode};

/// Root `deslop` CLI definition compiled by `usage-rs`.
#[derive(Debug, Cli)]
#[usage(
    bin = "deslop",
    version = env!("CARGO_PKG_VERSION"),
    about = "Layered code-slop, security, and verification-honesty harness",
    unknown_flags = "error",
    args_override_self = false,
    completion
)]
pub(crate) struct DeslopCli {
    /// Subcommand to execute.
    #[usage(subcommand)]
    pub(crate) command: Option<CliCommand>,
}

/// Top-level `deslop` subcommands.
#[derive(Debug, Subcommands)]
pub(crate) enum CliCommand {
    /// Diagnose local toolchains, `deslopfy`, `mbx`/`mise`, `tokensave`, and build-cache conflicts.
    Doctor(RootOutputArgs),
    /// Preview or create starter guardrails, `mise.mbx.toml`, and hooks.
    Init(InitArgs),
    /// Run sub-second static D0 checks without compiling or invoking AI.
    Check(Box<CheckArgs>),
    /// Lifecycle shortcut: fast D0 pre-commit verification.
    #[usage(name = "pre-commit")]
    PreCommit(PreCommitArgs),
    /// Lifecycle shortcut: D0 + D1 post-build verification gate.
    #[usage(name = "post-build")]
    PostBuild(LifecycleGateArgs),
    /// Lifecycle shortcut: full pre-PR gate with receipt generation.
    #[usage(name = "pre-pr")]
    PrePr(LifecycleGateArgs),
    /// Unified repo health snapshot (doctor, static score, receipt, waivers, AI sync).
    Status(StatusArgs),
    /// Prioritized concurrency wave & batch-edit schedule for parallel agents.
    Plan(PlanArgs),
    /// Search, list, or inspect deterministic rules (`list`, `show <RULE_ID>`).
    Rules(RulesArgs),
    /// List or validate project waivers (`list`, `check`).
    Waivers(WaiversArgs),
    /// Run staged verification (`D0` + `D1` + `D2`) and record an honest receipt.
    Gate(GateArgs),
    /// Read a receipt or diff base vs. head receipts to block silent regressions.
    Inspect(InspectArgs),
    /// Record an explicit, justified rule waiver in `.deslop/waivers.json`.
    Waive(WaiveArgs),
    /// Inspect `Cargo.lock` duplicate versions, git sources, native TLS, and workspace features.
    Deps(RootOutputArgs),
    /// Render workspace Dependency Structure Matrix (DSM) and verify crate layering.
    Dsm(RootOutputArgs),
    /// Parse `cargo build --timings` HTML and highlight slow duplicate crates.
    Timings(TimingsArgs),
    /// Sync multi-agent harnesses, inspect offline crate APIs, or build copy-review packets.
    Ai(AiArgs),
    /// Plant broken and clean fixtures to prove rules and receipt diffs catch real defects.
    Selftest(SelftestArgs),
    /// Run the stdio MCP server or print/check/install client registrations.
    Mcp(McpArgs),
    /// Generate shell completion scripts via `usage-rs`.
    Completions(CompletionsArgs),
    /// Emit the portable Usage KDL specification for `deslop`.
    Spec,
}

/// Arguments for `deslop init`.
#[derive(Debug, Args)]
#[usage(
    effect = "write",
    example(
        "deslop init --apply",
        help = "Write starter guardrails and hooks atomically"
    )
)]
pub(crate) struct InitArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Write missing config files and hook scripts atomically.
    #[usage(long)]
    pub(crate) apply: bool,
    /// Preview planned changes without modifying disk (default).
    #[usage(long)]
    pub(crate) dry_run: bool,
    /// Emit JSON action plan.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop check`.
#[derive(Debug, Args)]
#[usage(
    effect = "read",
    exit_code(0, "all static checks passed"),
    exit_code(2, "static errors or strict warnings detected"),
    example(
        "deslop check --changed --strict",
        help = "Verify only changed files strictly"
    )
)]
pub(crate) struct CheckArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Scan only files changed/untracked in git (plus manifests).
    #[usage(long)]
    pub(crate) changed: bool,
    /// Treat warnings (not only errors) as a failing exit code (2).
    #[usage(long)]
    pub(crate) strict: bool,
    /// Filter to a specific pack: `rust`, `go`, `typescript` (`ts`), or `wire`.
    #[usage(long, choices("rust", "go", "typescript", "ts", "wire"))]
    pub(crate) lang: Option<String>,
    /// Output format: `human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, or `github`.
    #[usage(
        long,
        choices(
            "human", "json", "jsonl", "ndjson", "md", "markdown", "tsv", "compact", "sarif",
            "github"
        )
    )]
    pub(crate) format: Option<String>,
    /// Shorthand output format flags (`--json`, `--sarif`, `--github`).
    #[usage(flatten)]
    pub(crate) format_flags: CheckFormatFlags,
    /// Grouping, filtering, verbosity, and output-shaping flags.
    #[usage(flatten)]
    pub(crate) triage: CheckTriageArgs,
}

/// Emits the portable Usage KDL CLI specification generated by `usage-rs`.
#[must_use]
pub(crate) fn usage_spec_kdl() -> String {
    DeslopCli::to_kdl()
}

/// Generates a shell completion script for `shell` via `usage-rs`.
#[must_use]
pub(crate) fn completion_script(shell: Shell) -> String {
    DeslopCli::completion_script(shell)
}

/// Parses raw CLI arguments (excluding `argv[0]`) into `Command` via `usage-rs`.
///
/// # Errors
/// Rejects missing arguments or unknown flags with clear instructions pointing to `--help`.
pub(crate) fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Help(None));
    };
    if matches!(first, "-h" | "--help" | "help") {
        let topic = args.get(1).cloned();
        return Ok(Command::Help(topic));
    }

    let normalized = normalize_bare_receipt(args);
    let os_refs: Vec<&OsStr> = normalized.iter().map(|s| OsStr::new(s.as_str())).collect();

    let parsed = match DeslopCli::parse_from(&os_refs) {
        Ok(cli) => cli,
        Err(usage_rs::Error::Help { .. }) => {
            return Ok(Command::Help(Some(first.to_string())));
        }
        Err(usage_rs::Error::Version { .. }) => {
            return Ok(Command::Version);
        }
        Err(err) => {
            return Err(format!(
                "{}\nRun `deslop --help` to see usage.",
                DeslopCli::render_failure(&os_refs, &err)
            ));
        }
    };

    let Some(sub) = parsed.command else {
        return Ok(Command::Help(None));
    };

    convert_command(sub)
}

fn normalize_bare_receipt(args: &[String]) -> Vec<String> {
    if args.first().map(String::as_str) != Some("gate") {
        return args.to_vec();
    }
    let mut out = Vec::with_capacity(args.len() + 1);
    let mut i = 0;
    while i < args.len() {
        out.push(args[i].clone());
        if args[i] == "--receipt" {
            let next_is_missing_or_flag = args.get(i + 1).is_none_or(|next| next.starts_with('-'));
            if next_is_missing_or_flag {
                out.push(".deslop/receipt.json".to_string());
            }
        }
        i += 1;
    }
    out
}

fn convert_command(sub: CliCommand) -> Result<Command, String> {
    match sub {
        CliCommand::Doctor(a) => Ok(Command::Doctor {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Init(a) => Ok(Command::Init {
            root: a.cwd,
            apply: if a.apply && !a.dry_run {
                ApplyMode::Apply
            } else {
                ApplyMode::DryRun
            },
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Check(a) => convert_check(*a),
        CliCommand::PreCommit(a) => convert_pre_commit(a),
        CliCommand::PostBuild(a) => convert_lifecycle_gate(a, Phase::PostBuild),
        CliCommand::PrePr(a) => convert_lifecycle_gate(a, Phase::PrePr),
        CliCommand::Status(a) => convert_status(a),
        CliCommand::Plan(a) => convert_plan(a),
        CliCommand::Rules(a) => convert_rules(a),
        CliCommand::Waivers(a) => Ok(convert_waivers(a)),
        CliCommand::Gate(a) => convert_gate(a),
        CliCommand::Inspect(a) => convert_inspect(a),
        CliCommand::Waive(a) => convert_waive(a),
        CliCommand::Deps(a) => Ok(Command::Deps {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Dsm(a) => Ok(Command::Dsm {
            root: a.cwd,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Timings(a) => Ok(Command::Timings {
            root: a.cwd,
            file: a.file,
            output: if a.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        CliCommand::Ai(a) => convert_ai(a),
        CliCommand::Selftest(a) => Ok(convert_selftest(a)),
        CliCommand::Mcp(a) => convert_mcp_args(a).map(Command::Mcp),
        CliCommand::Completions(a) => convert_completions(a),
        CliCommand::Spec => Ok(Command::Spec),
    }
}

fn convert_check(a: CheckArgs) -> Result<Command, String> {
    let lang = match a.lang {
        Some(raw) => Some(Lang::parse(&raw).ok_or_else(|| {
            format!(
                "Unknown language '{raw}' for `--lang`. Supported: rust, go, typescript, ts, wire."
            )
        })?),
        None => None,
    };
    let format = if let Some(raw) = a.format {
        core_receipt::render_opts::parse_output_format(&raw).ok_or_else(|| {
            format!(
                "Unknown output format '{raw}' for `--format`. Expected: human, json, jsonl, md, tsv, compact, sarif, github."
            )
        })?
    } else if a.format_flags.json {
        OutputFormat::Json
    } else if a.format_flags.agent.jsonl {
        OutputFormat::Jsonl
    } else if a.format_flags.agent.md {
        OutputFormat::Markdown
    } else if a.format_flags.agent.tsv {
        OutputFormat::Tsv
    } else if a.format_flags.out.compact {
        OutputFormat::Compact
    } else if a.format_flags.sarif {
        OutputFormat::Sarif
    } else if a.format_flags.github {
        OutputFormat::Github
    } else if let Some(ext) = a
        .format_flags
        .out
        .out_file
        .as_deref()
        .and_then(|p| p.extension())
        .and_then(OsStr::to_str)
    {
        core_receipt::render_opts::parse_output_format(ext).unwrap_or(OutputFormat::Human)
    } else {
        OutputFormat::Human
    };

    let (filter, render) = convert_check_triage(a.triage)?;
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
        out_file: a.format_flags.out.out_file,
        filter: Box::new(filter),
        render,
    })
}

#[cfg(test)]
mod usage_contract_tests {
    use usage_rs::test::{self as harness, Page};

    use super::DeslopCli;

    #[test]
    fn usage_spec_exposes_subcommands_completions_and_rejects_unknown_flags() {
        let cands = harness::candidates(DeslopCli::spec(), "deslop ch");
        assert!(cands.iter().any(|c| c == "check"));

        let lang_cands = harness::candidates(DeslopCli::spec(), "deslop check --lang ");
        assert!(lang_cands.iter().any(|c| c == "rust"));
        assert!(lang_cands.iter().any(|c| c == "typescript"));

        let kdl = DeslopCli::to_kdl();
        assert!(kdl.contains("effect"));
        assert!(kdl.contains("post-build"));

        let ai_help = harness::help(DeslopCli::spec(), &["ai"], Page::Long);
        assert!(ai_help.contains("crate-context"));
        assert!(ai_help.contains("hooks"));

        let words = harness::argv(["check", "--definitely-unknown-flag"]);
        let err =
            harness::parse(DeslopCli::spec(), &words.words(), DeslopCli::parse_from).unwrap_err();
        assert!(err.contains("unknown") || err.contains("definitely-unknown-flag"));
    }
}
