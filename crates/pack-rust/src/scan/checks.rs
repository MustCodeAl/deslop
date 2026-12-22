//! Helper predicates and assumption counters shared by `scan::source`.

use std::collections::BTreeSet;
use std::path::Path;

use core_contract::types::Finding;
use core_ratchet::reason::validate_reason;
use core_scanner::rules::extract_reason_attr;
use core_scanner::walker::ScannedFile;

use super::test_mods::extract_safety_justification;
use crate::rules_catalog::make_finding;
use crate::strip::{StrippedLine, has_method_call, has_word};

pub(crate) const BROAD_ALLOW_GROUPS: &[&str] = &[
    "warnings",
    "unused",
    "rust_2018_idioms",
    "rust_2018_compatibility",
    "rust_2021_compatibility",
    "rust_2024_compatibility",
    "future_incompatible",
    "nonstandard_style",
    "let_underscore",
    "clippy::all",
    "clippy::pedantic",
    "clippy::nursery",
    "clippy::cargo",
    "clippy::restriction",
    "clippy::complexity",
    "clippy::style",
    "clippy::perf",
    "clippy::correctness",
    "clippy::suspicious",
    "rustdoc::all",
];

const FALLIBLE_DROP_METHODS: &[&str] = &[
    "send",
    "write",
    "write_all",
    "flush",
    "remove_file",
    "remove_dir_all",
    "create_dir_all",
    "rename",
    "copy",
    "set_permissions",
];

/// Counts production `#[allow]`, `unsafe`, `extern`, and inline assembly metrics.
pub(crate) fn check_unsafe_and_lint_attrs(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    idx: usize,
    findings: &mut Vec<Finding>,
) {
    let line_no = idx + 1;
    let code = stripped[idx].code.trim();
    let raw = raw_lines.get(idx).copied().unwrap_or("").trim();

    if has_unsafe_token(code) {
        match extract_safety_justification(raw_lines, idx) {
            None => findings.push(make_finding("RUST_UNDOCUMENTED_UNSAFE", file, line_no, raw)),
            Some(ref text) if validate_reason(text).is_err() => {
                findings.push(make_finding("RUST_WEAK_SAFETY_COMMENT", file, line_no, raw));
            }
            Some(_) => {}
        }
    }

    let is_allow = code.starts_with("#[allow(") || code.starts_with("#![allow(");
    let is_expect = code.starts_with("#[expect(") || code.starts_with("#![expect(");
    if !is_allow && !is_expect {
        return;
    }

    let (stripped_span, end_idx) = collect_until_balanced(stripped, idx, 32);
    let is_broad = is_allow && contains_broad_allow_group(&stripped_span);
    if is_broad {
        findings.push(make_finding("RUST_BROAD_ALLOW", file, line_no, raw));
    }

    let raw_span: String = raw_lines[idx..=end_idx].join(" ");
    match extract_reason_attr(&raw_span) {
        None if is_allow => findings.push(make_finding(
            "RUST_ALLOW_WITHOUT_REASON",
            file,
            line_no,
            raw,
        )),
        Some(reason) if validate_reason(&reason).is_err() => {
            findings.push(make_finding("RUST_TRIVIAL_LINT_REASON", file, line_no, raw));
        }
        Some(_) if is_allow && !is_broad => {
            findings.push(make_finding("RUST_ALLOW_OVER_EXPECT", file, line_no, raw));
        }
        _ => {}
    }
}

pub(crate) fn has_unsafe_token(code: &str) -> bool {
    if !has_word(code, "unsafe") || code.starts_with("#[") || code.contains("r#unsafe") {
        return false;
    }
    let after = code.split("unsafe").nth(1).unwrap_or("").trim_start();
    after.starts_with('{')
        || after.starts_with("fn ")
        || after.starts_with("impl")
        || after.starts_with("trait ")
        || after.starts_with("extern")
}

pub(crate) fn collect_until_balanced(
    lines: &[StrippedLine],
    start: usize,
    max_lines: usize,
) -> (String, usize) {
    let mut joined = String::new();
    let mut depth = 0isize;
    let mut end_idx = start;
    for (offset, l) in lines.iter().enumerate().skip(start).take(max_lines) {
        end_idx = offset;
        joined.push(' ');
        joined.push_str(l.code.trim());
        depth += isize::try_from(l.code.matches('(').count()).unwrap_or(0);
        depth -= isize::try_from(l.code.matches(')').count()).unwrap_or(0);
        if depth <= 0 && l.code.contains(')') {
            break;
        }
    }
    (joined, end_idx)
}

