//! Line-level language-agnostic D0 predicates and inline waiver parsers.

use core_contract::types::{Finding, Lang, Layer, Severity};
use core_ratchet::reason::validate_reason;
use core_ratchet::waiver::InlineWaiver;

const SECRET_PREFIXES: &[&str] = &[
    "AKIA",
    "ghp_",
    "github_pat_",
    "sk-proj-",
    "sk-ant-",
    "xoxb-",
    "xoxp-",
];

const CRYPTIC_MESSAGES: &[&str] = &[
    "",
    "error",
    "failed",
    "fail",
    "invalid",
    "bad",
    "unknown",
    "unknown error",
    "something went wrong",
    "unexpected error",
    "internal error",
];

/// Parses `// deslop:allow <RULE_ID> reason="..."` from a real line comment (never doc comments or strings).
#[must_use]
pub fn parse_inline_waiver_comment(trimmed: &str) -> Option<(String, String)> {
    if trimmed.starts_with("///") || trimmed.starts_with("//!") {
        return None;
    }
    let comment_body = trimmed
        .strip_prefix("//")
        .or_else(|| trimmed.strip_prefix('#'))?
        .trim_start();
    let rest = comment_body.strip_prefix("deslop:allow ")?.trim();
    let mut parts = rest.splitn(2, char::is_whitespace);
    let rule = parts.next()?.trim();
    if rule.is_empty() {
        return None;
    }
    let after_rule = parts.next().unwrap_or("");
    let reason = extract_reason_attr(after_rule).unwrap_or_default();
    Some((rule.to_string(), reason))
}

/// Extracts `reason = "..."` from attribute or comment text.
#[must_use]
pub fn extract_reason_attr(text: &str) -> Option<String> {
    let idx = text.find("reason")?;
    let after_kw = text[idx + "reason".len()..].trim_start();
    let after_eq = after_kw.strip_prefix('=')?.trim_start();
    let after_quote = after_eq.strip_prefix('"')?;
    let mut out = String::new();
    let mut escaped = false;
    for ch in after_quote.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TrivialWaiverPolicy {
    Ignore,
    EmitFinding,
}

pub(super) fn eval_inline_waiver(
    trimmed: &str,
    rel_path: &str,
    lang: Lang,
    line_no: usize,
    policy: TrivialWaiverPolicy,
) -> Option<Result<InlineWaiver, Finding>> {
    let (rule, reason) = parse_inline_waiver_comment(trimmed)?;
    match validate_reason(&reason) {
        Ok(()) => Some(Ok(InlineWaiver {
            rule,
            file: rel_path.to_string(),
            line: line_no,
            reason,
        })),
        Err(why) => {
            if policy == TrivialWaiverPolicy::EmitFinding {
                Some(Err(Finding {
                    rule_id: "CORE_TRIVIAL_WAIVER".to_string(),
                    lang,
                    layer: Layer::StaticD0,
                    severity: Severity::Error,
                    file: rel_path.to_string(),
                    line: line_no,
                    what: format!("Inline waiver for '{rule}' has an insufficient reason: {why}"),
                    why: "Waivers without real explanations disable guardrails silently."
                        .to_string(),
                    fix: format!(
                        "Update the comment to `// deslop:allow {rule} reason=\"<concrete technical reason >=12 chars>\"`."
                    ),
                    snippet: trimmed.to_string(),
                }))
            } else {
                None
            }
        }
    }
}

pub(super) fn has_hardcoded_secret(line: &str) -> bool {
    if !line.contains('"') && !line.contains('\'') {
        return false;
    }
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut lit = String::new();
    for ch in line.chars() {
        if let Some(q) = in_quote {
            if escaped {
                lit.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                if literal_is_secret(&lit) {
                    return true;
                }
                lit.clear();
                in_quote = None;
            } else {
                lit.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        }
    }
    false
}

fn literal_is_secret(lit: &str) -> bool {
    if lit.contains("-----BEGIN ") && lit.contains("PRIVATE KEY-----") {
        return true;
    }
    for prefix in SECRET_PREFIXES {
        let mut search_from = 0usize;
        while let Some(rel) = lit[search_from..].find(prefix) {
            let start = search_from + rel + prefix.len();
            let token_len = lit[start..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .count();
            if token_len >= 12 {
                return true;
            }
            search_from = start;
        }
    }
    false
}

pub(super) fn has_non_atomic_secret_write(line: &str) -> bool {
    if !line.contains('(') {
        return false;
    }
    let direct_write = line.contains("fs::write(")
        || line.contains("std::fs::write(")
        || line.contains("os.WriteFile(")
        || line.contains("writeFileSync(");
    if !direct_write {
        return false;
    }
    let lower = line.to_ascii_lowercase();
    [
        "secret",
        "token",
        "credential",
        "private_key",
        ".env",
        "waivers.json",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

pub(super) fn has_cryptic_error_literal(line: &str) -> bool {
    if !line.contains('"') {
        return false;
    }
    const CALLS: &[&str] = &[
        "bail!(",
        "anyhow!(",
        "Err(\"",
        "errors.New(\"",
        "fmt.Errorf(\"",
        "new Error(\"",
    ];
    for prefix in CALLS {
        if let Some(pos) = line.find(prefix) {
            let after = &line[pos + prefix.len()..];
            let lit_body = if prefix.ends_with('"') {
                after.split('"').next()
            } else if let Some(quoted) = after.trim_start().strip_prefix('"') {
                quoted.split('"').next()
            } else {
                None
            };
            if let Some(msg) = lit_body {
                let norm = msg.trim().trim_end_matches(['.', '!']).to_ascii_lowercase();
                if CRYPTIC_MESSAGES.contains(&norm.as_str()) {
                    return true;
                }
            }
        }
    }
    false
}
