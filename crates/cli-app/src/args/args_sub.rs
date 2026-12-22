//! `usage-rs` argument structs and validators for `inspect`, `waive`, `deps`, `dsm`, `timings`, `ai`, `selftest`, and `completions`.

use std::path::PathBuf;

use ai_harness::hooks::{HookMode, HookProvider};
use ai_harness::sync::SyncMode;
use core_runner::selftest::SelftestKeepMode;
use usage_rs::complete::Shell;
use usage_rs::{Args, Subcommands};

use super::args_mcp::CliOutput;
use super::args_types::{Command, CrateContextMode};

/// Shared `--cwd` and `--json` flags.
#[derive(Debug, Args)]
pub(crate) struct RootOutputArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit machine-readable JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop inspect`.
#[derive(Debug, Args)]
pub(crate) struct InspectArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Compare `<base-receipt.json>` vs. `<head-receipt.json>` and fail on regressions.
    #[usage(long)]
    pub(crate) diff: bool,
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
    /// Receipt path (or `<base> <head>` when `--diff` is set).
    pub(crate) paths: Vec<PathBuf>,
}

/// Arguments for `deslop waive`.
#[derive(Debug, Args)]
#[usage(effect = "write")]
pub(crate) struct WaiveArgs {
    /// Rule ID to waive (for example `RUST_CLONE_DENSITY`).
    pub(crate) rule: Option<String>,
    /// Technical justification explaining why this exception is safe (>= 12 chars).
    #[usage(long)]
    pub(crate) reason: Option<String>,
    /// Limit waiver to a single workspace-relative POSIX file path.
    #[usage(long)]
    pub(crate) file: Option<String>,
    /// Expiration date (`YYYY-MM-DD`) after which `CORE_EXPIRED_WAIVER` fails.
    #[usage(long)]
    pub(crate) expires: Option<String>,
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Emit JSON record.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop timings`.
#[derive(Debug, Args)]
pub(crate) struct TimingsArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Explicit path to `cargo-timing*.html`.
    #[usage(long, value_hint = ValueHint::FilePath)]
    pub(crate) file: Option<PathBuf>,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop ai`.
#[derive(Debug, Args)]
pub(crate) struct AiArgs {
    /// AI harness subcommand (`sync`, `review-copy`, `crate-context`, or `hooks`).
    #[usage(subcommand)]
    pub(crate) action: Option<AiSubcommand>,
}

/// Subcommands under `deslop ai`.
#[derive(Debug, Subcommands)]
pub(crate) enum AiSubcommand {
    /// Generate or drift-check Antigravity, Claude Code, Codex, and Cursor plugin files.
    Sync(AiSyncArgs),
    /// Build a blinded copy-clarity review packet across help, rules, principles, and skills.
    ReviewCopy(AiReviewCopyArgs),
    /// Generate offline crate-context guidance or inspect a cached crate's `pub` API.
    CrateContext(AiCrateContextArgs),
    /// Install or preview verification hooks for Claude Code, Codex, Cursor, Antigravity, or Git.
    Hooks(AiHooksArgs),
}

/// Arguments for `deslop ai sync`.
#[derive(Debug, Args)]
pub(crate) struct AiSyncArgs {
    /// Output repository directory (default: current directory `.`).
    #[usage(long)]
    pub(crate) out: Option<PathBuf>,
    /// Alias for `--out`.
    #[usage(long)]
    pub(crate) cwd: Option<PathBuf>,
    /// Verify generated files match canonical `ai/` sources without modifying disk.
    #[usage(long)]
    pub(crate) check: bool,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop ai review-copy`.
#[derive(Debug, Args)]
pub(crate) struct AiReviewCopyArgs {
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop ai crate-context`.
#[derive(Debug, Args)]
pub(crate) struct AiCrateContextArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Inspect a workspace or cached `$CARGO_HOME` dependency's `pub` API offline.
    #[usage(long = "crate")]
    pub(crate) crate_name: Option<String>,
    /// Write generated project context to `.deslop/crate-context.md`.
    #[usage(long)]
    pub(crate) write: bool,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop ai hooks`.
#[derive(Debug, Args)]
#[usage(effect = "write")]
pub(crate) struct AiHooksArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Target client: `claude`, `codex`, `cursor`, `antigravity`, `git`, or `all` (default: `all`).
    #[usage(
        long,
        default = "all",
        choices("claude", "codex", "cursor", "antigravity", "git", "all")
    )]
    pub(crate) provider: String,
    /// Preview hook changes without writing to disk.
    #[usage(long)]
    pub(crate) dry_run: bool,
    /// Emit JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop selftest`.
