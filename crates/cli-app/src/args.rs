//! Typed CLI argument parser powered by `usage-rs` with strict unknown-flag rejection.

use std::ffi::OsStr;
use std::path::PathBuf;

use core_contract::types::{Lang, OutputFormat, Phase, StrictMode};
use core_runner::pack::FailFastMode;
use core_runner::runner::{ApplyMode, ScanScope};
use usage_rs::complete::Shell;
use usage_rs::{Args, Cli, Subcommands};

pub(crate) use crate::args_mcp::{CliOutput, TaintPolicy};
use crate::args_mcp::{McpArgs, convert_mcp_args};
use crate::args_sub::{
    AiArgs, CompletionsArgs, InspectArgs, RootOutputArgs, SelftestArgs, TimingsArgs, WaiveArgs,
    convert_ai, convert_completions, convert_inspect, convert_selftest, convert_waive,
};
pub(crate) use crate::args_types::{Command, CrateContextMode};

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
    Check(CheckArgs),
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
pub(crate) struct InitArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".")]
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

/// Shorthand output-format flags for `deslop check`.
#[derive(Debug, Args)]
pub(crate) struct CheckFormatFlags {
    /// Shorthand for `--format json`.
    #[usage(long)]
    pub(crate) json: bool,
    /// Shorthand for `--format sarif`.
    #[usage(long)]
    pub(crate) sarif: bool,
    /// Shorthand for `--format github`.
    #[usage(long)]
    pub(crate) github: bool,
}

/// Arguments for `deslop check`.
#[derive(Debug, Args)]
pub(crate) struct CheckArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".")]
    pub(crate) cwd: PathBuf,
    /// Scan only files changed/untracked in git (plus manifests).
    #[usage(long)]
    pub(crate) changed: bool,
    /// Treat warnings (not only errors) as a failing exit code (2).
    #[usage(long)]
    pub(crate) strict: bool,
    /// Filter to a specific pack: `rust`, `go`, `typescript` (`ts`), or `wire`.
    #[usage(long)]
    pub(crate) lang: Option<String>,
    /// Output format: `human`, `json`, `sarif`, or `github`.
    #[usage(long)]
    pub(crate) format: Option<String>,
    /// Shorthand output format flags (`--json`, `--sarif`, `--github`).
    #[usage(flatten)]
    pub(crate) format_flags: CheckFormatFlags,
}

/// Shared JSON output flag used to keep `GateArgs` concise.
#[derive(Debug, Args)]
pub(crate) struct GateOutputArgs {
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop gate`.
#[derive(Debug, Args)]
pub(crate) struct GateArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".")]
    pub(crate) cwd: PathBuf,
    /// Verification phase: `pre-commit`, `post-build` (default), or `pre-pr`.
    #[usage(long, default = "post-build")]
    pub(crate) phase: String,
    /// Fail (exit 2) on warnings or degraded steps when optional tools are missing.
    #[usage(long)]
    pub(crate) strict: bool,
    /// Fail (exit 2) if the resulting receipt is TAINTED.
    #[usage(long)]
    pub(crate) require_untainted: bool,
    /// Stop running later build steps after the first failing step.
    #[usage(long)]
    pub(crate) fail_fast: bool,
    /// Filter language pack: `rust`, `go`, `typescript` (`ts`), or `wire`.
    #[usage(long)]
    pub(crate) lang: Option<String>,
    /// Comma-separated step names to skip (always marks receipt TAINTED).
    #[usage(long, delimiter = ',')]
    pub(crate) skip: Vec<String>,
    /// Write receipt JSON atomically (defaults to `.deslop/receipt.json` when bare `--receipt` is given).
    #[usage(long)]
    pub(crate) receipt: Option<String>,
    /// Output encoding flag (`--json`).
    #[usage(flatten)]
    pub(crate) out: GateOutputArgs,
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
        CliCommand::Check(a) => convert_check(a),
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
        match raw.to_ascii_lowercase().as_str() {
            "human" => OutputFormat::Human,
            "json" => OutputFormat::Json,
            "sarif" => OutputFormat::Sarif,
            "github" => OutputFormat::Github,
            other => {
                return Err(format!(
                    "Unknown output format '{other}' for `--format`. Expected one of: human, json, sarif, github."
                ));
            }
        }
    } else if a.format_flags.json {
        OutputFormat::Json
    } else if a.format_flags.sarif {
        OutputFormat::Sarif
    } else if a.format_flags.github {
        OutputFormat::Github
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
    })
}

fn convert_gate(a: GateArgs) -> Result<Command, String> {
    let phase = match Phase::parse(&a.phase) {
        Some(Phase::Init) | None => {
            return Err(format!(
                "Unknown or unsupported phase '{}' for `deslop gate --phase`. Expected: pre-commit, post-build, or pre-pr. (Use `deslop doctor` or `deslop init` for init-phase checks.)",
                a.phase
            ));
        }
        Some(p) => p,
    };
    let lang = match a.lang {
        Some(raw) => Some(Lang::parse(&raw).ok_or_else(|| {
            format!(
                "Unknown language '{raw}' for `--lang`. Supported: rust, go, typescript, ts, wire."
            )
        })?),
        None => None,
    };
    let skip = a
        .skip
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    Ok(Command::Gate {
        root: a.cwd,
        phase,
        strict: if a.strict {
            StrictMode::Strict
        } else {
            StrictMode::Standard
        },
        taint: if a.require_untainted {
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
        skip,
        receipt: a.receipt,
        output: if a.out.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    })
}
