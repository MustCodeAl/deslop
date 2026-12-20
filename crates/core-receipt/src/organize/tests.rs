use core_contract::types::{Finding, Lang, Layer, Severity};

use super::*;

fn mk(rule_id: &str, severity: Severity, file: &str, what: &str) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        severity,
        file: file.to_string(),
        line: 10,
        what: what.to_string(),
        why: "matters".to_string(),
        fix: "fix it".to_string(),
        snippet: String::new(),
    }
}

#[test]
fn classifies_all_facets_and_possible_false_positives() {
    let unwrap = mk(
        "RUST_PROD_UNWRAP",
        Severity::Error,
        "crates/api/src/handler.rs",
        "unwrap in prod",
    );
    let f1 = classify_finding(&unwrap);
    assert_eq!(f1.finding_type, "reliability");
    assert_eq!(f1.directory, "crates/api/src");
    assert_eq!(f1.workspace, "crates/api");
    assert_eq!(f1.tool, "deslop");
    assert_eq!(f1.complexity, "moderate");
    assert_eq!(f1.stage, "pre-commit");
    assert_eq!(f1.certainty, "high");
    assert!(!f1.possible_false_positive);

    let fan_in = mk(
        "TOKENSAVE_Q_FILE_FAN_IN",
        Severity::Warning,
        "crates/core-io/src/exec.rs",
        "fan-in increased",
    );
    let f2 = classify_finding(&fan_in);
    assert_eq!(f2.finding_type, "architecture");
    assert_eq!(f2.tool, "tokensave");
    assert_eq!(f2.complexity, "structural");
    assert_eq!(f2.stage, "pre-pr");
    assert_eq!(f2.certainty, "low");
    assert!(f2.possible_false_positive);
    assert!(f2.false_positive_reason.is_some());

    let rename = mk(
        "TOKENSAVE_Q_COMPLEXITY_COGNITIVE",
        Severity::Warning,
        "crates/cli-app/src/args.rs",
        "complexity 14 [unmatched rename/move]",
    );
    let f3 = classify_finding(&rename);
    assert!(f3.possible_false_positive);
    assert_eq!(f3.certainty, "low");
}

#[test]
fn groups_and_filters_across_dimensions() {
    let findings = vec![
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/api/src/handler.rs",
            "unwrap",
        ),
        mk(
            "TOKENSAVE_Q_FILE_FAN_IN",
            Severity::Warning,
            "crates/core-io/src/exec.rs",
            "fan-in",
        ),
    ];

    for dim in [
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
    ] {
        let parsed = GroupBy::parse(dim);
        assert!(parsed.is_some(), "should parse group_by '{dim}'");
        if let Some(gb) = parsed {
            let organized = build_organized_json(&findings, gb);
            assert_eq!(organized["group_by"].as_str(), Some(gb.as_str()));
            assert!(organized["total_groups"].as_u64().unwrap_or(0) >= 1);
        }
    }

    let only_fp = FindingFilter {
        false_positives: FalsePositiveFilter::Only,
        ..FindingFilter::default()
    };
    let matched: Vec<_> = findings.iter().filter(|f| only_fp.matches(f)).collect();
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].rule_id, "TOKENSAVE_Q_FILE_FAN_IN");
}
