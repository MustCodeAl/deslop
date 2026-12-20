//! Multi-dimensional finding classification, filtering, false-positive triage, and grouping for agents.

use std::collections::{BTreeMap, BTreeSet};

mod classify;

use classify::{
    classify_certainty_and_fp, classify_complexity, classify_stage, classify_tool, classify_type,
    extract_directory, extract_workspace,
};
use core_contract::types::{Finding, Severity};
use serde_json::{Value, json};

use crate::batch_hints::finding_priority;

/// Supported grouping dimensions for organizing findings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GroupBy {
    /// Semantic finding category (security, architecture, complexity, reliability, dead-code, waiver, hygiene).
    Type,
    /// Exact workspace-relative file path.
    #[default]
    File,
    /// Parent directory of the finding's file.
    Directory,
    /// Workspace member / crate / package root derived from path.
    Workspace,
    /// Originating analyzer or companion tool (`deslop`, `tokensave`, `deslopfy`, `deslop-please`, `antislop`, `custom-rule`).
    Tool,
    /// Finding severity (`error` or `warning`).
    Severity,
    /// Target language pack (`rust`, `go`, `typescript`, `cross-wire`, `agnostic`).
    Language,
    /// Estimated remediation complexity (`trivial`, `moderate`, `structural`).
    Complexity,
    /// Verification pipeline stage (`pre-commit`, `post-build`, `pre-pr`, `review`).
    Stage,
    /// Deterministic confidence level (`high`, `medium`, `low`).
    Certainty,
    /// Triage bucket separating likely true positives from possible false positives.
    FalsePositive,
    /// Actionable urgency tier (`P0`..=`P3`).
    Priority,
    /// Exact rule identifier.
    Rule,
}

impl GroupBy {
    /// Parses a grouping dimension name or alias.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "type" | "category" | "kind" => Some(Self::Type),
            "file" | "path" => Some(Self::File),
            "directory" | "dir" | "folder" => Some(Self::Directory),
            "workspace" | "crate" | "package" | "pkg" => Some(Self::Workspace),
            "tool" | "source" | "analyzer" => Some(Self::Tool),
            "severity" | "sev" => Some(Self::Severity),
            "language" | "lang" => Some(Self::Language),
            "complexity" | "effort" => Some(Self::Complexity),
            "stage" | "phase" | "layer" => Some(Self::Stage),
            "certainty" | "confidence" => Some(Self::Certainty),
            "false-positive"
            | "false_positive"
            | "false-positives"
            | "false_positives"
            | "possible-false-positive"
            | "possible_false_positive"
            | "possible-false-positives"
            | "possible_false_positives"
            | "fp" => Some(Self::FalsePositive),
            "priority" | "prio" => Some(Self::Priority),
            "rule" | "rule_id" => Some(Self::Rule),
            _ => None,
        }
    }

    /// Stable canonical string identifier for JSON and CLI output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::File => "file",
            Self::Directory => "directory",
            Self::Workspace => "workspace",
            Self::Tool => "tool",
            Self::Severity => "severity",
            Self::Language => "language",
            Self::Complexity => "complexity",
            Self::Stage => "stage",
            Self::Certainty => "certainty",
            Self::FalsePositive => "false-positive",
            Self::Priority => "priority",
            Self::Rule => "rule",
        }
    }
}

/// Filter policy for possible false positives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FalsePositiveFilter {
    /// Include both likely true positives and possible false positives.
    #[default]
    Include,
    /// Return only findings flagged as possible false positives.
    Only,
    /// Exclude findings flagged as possible false positives.
    Exclude,
}

impl FalsePositiveFilter {
    /// Parses a false-positive filter mode (`include`, `only`, `exclude`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "include" | "all" => Some(Self::Include),
            "only" | "fp" | "possible" => Some(Self::Only),
            "exclude" | "hide" | "real" => Some(Self::Exclude),
            _ => None,
        }
    }
}

/// Optional multi-facet filter applied to findings before rendering or grouping.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindingFilter {
    /// Exact rule ID match (case-insensitive).
    pub rule: Option<String>,
    /// File path substring match.
    pub file: Option<String>,
    /// Directory prefix or exact match.
    pub directory: Option<String>,
    /// Workspace/crate/package name match (case-insensitive).
    pub workspace: Option<String>,
    /// Analyzer/tool name match (case-insensitive).
    pub tool: Option<String>,
    /// Severity filter (`error` or `warning`).
    pub severity: Option<Severity>,
    /// Semantic finding type filter (case-insensitive).
    pub finding_type: Option<String>,
    /// Remediation complexity filter (`trivial`, `moderate`, `structural`).
    pub complexity: Option<String>,
    /// Pipeline stage filter (`pre-commit`, `post-build`, `pre-pr`, `review`).
    pub stage: Option<String>,
    /// Certainty filter (`high`, `medium`, `low`).
    pub certainty: Option<String>,
    /// Possible false-positive inclusion policy.
    pub false_positives: FalsePositiveFilter,
}

