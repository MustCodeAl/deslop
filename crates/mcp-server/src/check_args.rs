//! Parsing of `deslop_check` MCP organization, filtering, verbosity, and output-shaping arguments.

use core_contract::types::{OutputFormat, Severity};
use core_receipt::organize::{FalsePositiveFilter, FindingFilter, GroupBy};
use core_receipt::render_opts::{RenderOptions, Verbosity};
use serde_json::{Map, Value};

/// Parsed organization, filter, and output-shaping arguments for `deslop_check`.
pub(crate) struct ParsedCheckQuery {
    pub(crate) filter: FindingFilter,
    pub(crate) render: RenderOptions,
    pub(crate) format: OutputFormat,
}

/// Parses `deslop_check` MCP arguments into typed `FindingFilter` and `RenderOptions`.
///
/// # Errors
/// Returns an actionable error string when an enum parameter receives an unknown value.
pub(crate) fn parse_check_query(
    args: Option<&Map<String, Value>>,
) -> Result<ParsedCheckQuery, String> {
    let group_by = match str_arg(args, "group_by") {
        Some(raw) => GroupBy::parse(raw).ok_or_else(|| {
            format!(
                "Unknown `group_by` value '{raw}'. Supported: type, file, directory, workspace, tool, severity, language, complexity, stage, certainty, false-positive, priority, rule."
            )
        })?,
        None => GroupBy::File,
    };

    let verbosity = match str_arg(args, "verbosity") {
        Some(raw) => Verbosity::parse(raw).ok_or_else(|| {
            format!("Unknown `verbosity` value '{raw}'. Supported: quiet, normal, verbose.")
        })?,
        None => Verbosity::Normal,
    };

    let severity = match str_arg(args, "severity") {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "error" | "err" => Some(Severity::Error),
            "warning" | "warn" => Some(Severity::Warning),
            _ => {
                return Err(format!(
                    "Unknown `severity` value '{raw}'. Supported: error, warning."
                ));
            }
        },
        None => None,
    };

    let false_positives = match str_arg(args, "false_positives") {
        Some(raw) => FalsePositiveFilter::parse(raw).ok_or_else(|| {
            format!("Unknown `false_positives` value '{raw}'. Supported: include, only, exclude.")
        })?,
        None => FalsePositiveFilter::Include,
    };

    let filter = FindingFilter {
        rule: str_arg(args, "rule").map(str::to_ascii_uppercase),
        file: str_arg(args, "file").map(ToString::to_string),
        directory: str_arg(args, "directory").map(ToString::to_string),
        workspace: str_arg(args, "workspace").map(ToString::to_string),
        tool: str_arg(args, "tool").map(ToString::to_string),
        severity,
        finding_type: str_arg(args, "type").map(ToString::to_string),
        complexity: str_arg(args, "complexity").map(ToString::to_string),
        stage: str_arg(args, "stage").map(ToString::to_string),
        certainty: str_arg(args, "certainty").map(ToString::to_string),
        false_positives,
    };

    let render = RenderOptions {
        group_by,
        verbosity,
        fields: list_val(args, "fields"),
        sections: list_val(args, "sections"),
    };

    let format = match str_arg(args, "format") {
        Some(raw) => core_receipt::render_opts::parse_output_format(raw).ok_or_else(|| {
            format!(
                "Unknown `format` value '{raw}'. Supported: human, json, jsonl, md, tsv, compact, sarif, github."
            )
        })?,
        None => OutputFormat::Human,
    };

    Ok(ParsedCheckQuery {
        filter,
        render,
        format,
    })
}

pub(crate) fn str_arg<'a>(args: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a str> {
    args.and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn list_val(args: Option<&Map<String, Value>>, key: &str) -> Vec<String> {
    let Some(val) = args.and_then(|m| m.get(key)) else {
        return Vec::new();
    };
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(raw) = val.as_str() {
        return raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    Vec::new()
}

/// Property specifications for the `deslop_check` MCP input schema.
pub(crate) const CHECK_SCHEMA_PROPS: &[(&str, &str, &str)] = &[
    ("cwd", "string", "Repository directory path (default: '.')"),
    (
        "lang",
        "string",
        "Language filter: rust, go, typescript, ts, or wire",
    ),
    (
        "changed",
        "boolean",
        "Only scan uncommitted files (default: false)",
    ),
    (
        "strict",
        "boolean",
        "Treat warnings as errors when setting isError",
    ),
    (
        "summary_only",
        "boolean",
        "Return counts/score only without per-finding details",
    ),
    (
        "format",
        "string",
        "Text format: human, json, jsonl, md, tsv, compact, sarif, github",
    ),
    (
        "verbosity",
        "string",
        "Output detail: quiet, normal, or verbose",
    ),
    (
        "group_by",
        "string",
        "Organize by: type, file, directory, workspace, tool, severity, language, complexity, stage, certainty, false-positive, priority, rule",
    ),
    (
        "fields",
        "string",
        "Comma-separated finding fields to keep for token-shaped output",
    ),
    (
        "sections",
        "string",
        "Comma-separated top-level sections to keep",
    ),
    ("rule", "string", "Exact rule ID filter (case-insensitive)"),
    ("file", "string", "File path substring filter"),
    ("directory", "string", "Directory prefix filter"),
    ("workspace", "string", "Workspace/crate/package filter"),
    (
        "tool",
        "string",
        "Tool filter: deslop, tokensave, deslopfy, deslop-please, antislop, custom-rule",
    ),
    ("severity", "string", "Severity filter: error or warning"),
    (
        "type",
        "string",
        "Category: security, waiver, architecture, complexity, reliability, dead-code, hygiene",
    ),
    (
        "complexity",
        "string",
        "Fix complexity: trivial, moderate, or structural",
    ),
    (
        "stage",
        "string",
        "Pipeline stage: pre-commit, post-build, pre-pr, or review",
    ),
    ("certainty", "string", "Confidence: high, medium, or low"),
    (
        "false_positives",
        "string",
        "Possible false-positive policy: include, only, or exclude",
    ),
    (
        "max_findings",
        "integer",
        "Max findings before truncating (default: 50)",
    ),
];