/// Extracts exact lint identifiers inside `#[allow(...)]` or `#[expect(...)]`, ignoring `reason = ...`.
pub(crate) fn extract_attr_lint_tokens(stripped_span: &str) -> Vec<String> {
    let Some(open) = stripped_span.find('(') else {
        return Vec::new();
    };
    let Some(close) = stripped_span.rfind(')') else {
        return Vec::new();
    };
    if close <= open {
        return Vec::new();
    }
    stripped_span[open + 1..close]
        .split(',')
        .filter_map(|part| {
            let trimmed = part.trim();
            if trimmed.is_empty() || trimmed.contains('=') {
                return None;
            }
            let normalized: String = trimmed.split_whitespace().collect();
            if normalized.is_empty() {
                None
            } else {
                Some(normalized)
            }
        })
        .collect()
}

fn contains_broad_allow_group(stripped_span: &str) -> bool {
    extract_attr_lint_tokens(stripped_span)
        .iter()
        .any(|tok| BROAD_ALLOW_GROUPS.contains(&tok.as_str()))
}

/// Checks whether `.expect(...)` takes a panicking message argument, ignoring zero-arg
/// assertion builders (`.expect()`) and single-char parser combinators (`.expect(']')`).
pub(crate) fn has_panicking_expect_call(code: &str) -> bool {
    let needle = ".expect";
    let mut from = 0usize;
    while let Some(rel) = code[from..].find(needle) {
        let after = from + rel + needle.len();
        let rest = code[after..].trim_start();
        if let Some(after_paren) = rest.strip_prefix('(') {
            let inner = after_paren.trim_start();
            let is_zero_arg = inner.starts_with(')');
            let is_char_arg = inner.strip_prefix("''").is_some_and(|tail| {
                let t = tail.trim_start();
                t.starts_with(')') || t.starts_with(',')
            });
            if !is_zero_arg && !is_char_arg {
                return true;
            }
        }
        from += rel + 1;
    }
    false
}

pub(crate) fn collect_fn_signature(lines: &[StrippedLine], start: usize) -> Option<String> {
    let first = lines[start].code.trim();
    if !has_word(first, "fn") {
        return None;
    }
    let mut joined = String::new();
    for l in lines.iter().skip(start).take(10) {
        joined.push(' ');
        joined.push_str(l.code.trim());
        if l.code.contains('{') || l.code.contains(';') {
            break;
        }
    }
    Some(joined)
}

pub(crate) fn has_raw_bool_param(lines: &[StrippedLine], start: usize) -> bool {
    let Some(sig) = collect_fn_signature(lines, start) else {
        return false;
    };
    let Some(open) = sig.find('(') else {
        return false;
    };
    let mut depth = 0usize;
    let mut close = sig.len();
    for (idx, ch) in sig[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = open + idx;
                    break;
                }
            }
            _ => {}
        }
    }
    let params = &sig[open..close];
    params.contains(": bool") && has_word(params, "bool")
}

pub(crate) fn has_box_dyn_error_pub_api(lines: &[StrippedLine], start: usize) -> bool {
    let Some(sig) = collect_fn_signature(lines, start) else {
        return false;
    };
    has_word(&sig, "pub")
        && sig.contains("Box<")
        && has_word(&sig, "dyn")
        && (has_word(&sig, "Error") || sig.contains("std::error::Error"))
}

pub(crate) fn has_std_mutex_across_await(
    lines: &[StrippedLine],
    start: usize,
    full_code: &str,
) -> bool {
    let cur = &lines[start];
    if !cur.in_async_fn {
        return false;
    }
    let code = cur.code.as_str();
    let Some(lock_pos) = [".lock(", ".read(", ".write("]
        .iter()
        .filter_map(|pat| code.find(pat).map(|p| p + pat.len()))
        .min()
    else {
        return false;
    };
    if code.contains(".lock().await")
        || code.contains(".read().await")
        || code.contains(".write().await")
    {
        return false;
    }
    let file_uses_std_sync = code.contains("std::sync::Mutex")
        || code.contains("std::sync::RwLock")
        || full_code.contains("std::sync::Mutex")
        || full_code.contains("std::sync::RwLock")
        || full_code.contains("use std::sync::{");
    if !file_uses_std_sync {
        return false;
    }
    let mut scope_depth = 0isize;
    let first_tail = &code[lock_pos..];
    let rest_tails = lines
        .iter()
        .skip(start + 1)
        .take(60)
        .take_while(|l| l.in_async_fn)
        .map(|l| l.code.as_str());
    for segment in std::iter::once(first_tail).chain(rest_tails) {
        for (byte_i, ch) in segment.char_indices() {
            if segment[byte_i..].starts_with("drop(") {
                return false;
            }
            if segment[byte_i..].starts_with(".await") {
                return true;
            }
            if ch == '{' {
                scope_depth += 1;
            } else if ch == '}' {
                scope_depth -= 1;
                if scope_depth < 0 {
                    return false;
                }
            }
        }
    }
    false
}

