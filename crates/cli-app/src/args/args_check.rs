//! Grouping, filtering, verbosity, and output-shaping flags for `deslop check`.

use std::path::PathBuf;

use core_contract::types::Severity;
use core_receipt::organize::{FalsePositiveFilter, FindingFilter, GroupBy};
use core_receipt::render_opts::{RenderOptions, Verbosity};
use usage_rs::Args;

/// Triage, organization, verbosity, and output-shaping flags flattened into `CheckArgs`.
#[derive(Debug, Args)]
pub(crate) struct CheckTriageArgs {
    /// Organize findings by dimension (`type`, `file`, `directory`, `workspace`, `tool`, `severity`, `language`, `complexity`, `stage`, `certainty`, `false-positive`, `priority`, `rule`).
    #[usage(
        long,
        choices(
            "type",
            "file",
            "directory",
            "workspace",
            "tool",
            "severity",
            "language",
            "complexity",
            "stage",
            "certainty",
            "false-positive",
            "priority",
            "rule"
        )
    )]
    pub(crate) group_by: Option<String>,
    /// Short/quiet token-saving output (1 line per finding; minimal JSON keys).
    #[usage(short = 'q', long, alias = "short")]
    pub(crate) quiet: bool,
    /// Verbose diagnostic output (includes Why, Code snippets, full facets, FP notes, concurrency summary).
    #[usage(short = 'v', long)]
    pub(crate) verbose: bool,
    /// Comma-separated JSON finding fields to emit (e.g. `rule_id,file,line,fix,certainty`).
    #[usage(long, delimiter = ',')]
    pub(crate) fields: Vec<String>,
    /// Comma-separated top-level JSON sections to emit (e.g. `summary,facets,organized,findings`).
    #[usage(long, delimiter = ',')]
    pub(crate) sections: Vec<String>,
    /// Filter to an exact rule ID (case-insensitive).
    #[usage(long)]
    pub(crate) rule: Option<String>,
    /// Filter to files whose path contains this substring.
    #[usage(long)]
    pub(crate) file: Option<String>,
    /// Filter to files inside this directory prefix.
    #[usage(long, alias = "dir")]
    pub(crate) directory: Option<String>,
    /// Filter to a workspace member / crate / package root (e.g. `crates/api`).
    #[usage(long)]
    pub(crate) workspace: Option<String>,
    /// Filter by analyzer/tool (`deslop`, `tokensave`, `deslopfy`, `deslop-please`, `antislop`, `custom-rule`).
    #[usage(long)]
    pub(crate) tool: Option<String>,
    /// Filter by severity (`error` or `warning`).
    #[usage(long, choices("error", "warning"))]
    pub(crate) severity: Option<String>,
    /// Filter by semantic finding type (`security`, `waiver`, `architecture`, `complexity`, `reliability`, `dead-code`, `hygiene`).
    #[usage(long = "type")]
    pub(crate) finding_type: Option<String>,
    /// Filter by fix complexity (`trivial`, `moderate`, `structural`).
    #[usage(long, choices("trivial", "moderate", "structural"))]
    pub(crate) complexity: Option<String>,
    /// Filter by pipeline stage (`pre-commit`, `post-build`, `pre-pr`, `review`).
    #[usage(long, choices("pre-commit", "post-build", "pre-pr", "review"))]
    pub(crate) stage: Option<String>,
    /// Filter by certainty (`high`, `medium`, `low`).
    #[usage(long, choices("high", "medium", "low"))]
    pub(crate) certainty: Option<String>,
    /// Possible false-positive policy (`include`, `only`, `exclude`).
    #[usage(long, choices("include", "only", "exclude"))]
    pub(crate) false_positives: Option<String>,
}

/// Converts parsed `CheckTriageArgs` into typed `FindingFilter` and `RenderOptions`.
///
/// # Errors
/// Rejects conflicting `--quiet` + `--verbose` or invalid enum values.
pub(crate) fn convert_check_triage(
    a: CheckTriageArgs,
) -> Result<(FindingFilter, RenderOptions), String> {
    if a.quiet && a.verbose {
        return Err(
            "Cannot pass both `--quiet` (`-q`) and `--verbose` (`-v`) together.".to_string(),
        );
    }
    let group_by = match a.group_by {
        Some(raw) => GroupBy::parse(&raw).ok_or_else(|| {
            format!(
                "Unknown `--group-by` value '{raw}'. Supported: type, file, directory, workspace, tool, severity, language, complexity, stage, certainty, false-positive, priority, rule."
            )
        })?,
        None => GroupBy::File,
    };
    let severity = match a.severity {
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "error" => Some(Severity::Error),
            "warning" => Some(Severity::Warning),
            _ => {
                return Err(format!(
                    "Unknown `--severity` value '{raw}'. Supported: error, warning."
                ));
            }
        },
        None => None,
    };
    let false_positives = match a.false_positives {
        Some(raw) => FalsePositiveFilter::parse(&raw).ok_or_else(|| {
            format!("Unknown `--false-positives` value '{raw}'. Supported: include, only, exclude.")
        })?,
        None => FalsePositiveFilter::Include,
    };
    let verbosity = if a.quiet {
        Verbosity::Quiet
    } else if a.verbose {
        Verbosity::Verbose
    } else {
        Verbosity::Normal
    };

    let filter = FindingFilter {
        rule: a.rule,
        file: a.file,
        directory: a.directory,
        workspace: a.workspace,
        tool: a.tool,
        severity,
        finding_type: a.finding_type,
        complexity: a.complexity,
        stage: a.stage,
        certainty: a.certainty,
        false_positives,
    };
    let render = RenderOptions {
        group_by,
        verbosity,
        fields: a.fields,
        sections: a.sections,
    };
    Ok((filter, render))
}

/// Shorthand output-format flags for `deslop check`.
/// Agent-efficient shorthand format flags (`--jsonl`, `--md`, `--tsv`).
#[derive(Debug, Args)]
pub(crate) struct CheckAgentFormatFlags {
    /// Shorthand for `--format jsonl` (1 JSON finding per line).
    #[usage(long)]
    pub(crate) jsonl: bool,
    /// Shorthand for `--format md` (grouped Markdown tables).
    #[usage(long, alias = "markdown")]
    pub(crate) md: bool,
    /// Shorthand for `--format tsv` (token-efficient tab-separated values).
    #[usage(long)]
    pub(crate) tsv: bool,
}

/// Compact + file output flags for `deslop check`.
#[derive(Debug, Args)]
pub(crate) struct CheckOutFlags {
    /// Shorthand for `--format compact` (ultra-dense pipe-delimited records).
    #[usage(long)]
    pub(crate) compact: bool,
    /// Write rendered output atomically to a file (auto-infers format from extension when `--format` is omitted).
    #[usage(short = 'o', long = "out", value_hint = ValueHint::FilePath)]
    pub(crate) out_file: Option<PathBuf>,
}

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
    /// Agent-efficient format shorthands (`--jsonl`, `--md`, `--tsv`).
    #[usage(flatten)]
    pub(crate) agent: CheckAgentFormatFlags,
    /// Compact format and `--out` file target.
    #[usage(flatten)]
    pub(crate) out: CheckOutFlags,
}