#[derive(Debug, Args)]
pub(crate) struct SelftestArgs {
    /// Preserve the temporary scratch directory on disk for manual inspection.
    #[usage(long)]
    pub(crate) keep: bool,
    /// Emit structured JSON report.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop completions`.
#[derive(Debug, Args)]
pub(crate) struct CompletionsArgs {
    /// Target shell: `bash`, `zsh`, `fish`, `powershell`, or `elvish`.
    pub(crate) shell: String,
}

pub(crate) fn convert_inspect(args: InspectArgs) -> Result<Command, String> {
    let output = if args.json {
        CliOutput::Json
    } else {
        CliOutput::Human
    };
    if args.diff {
        let mut iter = args.paths.into_iter();
        let Some(base) = iter.next() else {
            return Err("Option `--diff` requires two receipt paths: `--diff <base-receipt.json> <head-receipt.json>`. Run `deslop inspect --help` for examples.".to_string());
        };
        let Some(head) = iter.next() else {
            return Err("Option `--diff` requires two receipt paths: `--diff <base-receipt.json> <head-receipt.json>`. Run `deslop inspect --help` for examples.".to_string());
        };
        if let Some(extra) = iter.next() {
            return Err(format!(
                "Unexpected positional argument '{}'. `--diff` expects exactly two receipt paths. Run `deslop inspect --help`.",
                extra.display()
            ));
        }
        return Ok(Command::Inspect {
            root: args.cwd,
            receipt: PathBuf::from(".deslop/receipt.json"),
            diff: Some((base, head)),
            output,
        });
    }

    let mut iter = args.paths.into_iter();
    let receipt = iter
        .next()
        .unwrap_or_else(|| PathBuf::from(".deslop/receipt.json"));
    if let Some(extra) = iter.next() {
        return Err(format!(
            "Unexpected positional argument '{}'. To compare two receipts, pass `--diff <base-receipt.json> <head-receipt.json>`. Run `deslop inspect --help`.",
            extra.display()
        ));
    }
    Ok(Command::Inspect {
        root: args.cwd,
        receipt,
        diff: None,
        output,
    })
}

pub(crate) fn convert_waive(args: WaiveArgs) -> Result<Command, String> {
    let rule = args.rule.ok_or_else(|| {
        "Missing <RULE_ID>. Usage: `deslop waive <RULE_ID> --reason \"<explanation >= 12 chars>\"`. Run `deslop waive --help` for examples."
            .to_string()
    })?;
    let reason = args.reason.ok_or_else(|| {
        "Missing `--reason`. You must explain the invariant or constraint justifying this waiver (for example: `--reason \"Verified non-empty by parser invariant above\"`)."
            .to_string()
    })?;
    Ok(Command::Waive {
        root: args.cwd,
        rule,
        reason,
        file: args.file,
        expires_on: args.expires,
        output: if args.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    })
}

pub(crate) fn convert_ai(args: AiArgs) -> Result<Command, String> {
    let Some(sub) = args.action else {
        return Err(
            "Missing `ai` subcommand. Expected `deslop ai sync`, `deslop ai review-copy`, or `deslop ai crate-context`. Run `deslop ai --help` for usage."
                .to_string(),
        );
    };
    match sub {
        AiSubcommand::Sync(s) => Ok(Command::AiSync {
            out: s.out.or(s.cwd).unwrap_or_else(|| PathBuf::from(".")),
            mode: if s.check {
                SyncMode::Check
            } else {
                SyncMode::Write
            },
            output: if s.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        AiSubcommand::ReviewCopy(r) => Ok(Command::AiReviewCopy {
            output: if r.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        AiSubcommand::CrateContext(c) => Ok(Command::AiCrateContext {
            root: c.cwd,
            crate_name: c.crate_name,
            mode: if c.write {
                CrateContextMode::WriteFile
            } else {
                CrateContextMode::PrintOnly
            },
            output: if c.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        AiSubcommand::Hooks(h) => {
            let Some(provider) = HookProvider::parse(&h.provider) else {
                return Err(format!(
                    "Unknown hook provider '{}' for `deslop ai hooks`. Expected: claude, codex, cursor, antigravity, git, or all.",
                    h.provider
                ));
            };
            Ok(Command::AiHooks {
                root: h.cwd,
                provider,
                mode: if h.dry_run {
                    HookMode::DryRun
                } else {
                    HookMode::Apply
                },
                output: if h.json {
                    CliOutput::Json
                } else {
                    CliOutput::Human
                },
            })
        }
    }
}

pub(crate) fn convert_selftest(args: SelftestArgs) -> Command {
    Command::Selftest {
        keep: if args.keep {
            SelftestKeepMode::Keep
        } else {
            SelftestKeepMode::Cleanup
        },
        output: if args.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    }
}

pub(crate) fn convert_completions(args: CompletionsArgs) -> Result<Command, String> {
    let shell = match args.shell.to_ascii_lowercase().as_str() {
        "bash" => Shell::Bash,
        "zsh" => Shell::Zsh,
        "fish" => Shell::Fish,
        "powershell" | "pwsh" => Shell::PowerShell,
        "elvish" => Shell::Elvish,
        other => {
            return Err(format!(
                "Unknown shell '{other}' for `deslop completions`. Expected: bash, zsh, fish, powershell, or elvish."
            ));
        }
    };
    Ok(Command::Completions { shell })
}
