//! Verbosity, grouping, and agent-configurable output-shaping options for check renderers.

use core_contract::types::{Finding, OutputFormat};
use core_io::{Style, Tone};
use serde_json::{Map, Value, json};

use crate::batch_hints::finding_priority;
use crate::organize::{GroupBy, classify_finding};

/// Controls how much detail check output includes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Verbosity {
    /// Ultra-dense token-saving output (1 line per finding in human mode, minimal keys in JSON).
    Quiet,
    /// Clean, colorized, high-signal output without redundant boilerplate (default).
    #[default]
    Normal,
    /// Full diagnostic detail: rationale (`Why`), code snippets, all facets, false-positive notes, and concurrency waves.
    Verbose,
}

impl Verbosity {
    /// Parses a verbosity mode from CLI or MCP input.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "quiet" | "short" | "compact" | "q" => Some(Self::Quiet),
            "normal" | "default" | "standard" => Some(Self::Normal),
            "verbose" | "full" | "v" => Some(Self::Verbose),
            _ => None,
        }
    }

    /// Canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Quiet => "quiet",
            Self::Normal => "normal",
            Self::Verbose => "verbose",
        }
    }
}

/// Configurable rendering options for human and JSON check output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderOptions {
    /// Grouping dimension for findings (default: `file`).
    pub group_by: GroupBy,
    /// Detail level (default: `normal`).
    pub verbosity: Verbosity,
    /// Optional explicit allow-list of JSON keys to emit per finding (agent token shaping).
    pub fields: Vec<String>,
    /// Optional explicit allow-list of top-level JSON sections to emit (agent token shaping).
    pub sections: Vec<String>,
}

/// Builds a JSON object for one finding, shaped by `verbosity` and optional explicit `fields`.
#[must_use]
pub fn finding_to_json(f: &Finding, opts: &RenderOptions) -> Value {
    let (priority, priority_rank, _) = finding_priority(f);
    let fac = classify_finding(f);

    let full = json!({
        "rule_id": f.rule_id,
        "priority": priority,
        "priority_rank": priority_rank,
        "type": fac.finding_type,
        "tool": fac.tool,
        "lang": f.lang.as_str(),
        "language": f.lang.as_str(),
        "layer": f.layer.as_str(),
        "stage": fac.stage,
        "complexity": fac.complexity,
        "certainty": fac.certainty,
        "possible_false_positive": fac.possible_false_positive,
        "false_positive_reason": fac.false_positive_reason,
        "severity": f.severity.as_str(),
        "file": f.file,
        "directory": fac.directory,
        "workspace": fac.workspace,
        "line": f.line,
        "what": f.what,
        "why": f.why,
        "fix": f.fix,
        "snippet": f.snippet,
    });

    if !opts.fields.is_empty() {
        return project_object(&full, &opts.fields);
    }

    match opts.verbosity {
        Verbosity::Quiet => json!({
            "rule_id": f.rule_id,
            "priority": priority,
            "severity": f.severity.as_str(),
            "file": f.file,
            "line": f.line,
            "certainty": fac.certainty,
            "possible_false_positive": fac.possible_false_positive,
            "fix": f.fix,
        }),
        Verbosity::Normal | Verbosity::Verbose => full,
    }
}

/// Projects a JSON object down to only the requested keys (preserving key order from `fields`).
#[must_use]
pub fn project_object(obj: &Value, keys: &[String]) -> Value {
    let Some(src) = obj.as_object() else {
        return obj.clone();
    };
    let mut out = Map::new();
    for raw in keys {
        let k = raw.trim();
        if let Some(val) = src.get(k) {
            out.insert(k.to_string(), val.clone());
        }
    }
    Value::Object(out)
}

/// Filters a top-level JSON response object when `sections` is non-empty, or trims noisy keys in `Quiet` mode.
#[must_use]
pub fn shape_top_level_json(root: Value, opts: &RenderOptions) -> Value {
    if !opts.sections.is_empty() {
        return project_object(&root, &opts.sections);
    }
    if opts.verbosity == Verbosity::Quiet {
        let keep = [
            "summary".to_string(),
            "errors".to_string(),
            "warnings".to_string(),
            "score".to_string(),
            "total_findings".to_string(),
            "shown_findings".to_string(),
            "truncated".to_string(),
            "organized".to_string(),
            "findings".to_string(),
        ];
        return project_object(&root, &keep);
    }
    root
}

/// Parses an output format name or file extension alias (`human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`).
#[must_use]
pub fn parse_output_format(raw: &str) -> Option<OutputFormat> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "human" | "text" => Some(OutputFormat::Human),
        "json" => Some(OutputFormat::Json),
        "jsonl" | "ndjson" => Some(OutputFormat::Jsonl),
        "md" | "markdown" => Some(OutputFormat::Markdown),
        "tsv" => Some(OutputFormat::Tsv),
        "compact" | "short" | "pipe" => Some(OutputFormat::Compact),
        "sarif" => Some(OutputFormat::Sarif),
        "github" | "gha" => Some(OutputFormat::Github),
        _ => None,
    }
}

pub(crate) fn priority_tone(prio: &str) -> Tone {
    match prio {
        "P0" => Tone::RedBold,
        "P1" => Tone::YellowBold,
        "P2" => Tone::MagentaBold,
        _ => Tone::BlueBold,
    }
}

pub(crate) fn score_colored(style: Style, errors: usize, warnings: usize, text: &str) -> String {
    if errors > 0 {
        style.paint(Tone::RedBold, text)
    } else if warnings > 0 {
        style.paint(Tone::YellowBold, text)
    } else {
        style.paint(Tone::GreenBold, text)
    }
}

#[cfg(test)]
mod tests {
    use core_contract::types::{Lang, Layer, Severity};

    use super::*;

    fn sample_finding() -> Finding {
        Finding {
            rule_id: "RUST_PROD_UNWRAP".to_string(),
            lang: Lang::Rust,
            layer: Layer::StaticD0,
            severity: Severity::Error,
            file: "crates/api/src/handler.rs".to_string(),
            line: 42,
            what: "unwrap in prod".to_string(),
            why: "crashes worker".to_string(),
            fix: "use ?".to_string(),
            snippet: "x.unwrap()".to_string(),
        }
    }

    #[test]
    fn field_projection_trims_finding_to_requested_keys() {
        let f = sample_finding();
        let opts = RenderOptions {
            fields: vec![
                "rule_id".to_string(),
                "file".to_string(),
                "line".to_string(),
                "fix".to_string(),
            ],
            ..RenderOptions::default()
        };
        let val = finding_to_json(&f, &opts);
        let obj = val.as_object();
        assert!(obj.is_some());
        if let Some(map) = obj {
            assert_eq!(map.len(), 4);
            assert_eq!(
                map.get("rule_id").and_then(Value::as_str),
                Some("RUST_PROD_UNWRAP")
            );
            assert!(map.get("why").is_none());
            assert!(map.get("snippet").is_none());
        }
    }

    #[test]
    fn quiet_verbosity_drops_verbose_keys() {
        let f = sample_finding();
        let opts = RenderOptions {
            verbosity: Verbosity::Quiet,
            ..RenderOptions::default()
        };
        let val = finding_to_json(&f, &opts);
        assert!(val.get("why").is_none());
        assert!(val.get("snippet").is_none());
        assert_eq!(val.get("fix").and_then(Value::as_str), Some("use ?"));
    }
}