pub(crate) fn is_silent_error_drop(lines: &[StrippedLine], start: usize) -> bool {
    let line_code = lines[start].code.as_str();
    let Some(pos) = line_code.find("let _ =") else {
        return false;
    };
    let mut stmt = String::from(&line_code[pos..]);
    if !stmt.contains(';') {
        for l in lines.iter().skip(start + 1).take(4) {
            stmt.push(' ');
            stmt.push_str(l.code.trim());
            if l.code.contains(';') {
                break;
            }
        }
    }
    if stmt.contains("?;")
        || stmt
            .trim_end()
            .trim_end_matches(';')
            .trim_end()
            .ends_with('?')
    {
        return false;
    }
    FALLIBLE_DROP_METHODS
        .iter()
        .any(|m| has_method_call(&stmt, m))
        || stmt.contains(".await")
}

pub(crate) fn is_unbounded_channel(code: &str) -> bool {
    if has_word(code, "unbounded_channel")
        && (code.contains("unbounded_channel(") || code.contains("unbounded_channel::"))
    {
        return true;
    }
    if code.contains("::unbounded(") {
        return true;
    }
    if let Some(pos) = code.find("mpsc::channel") {
        let rest = code[pos + "mpsc::channel".len()..].trim_start();
        let after_gen = if let Some(after) = rest.strip_prefix("::<") {
            after
                .split_once('>')
                .map_or("", |(_, tail)| tail.trim_start())
        } else {
            rest
        };
        return after_gen.starts_with("()");
    }
    false
}

pub(crate) fn has_sql_begin_deferred(raw_line: &str) -> bool {
    let mut in_quote = false;
    let mut escaped = false;
    let mut lit = String::new();
    for ch in raw_line.chars() {
        if in_quote {
            if escaped {
                lit.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                if literal_has_begin_deferred(&lit) {
                    return true;
                }
                lit.clear();
                in_quote = false;
            } else {
                lit.push(ch);
            }
        } else if ch == '"' {
            in_quote = true;
        }
    }
    false
}

fn literal_has_begin_deferred(lit: &str) -> bool {
    let upper = lit.to_ascii_uppercase();
    let mut words = upper.split_whitespace();
    while let Some(w) = words.next() {
        if w == "BEGIN" && words.next() == Some("DEFERRED") {
            return true;
        }
    }
    false
}

pub(crate) fn has_piped_drain(full_code: &str) -> bool {
    full_code.contains(".wait_with_output(")
        || full_code.contains(".stdout.take()")
        || full_code.contains(".stderr.take()")
        || full_code.contains("stdout.as_mut()")
        || full_code.contains("stderr.as_mut()")
        || full_code.contains("BufReader::new(stdout")
        || full_code.contains("BufReader::new(stderr")
        || full_code.contains("stdout.read_")
        || full_code.contains("stderr.read_")
}

fn join_rel(dir: &str, child: &str) -> String {
    if dir.is_empty() {
        child.to_string()
    } else {
        format!("{dir}/{child}")
    }
}

pub(crate) fn is_library_source(
    root: &Path,
    file: &ScannedFile,
    path_index: &BTreeSet<&str>,
) -> bool {
    if file.rel_path.ends_with("/src/main.rs")
        || file.rel_path == "src/main.rs"
        || file.rel_path.contains("/src/bin/")
        || file.rel_path.starts_with("src/bin/")
    {
        return false;
    }
    let mut rel_cur = file.rel_path.rsplit_once('/').map(|(d, _)| d);
    while let Some(dir_rel) = rel_cur {
        let cargo_rel = join_rel(dir_rel, "Cargo.toml");
        if path_index.contains(cargo_rel.as_str()) {
            let lib_rel = join_rel(dir_rel, "src/lib.rs");
            return path_index.contains(lib_rel.as_str()) || root.join(lib_rel).is_file();
        }
        rel_cur = if dir_rel.is_empty() {
            None
        } else {
            Some(dir_rel.rsplit_once('/').map_or("", |(p, _)| p))
        };
    }

    let mut cur = file.abs_path.parent();
    while let Some(dir) = cur {
        if dir.join("Cargo.toml").is_file() {
            return dir.join("src/lib.rs").is_file();
        }
        if dir == root {
            break;
        }
        cur = dir.parent();
    }
    false
}
