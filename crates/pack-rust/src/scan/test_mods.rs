//! Out-of-line `#[cfg(test)] mod ...;` propagation and `LazyLock`/`OnceLock` static init detection.

use std::collections::BTreeSet;

use core_ratchet::reason::validate_reason;
use core_scanner::rules::extract_reason_attr;
use core_scanner::walker::{ScannedFile, read_file_text};

use crate::strip::{StrippedLine, has_method_call, has_word};

/// Collects relative file paths and directory prefixes referenced exclusively via
/// out-of-line `#[cfg(test)] mod <name>;` declarations across `rust_files`.
#[must_use]
pub(crate) fn collect_cfg_test_module_paths(rust_files: &[&ScannedFile]) -> BTreeSet<String> {
    let mut test_paths = BTreeSet::new();
    for file in rust_files {
        let Some(raw) = read_file_text(file) else {
            continue;
        };
        if !raw.contains("cfg(") || !raw.contains("mod ") {
            continue;
        }
        let lines: Vec<&str> = raw.lines().collect();
        let file_stem = file
            .abs_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let rel_parent = file.rel_path.rsplit_once('/').map_or("", |(d, _)| d);
        let is_crate_root = matches!(file_stem, "lib" | "main" | "mod")
            || file.rel_path.contains("/src/bin/")
            || file.rel_path.starts_with("src/bin/")
            || lines.iter().any(|l| l.contains("fn main("));
        let rel_base = if is_crate_root {
            rel_parent.to_string()
        } else if rel_parent.is_empty() {
            file_stem.to_string()
        } else {
            format!("{rel_parent}/{file_stem}")
        };

        for (idx, raw_line) in lines.iter().enumerate() {
            let trimmed = raw_line.trim();
            let Some(mod_name) = parse_out_of_line_mod_name(trimmed) else {
                continue;
            };
            if !has_preceding_cfg_test_attr(&lines, idx) {
                continue;
            }
            if let Some(explicit_path) = extract_preceding_path_attr(&lines, idx) {
                let target = join_rel(rel_parent, &explicit_path);
                test_paths.insert(target);
            } else {
                test_paths.insert(join_rel(&rel_base, &format!("{mod_name}.rs")));
                test_paths.insert(join_rel(&rel_base, &format!("{mod_name}/")));
            }
        }
    }
    test_paths
}

/// Returns `true` when `rel_path` is a child file of an out-of-line `#[cfg(test)] mod ...;`
/// or an explicit test-support module under `src/` (e.g. `test_support.rs`, `test_utils.rs`, `testing/`).
#[must_use]
pub(crate) fn is_cfg_test_or_support_file(
    rel_path: &str,
    cfg_test_paths: &BTreeSet<String>,
) -> bool {
    if cfg_test_paths.contains(rel_path)
        || cfg_test_paths
            .iter()
            .any(|p| p.ends_with('/') && rel_path.starts_with(p.as_str()))
    {
        return true;
    }
    let file_name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    file_name.starts_with("test_")
        || file_name.ends_with("_test_support.rs")
        || file_name.ends_with("_testing.rs")
        || rel_path.contains("/test_support/")
        || rel_path.contains("/test_utils/")
        || rel_path.contains("/testing/")
}