impl FindingFilter {
    /// Returns true if no filter constraints are active.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rule.is_none()
            && self.file.is_none()
            && self.directory.is_none()
            && self.workspace.is_none()
            && self.tool.is_none()
            && self.severity.is_none()
            && self.finding_type.is_none()
            && self.complexity.is_none()
            && self.stage.is_none()
            && self.certainty.is_none()
            && self.false_positives == FalsePositiveFilter::Include
    }

    /// Returns true when `finding` satisfies all active filter criteria.
    #[must_use]
    pub fn matches(&self, finding: &Finding) -> bool {
        let facets = classify_finding(finding);
        let rule_ok = self
            .rule
            .as_deref()
            .is_none_or(|r| finding.rule_id.eq_ignore_ascii_case(r));
        let file_ok = self
            .file
            .as_deref()
            .is_none_or(|p| finding.file.contains(p));
        let dir_ok = self.directory.as_deref().is_none_or(|d| {
            let norm = d.trim_end_matches('/');
            facets.directory == norm || facets.directory.starts_with(&format!("{norm}/"))
        });
        let ws_ok = self
            .workspace
            .as_deref()
            .is_none_or(|w| facets.workspace.eq_ignore_ascii_case(w));
        let tool_ok = self
            .tool
            .as_deref()
            .is_none_or(|t| facets.tool.eq_ignore_ascii_case(t));
        let sev_ok = self.severity.is_none_or(|s| finding.severity == s);
        let type_ok = self
            .finding_type
            .as_deref()
            .is_none_or(|t| facets.finding_type.eq_ignore_ascii_case(t));
        let comp_ok = self
            .complexity
            .as_deref()
            .is_none_or(|c| facets.complexity.eq_ignore_ascii_case(c));
        let stage_ok = self
            .stage
            .as_deref()
            .is_none_or(|s| facets.stage.eq_ignore_ascii_case(s));
        let cert_ok = self
            .certainty
            .as_deref()
            .is_none_or(|c| facets.certainty.eq_ignore_ascii_case(c));
        let fp_ok = match self.false_positives {
            FalsePositiveFilter::Include => true,
            FalsePositiveFilter::Only => facets.possible_false_positive,
            FalsePositiveFilter::Exclude => !facets.possible_false_positive,
        };
        rule_ok
            && file_ok
            && dir_ok
            && ws_ok
            && tool_ok
            && sev_ok
            && type_ok
            && comp_ok
            && stage_ok
            && cert_ok
            && fp_ok
    }
}

/// Deterministic multi-dimensional metadata derived for a single `Finding`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingFacets {
    /// Semantic category (`security`, `waiver`, `architecture`, `complexity`, `reliability`, `dead-code`, `hygiene`).
    pub finding_type: &'static str,
    /// Parent directory (POSIX-normalized, `.` for root files).
    pub directory: String,
    /// Workspace member / package / crate root.
    pub workspace: String,
    /// Originating analyzer or companion tool.
    pub tool: &'static str,
    /// Estimated fix complexity (`trivial`, `moderate`, `structural`).
    pub complexity: &'static str,
    /// Pipeline verification stage (`pre-commit`, `post-build`, `pre-pr`, `review`).
    pub stage: &'static str,
    /// Confidence tier (`high`, `medium`, `low`).
    pub certainty: &'static str,
    /// True when heuristic context suggests verifying before editing.
    pub possible_false_positive: bool,
    /// Concise explanation when `possible_false_positive` is true.
    pub false_positive_reason: Option<&'static str>,
}

/// Computes all organizational facets for a `Finding`.
#[must_use]
pub fn classify_finding(f: &Finding) -> FindingFacets {
    let id = f.rule_id.as_str();
    let finding_type = classify_type(id);
    let directory = extract_directory(&f.file);
    let workspace = extract_workspace(&f.file);
    let tool = classify_tool(id);
    let complexity = classify_complexity(id);
    let stage = classify_stage(f.layer, id);
    let (certainty, possible_false_positive, false_positive_reason) =
        classify_certainty_and_fp(f, tool);

    FindingFacets {
        finding_type,
        directory,
        workspace,
        tool,
        complexity,
        stage,
        certainty,
        possible_false_positive,
        false_positive_reason,
    }
}

/// Returns the grouping bucket key for `f` under `group_by`.
#[must_use]
pub fn group_key(f: &Finding, group_by: GroupBy) -> String {
    let facets = classify_finding(f);
    match group_by {
        GroupBy::Type => facets.finding_type.to_string(),
        GroupBy::File => f.file.clone(),
        GroupBy::Directory => facets.directory,
        GroupBy::Workspace => facets.workspace,
        GroupBy::Tool => facets.tool.to_string(),
        GroupBy::Severity => f.severity.as_str().to_string(),
        GroupBy::Language => f.lang.as_str().to_string(),
        GroupBy::Complexity => facets.complexity.to_string(),
        GroupBy::Stage => facets.stage.to_string(),
        GroupBy::Certainty => facets.certainty.to_string(),
        GroupBy::FalsePositive => {
            if facets.possible_false_positive {
                "possible-false-positive".to_string()
            } else {
                "likely-true-positive".to_string()
            }
        }
        GroupBy::Priority => finding_priority(f).0.to_string(),
        GroupBy::Rule => f.rule_id.clone(),
    }
}

