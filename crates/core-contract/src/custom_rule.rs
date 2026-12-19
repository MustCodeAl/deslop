//! Project-declared `[[custom_rules]]` contracts parsed from `deslop.toml`.

use serde::Deserialize;

use crate::types::{CustomRule, Lang, Severity};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct RawCustomRule {
    id: String,
    lang: Option<String>,
    severity: Option<String>,
    forbid: String,
    forbid_any: Vec<String>,
    glob: Option<String>,
    exclude_glob: Option<String>,
    exclude_globs: Vec<String>,
    summary: String,
    why: String,
    fix: String,
}

pub(crate) fn parse_custom_rules(raw: Vec<RawCustomRule>) -> Result<Vec<CustomRule>, String> {
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let id = item.id.trim();
        let valid_id = id.len() >= 4
            && id
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if !valid_id {
            return Err(format!(
                "Invalid deslop.toml custom_rules.id '{id}': must be >= 4 uppercase ASCII letters/digits/underscores (e.g. PROJ_NO_RAW_SQL)."
            ));
        }
        let mut forbid_patterns = Vec::new();
        if !item.forbid.is_empty() {
            forbid_patterns.push(item.forbid);
        }
        for pat in item.forbid_any {
            if pat.is_empty() {
                return Err(format!(
                    "Invalid deslop.toml custom_rules '{id}': `forbid_any` entries must be non-empty patterns."
                ));
            }
            if !forbid_patterns.contains(&pat) {
                forbid_patterns.push(pat);
            }
        }
        if forbid_patterns.is_empty() {
            return Err(format!(
                "Invalid deslop.toml custom_rules '{id}': specify a non-empty `forbid` string or `forbid_any` list."
            ));
        }
        let mut exclude_globs = Vec::new();
        if let Some(ex) = item.exclude_glob {
            let trimmed = ex.trim();
            if !trimmed.is_empty() {
                exclude_globs.push(trimmed.to_string());
            }
        }
        for ex in item.exclude_globs {
            let trimmed = ex.trim();
            if !trimmed.is_empty() && !exclude_globs.iter().any(|existing| existing == trimmed) {
                exclude_globs.push(trimmed.to_string());
            }
        }
        let lang = match item.lang {
            Some(ref raw_lang) if !raw_lang.trim().is_empty() => {
                Some(Lang::parse(raw_lang).ok_or_else(|| {
                    format!(
                        "Invalid deslop.toml custom_rules '{id}': unknown lang '{raw_lang}'. Expected rust, go, typescript, or agnostic."
                    )
                })?)
            }
            _ => None,
        };
        let severity = match item.severity.as_deref().map(str::trim) {
            None | Some("") | Some("warning" | "warn") => Severity::Warning,
            Some("error") => Severity::Error,
            Some(other) => {
                return Err(format!(
                    "Invalid deslop.toml custom_rules '{id}': unknown severity '{other}'. Expected 'warning' or 'error'."
                ));
            }
        };
        for (field, val) in [
            ("summary", item.summary.trim()),
            ("why", item.why.trim()),
            ("fix", item.fix.trim()),
        ] {
            if val.chars().count() < 16 {
                return Err(format!(
                    "Invalid deslop.toml custom_rules '{id}': `{field}` must be self-explanatory (>= 16 chars)."
                ));
            }
        }
        out.push(CustomRule {
            id: id.to_string(),
            lang,
            severity,
            forbid_patterns,
            glob: item
                .glob
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            exclude_globs,
            summary: item.summary.trim().to_string(),
            why: item.why.trim().to_string(),
            fix: item.fix.trim().to_string(),
        });
    }
    Ok(out)
}