/// Returns `true` when `idx` sits inside a `static` `LazyLock::new(...)`,
/// `OnceLock::get_or_init(...)`, or `lazy_static!` compile-time constant initializer.
#[must_use]
pub(crate) fn is_lazy_static_init_line(stripped: &[StrippedLine], idx: usize) -> bool {
    let cur = stripped[idx].code.as_str();
    if cur.contains("LazyLock::new(")
        || cur.contains("OnceLock")
        || cur.contains("OnceCell")
        || cur.contains("lazy_static!")
    {
        return true;
    }
    let start = idx.saturating_sub(12);
    for prev in stripped[start..idx].iter().rev() {
        let t = prev.code.trim();
        if t.contains("LazyLock::new(")
            || t.contains("lazy_static!")
            || (t.contains("static ") && (t.contains("LazyLock") || t.contains("OnceLock")))
        {
            return true;
        }
        if t.ends_with(';') && !t.contains("let ") {
            break;
        }
    }
    false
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

fn has_panicking_expect_call(code: &str) -> bool {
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

/// Target clippy lint checked by `has_justified_expect_attr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpectAttrTarget {
    Unwrap,
    Expect,
    BothUnwrapExpect,
    DisallowedMethods,
}

/// Classifies panicking `.unwrap()` / `.expect(...)` calls on a stripped line.
#[must_use]
pub(crate) fn classify_panic_call(code: &str) -> Option<ExpectAttrTarget> {
    match (
        has_method_call(code, "unwrap"),
        has_panicking_expect_call(code),
    ) {
        (true, true) => Some(ExpectAttrTarget::BothUnwrapExpect),
        (true, false) => Some(ExpectAttrTarget::Unwrap),
        (false, true) => Some(ExpectAttrTarget::Expect),
        (false, false) => None,
    }
}

/// Returns `true` when line `idx` is explicitly justified by a scoped `#[expect(..., reason = "...")]`
/// with a non-trivial reason (passing `validate_reason`), either directly on the statement/block
/// or on its enclosing function signature.
#[must_use]
pub(crate) fn has_justified_expect_attr(
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    idx: usize,
    target: ExpectAttrTarget,
) -> bool {
    let mut crossed_stmt_end = false;
    let start = idx.saturating_sub(16);
    for cur in (start..idx).rev() {
        let trimmed = stripped[cur].code.trim();
        if trimmed.starts_with('}') {
            break;
        }
        if trimmed.starts_with("#[expect(") {
            let (stripped_span, end_idx) = collect_until_balanced(stripped, cur, 16);
            if end_idx >= idx {
                continue;
            }
            let applies =
                !crossed_stmt_end || is_item_attr_for_enclosing_fn(stripped, end_idx, idx);
            if !applies {
                continue;
            }
            let tokens = extract_attr_lint_tokens(&stripped_span);
            let lint_matches = match target {
                ExpectAttrTarget::Unwrap => tokens.iter().any(|t| t == "clippy::unwrap_used"),
                ExpectAttrTarget::Expect => tokens.iter().any(|t| t == "clippy::expect_used"),
                ExpectAttrTarget::BothUnwrapExpect => {
                    tokens.iter().any(|t| t == "clippy::unwrap_used")
                        && tokens.iter().any(|t| t == "clippy::expect_used")
                }
                ExpectAttrTarget::DisallowedMethods => {
                    tokens.iter().any(|t| t == "clippy::disallowed_methods")
                }
            };
            if lint_matches {
                let raw_span = raw_lines[cur..=end_idx].join(" ");
                if let Some(reason) = extract_reason_attr(&raw_span)
                    && validate_reason(&reason).is_ok()
                {
                    return true;
                }
            }
            continue;
        }
        if trimmed.ends_with(';') {
            crossed_stmt_end = true;
        }
    }
    false
}

fn is_item_attr_for_enclosing_fn(stripped: &[StrippedLine], attr_end: usize, idx: usize) -> bool {
    for line in &stripped[attr_end + 1..idx] {
        let t = line.code.trim();
        if t.is_empty() || t.starts_with("#[") {
            continue;
        }
        return has_word(t, "fn");
    }
    false
}

fn parse_out_of_line_mod_name(trimmed: &str) -> Option<&str> {
    let after_vis = trimmed
        .strip_prefix("pub(crate) ")
        .or_else(|| trimmed.strip_prefix("pub(super) "))
        .or_else(|| trimmed.strip_prefix("pub "))
        .unwrap_or(trimmed);
    let after_mod = after_vis.strip_prefix("mod ")?.trim();
    let name = after_mod.strip_suffix(';')?.trim();
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Some(name)
    } else {
        None
    }
}

fn has_preceding_cfg_test_attr(lines: &[&str], idx: usize) -> bool {
    let cur = lines[idx].trim();
    if is_cfg_test_attr_text(cur) {
        return true;
    }
    let mut cur_idx = idx;
    while cur_idx > 0 {
        cur_idx -= 1;
        let t = lines[cur_idx].trim();
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        if t.starts_with("#[") {
            if is_cfg_test_attr_text(t) {
                return true;
            }
            continue;
        }
        break;
    }
    false
}

fn is_cfg_test_attr_text(text: &str) -> bool {
    text.contains("#[cfg(test)]")
        || text.contains("#[cfg(all(test,")
        || text.contains("#[cfg(any(test,")
}

fn extract_preceding_path_attr(lines: &[&str], idx: usize) -> Option<String> {
    let mut cur_idx = idx;
    while cur_idx > 0 {
        cur_idx -= 1;
        let t = lines[cur_idx].trim();
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        if t.starts_with("#[") {
            if let Some(pos) = t.find("path")
                && let Some(eq_rest) = t[pos..].split_once('=')
                && let Some(first_q) = eq_rest.1.find('"')
                && let Some(end_q) = eq_rest.1[first_q + 1..].find('"')
            {
                return Some(eq_rest.1[first_q + 1..first_q + 1 + end_q].to_string());
            }
            continue;
        }
        break;
    }
    None
}

fn join_rel(dir: &str, child: &str) -> String {
    let clean_child = child.trim_start_matches("./");
    if dir.is_empty() {
        clean_child.to_string()
    } else {
        format!("{dir}/{clean_child}")
    }
}