/// Builds a compact JSON summary counting findings across every supported organizational dimension.
#[must_use]
pub fn build_facets_summary_json(findings: &[Finding]) -> Value {
    let mut by_type: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_file: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_directory: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_workspace: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_tool: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_severity: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_language: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_complexity: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_stage: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_certainty: BTreeMap<&str, usize> = BTreeMap::new();
    let mut possible_fp = 0usize;
    let mut likely_real = 0usize;

    for f in findings {
        let fac = classify_finding(f);
        *by_type.entry(fac.finding_type).or_insert(0) += 1;
        *by_file.entry(f.file.as_str()).or_insert(0) += 1;
        *by_directory.entry(fac.directory).or_insert(0) += 1;
        *by_workspace.entry(fac.workspace).or_insert(0) += 1;
        *by_tool.entry(fac.tool).or_insert(0) += 1;
        *by_severity.entry(f.severity.as_str()).or_insert(0) += 1;
        *by_language.entry(f.lang.as_str()).or_insert(0) += 1;
        *by_complexity.entry(fac.complexity).or_insert(0) += 1;
        *by_stage.entry(fac.stage).or_insert(0) += 1;
        *by_certainty.entry(fac.certainty).or_insert(0) += 1;
        if fac.possible_false_positive {
            possible_fp += 1;
        } else {
            likely_real += 1;
        }
    }

    json!({
        "by_type": by_type,
        "by_file": by_file,
        "by_directory": by_directory,
        "by_workspace": by_workspace,
        "by_tool": by_tool,
        "by_severity": by_severity,
        "by_language": by_language,
        "by_complexity": by_complexity,
        "by_stage": by_stage,
        "by_certainty": by_certainty,
        "false_positives": {
            "possible_false_positives": possible_fp,
            "likely_true_positives": likely_real,
        },
    })
}

struct GroupBucket<'a> {
    highest_priority: &'static str,
    highest_rank: u8,
    errors: usize,
    warnings: usize,
    possible_false_positives: usize,
    files: BTreeSet<&'a str>,
    rules: BTreeSet<&'a str>,
    items: Vec<(&'a Finding, FindingFacets)>,
}

/// Organizes findings into urgency-sorted groups along the chosen `GroupBy` dimension as JSON.
#[must_use]
pub fn build_organized_json(findings: &[Finding], group_by: GroupBy) -> Value {
    let mut map: BTreeMap<String, GroupBucket<'_>> = BTreeMap::new();
    for f in findings {
        let key = group_key(f, group_by);
        let fac = classify_finding(f);
        let (prio, rank, _) = finding_priority(f);
        let bucket = map.entry(key).or_insert_with(|| GroupBucket {
            highest_priority: prio,
            highest_rank: rank,
            errors: 0,
            warnings: 0,
            possible_false_positives: 0,
            files: BTreeSet::new(),
            rules: BTreeSet::new(),
            items: Vec::new(),
        });
        if rank < bucket.highest_rank {
            bucket.highest_priority = prio;
            bucket.highest_rank = rank;
        }
        match f.severity {
            Severity::Error => bucket.errors += 1,
            Severity::Warning => bucket.warnings += 1,
        }
        if fac.possible_false_positive {
            bucket.possible_false_positives += 1;
        }
        bucket.files.insert(f.file.as_str());
        bucket.rules.insert(f.rule_id.as_str());
        bucket.items.push((f, fac));
    }

    let mut rows: Vec<(String, GroupBucket<'_>)> = map.into_iter().collect();
    rows.sort_by(|(ka, a), (kb, b)| {
        a.highest_rank
            .cmp(&b.highest_rank)
            .then_with(|| b.errors.cmp(&a.errors))
            .then_with(|| b.items.len().cmp(&a.items.len()))
            .then_with(|| ka.cmp(kb))
    });

    let groups: Vec<Value> = rows
        .into_iter()
        .map(|(key, b)| {
            let item_refs: Vec<Value> = b
                .items
                .iter()
                .map(|(f, fac)| {
                    json!({
                        "rule_id": f.rule_id,
                        "file": f.file,
                        "line": f.line,
                        "severity": f.severity.as_str(),
                        "priority": finding_priority(f).0,
                        "certainty": fac.certainty,
                        "possible_false_positive": fac.possible_false_positive,
                    })
                })
                .collect();
            json!({
                "key": key,
                "count": b.items.len(),
                "highest_priority": b.highest_priority,
                "errors": b.errors,
                "warnings": b.warnings,
                "possible_false_positives": b.possible_false_positives,
                "files": b.files.into_iter().collect::<Vec<_>>(),
                "rules": b.rules.into_iter().collect::<Vec<_>>(),
                "items": item_refs,
            })
        })
        .collect();

    json!({
        "group_by": group_by.as_str(),
        "total_groups": groups.len(),
        "groups": groups,
    })
}

#[cfg(test)]
mod tests;
