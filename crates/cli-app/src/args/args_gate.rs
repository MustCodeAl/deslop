//! Arguments and converter for `deslop gate` (including `--with` deep Rust tool selection).

use std::path::PathBuf;

use core_contract::types::{Lang, Phase, StrictMode};
use core_runner::pack::FailFastMode;
use usage_rs::Args;

use super::args_mcp::{CliOutput, TaintPolicy};
use super::args_types::Command;

/// Output encoding flag for `deslop gate` (keeps `GateArgs` <= 3 bools).
#[derive(Debug, Args)]
pub(crate) struct GateOutputArgs {
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop gate`.
#[derive(Debug, Args)]
#[usage(
    effect = "read",
    exit_code(0, "all gate steps passed cleanly"),
    exit_code(1, "invalid flags or receipt I/O error"),
    exit_code(
        2,
        "gate failed, degraded under --strict, or tainted under --require-untainted"
    ),
    example(
        "deslop gate --phase post-build --strict --receipt",
        help = "Run build gate and write .deslop/receipt.json"
    ),
    example(
        "deslop gate --phase pre-pr --with audit,geiger,llvm-cov,careful,mutants",
        help = "Run full pre-PR gate with deep Rust security, unsafe, coverage, UB, and mutation checks"
    )
)]
pub(crate) struct GateArgs {
    /// Target repository directory (default: current directory `.`).
    #[usage(long, default = ".", value_hint = ValueHint::DirPath)]
    pub(crate) cwd: PathBuf,
    /// Verification phase: `pre-commit`, `post-build` (default), or `pre-pr`.
    #[usage(
        long,
        default = "post-build",
        choices("pre-commit", "post-build", "pre-pr")
    )]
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
    #[usage(long, choices("rust", "go", "typescript", "ts", "wire"))]
    pub(crate) lang: Option<String>,
    /// Comma-separated step names to skip (always marks receipt TAINTED).
    #[usage(long, delimiter = ',')]
    pub(crate) skip: Vec<String>,
    /// Comma-separated step names to run exclusively (always marks receipt TAINTED).
    #[usage(long, delimiter = ',')]
    pub(crate) only: Vec<String>,
    /// Per-step timeout in seconds (overrides default 600s and `DESLOP_GATE_TIMEOUT_SECS`).
    #[usage(long)]
    pub(crate) timeout: Option<u64>,
    /// Comma-separated deep Rust tools to include (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
    #[usage(long, delimiter = ',')]
    pub(crate) with: Vec<String>,
    /// Write receipt JSON atomically (defaults to `.deslop/receipt.json` when bare `--receipt` is given).
    #[usage(long, default_missing = ".deslop/receipt.json", value_hint = ValueHint::FilePath)]
    pub(crate) receipt: Option<String>,
    /// Output encoding flag (`--json`).
    #[usage(flatten)]
    pub(crate) out: GateOutputArgs,
}

pub(crate) fn convert_gate(a: GateArgs) -> Result<Command, String> {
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
    let only = a
        .only
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let with = a
        .with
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
        only,
        timeout_secs: a.timeout,
        with,
        receipt: a.receipt,
        output: if a.out.json {
            CliOutput::Json
        } else {
            CliOutput::Human
        },
    })
}