pub(crate) fn extract_safety_justification(raw_lines: &[&str], idx: usize) -> Option<String> {
    let raw = raw_lines.get(idx).copied().unwrap_or("").trim();
    if let Some(pos) = raw.find("SAFETY:") {
        return Some(raw[pos + "SAFETY:".len()..].trim().to_string());
    }
    let mut comment_lines: Vec<&str> = Vec::new();
    let mut cur = idx;
    while cur > 0 {
        cur -= 1;
        let prev = raw_lines[cur].trim();
        if prev.is_empty() || prev.starts_with("#[") {
            continue;
        }
        if prev.starts_with("//") {
            comment_lines.push(prev);
            continue;
        }
        break;
    }
    comment_lines.reverse();
    for (i, line) in comment_lines.iter().enumerate() {
        if let Some(pos) = line.find("SAFETY:") {
            let mut text = line[pos + "SAFETY:".len()..].trim().to_string();
            if text.is_empty()
                && let Some(next) = comment_lines.get(i + 1)
            {
                text = next.trim_start_matches('/').trim().to_string();
            }
            return Some(text);
        }
    }
    for (i, line) in comment_lines.iter().enumerate() {
        let Some(doc) = line
            .strip_prefix("///")
            .or_else(|| line.strip_prefix("//!"))
        else {
            continue;
        };
        let heading = doc.trim().trim_start_matches('#').trim();
        if doc.trim().starts_with('#') && heading.eq_ignore_ascii_case("safety") {
            let mut body = Vec::new();
            for next in &comment_lines[i + 1..] {
                let Some(next_doc) = next
                    .strip_prefix("///")
                    .or_else(|| next.strip_prefix("//!"))
                else {
                    break;
                };
                let t = next_doc.trim();
                if t.starts_with('#') {
                    break;
                }
                if !t.is_empty() {
                    body.push(t);
                }
            }
            return Some(body.join(" "));
        }
    }
    None
}

fn has_preceding_path_attr(lines: &[StrippedLine], idx: usize) -> bool {
    if lines[idx].code.contains("#[path") {
        return true;
    }
    let mut cur = idx;
    while cur > 0 {
        cur -= 1;
        let t = lines[cur].code.trim();
        if t.is_empty() {
            continue;
        }
        if t.contains("#[path") {
            return true;
        }
        if t.starts_with("#[") || t.ends_with(']') {
            continue;
        }
        break;
    }
    false
}

pub(crate) fn missing_mod_target(
    lines: &[StrippedLine],
    idx: usize,
    file: &ScannedFile,
    path_index: &BTreeSet<&str>,
) -> Option<String> {
    let trimmed = lines[idx].code.trim();
    if has_preceding_path_attr(lines, idx) {
        return None;
    }
    let after_vis = trimmed
        .strip_prefix("pub(crate) ")
        .or_else(|| trimmed.strip_prefix("pub(super) "))
        .or_else(|| trimmed.strip_prefix("pub "))
        .unwrap_or(trimmed);
    let after_mod = after_vis.strip_prefix("mod ")?.trim();
    let name = after_mod.strip_suffix(';')?.trim();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let parent = file.abs_path.parent()?;
    let file_stem = file.abs_path.file_stem()?.to_str()?;
    let rel_parent = file.rel_path.rsplit_once('/').map_or("", |(d, _)| d);
    let is_crate_root = matches!(file_stem, "lib" | "main" | "mod")
        || file.rel_path.contains("/src/bin/")
        || file.rel_path.starts_with("src/bin/")
        || lines.iter().any(|l| l.code.contains("fn main("));
    let rel_base = if is_crate_root {
        rel_parent.to_string()
    } else {
        join_rel(rel_parent, file_stem)
    };
    let rel_rs = join_rel(&rel_base, &format!("{name}.rs"));
    let rel_mod = join_rel(&rel_base, &format!("{name}/mod.rs"));
    if path_index.contains(rel_rs.as_str()) || path_index.contains(rel_mod.as_str()) {
        return None;
    }

    let search_base = if is_crate_root {
        parent.to_path_buf()
    } else {
        parent.join(file_stem)
    };
    if search_base.join(format!("{name}.rs")).is_file()
        || search_base.join(name).join("mod.rs").is_file()
    {
        return None;
    }
    if is_crate_root && !matches!(file_stem, "lib" | "main" | "mod") {
        let nested_rel = join_rel(&join_rel(rel_parent, file_stem), &format!("{name}.rs"));
        let nested_mod = join_rel(&join_rel(rel_parent, file_stem), &format!("{name}/mod.rs"));
        if path_index.contains(nested_rel.as_str())
            || path_index.contains(nested_mod.as_str())
            || parent.join(file_stem).join(format!("{name}.rs")).is_file()
            || parent.join(file_stem).join(name).join("mod.rs").is_file()
        {
            return None;
        }
    }
    Some(name.to_string())
}
