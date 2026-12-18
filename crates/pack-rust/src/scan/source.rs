//! Static D0 scanner for all Rust `.rs` source rules and production escape-hatch metrics.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

use core_contract::types::{CodeAssumptions, FileScope, Finding, Lang};
use core_runner::pack::PackScan;
use core_scanner::walker::{ScannedFile, read_file_text};
use rayon::prelude::*;

use super::checks::{
    check_unsafe_and_lint_attrs, has_box_dyn_error_pub_api, has_piped_drain, has_raw_bool_param,
    has_sql_begin_deferred, has_std_mutex_across_await, has_unsafe_token, is_library_source,
    is_silent_error_drop, is_unbounded_channel, missing_mod_target,
};
use super::idioms::{
    has_borrowed_owned_param, has_deny_warnings_attr, has_mem_forget, has_poison_into_inner,
    has_unjustified_ignore_test, is_blocking_call, is_non_prelude_glob_import,
};
use crate::ast::async_rules::collect_async_findings;
use crate::ast::regex_cache::collect_uncached_regex_findings;
use crate::ast::regions::strip_rust_with_parsed_ast;
use crate::ast::rules::collect_ast_signature_findings;
use crate::rules_catalog::make_finding;
use crate::strip::{StrippedLine, has_macro_call, has_method_call, has_word};

const CLONE_DENSITY_THRESHOLD: usize = 8;

/// Scans all discovered `.rs` files in `files` in a single pass, returning both
/// D0 rule findings and production escape-hatch metrics (`PackScan`).
#[must_use]
pub fn scan_rust_sources(root: &Path, files: &[ScannedFile]) -> PackScan {
    let path_index: BTreeSet<&str> = files.iter().map(|f| f.rel_path.as_str()).collect();
    let rust_files: Vec<&ScannedFile> = files
        .iter()
        .filter(|f| f.lang == Lang::Rust && !f.is_manifest)
        .collect();

    rust_files
        .par_iter()
        .map(|file| scan_single_rust_file(root, file, &path_index))
        .reduce(PackScan::default, merge_pack_scans)
}

fn merge_pack_scans(mut a: PackScan, b: PackScan) -> PackScan {
    a.findings.extend(b.findings);
    a.assumptions = merge_assumptions(a.assumptions, b.assumptions);
    a
}

fn count_stripped_assumptions(stripped: &[StrippedLine]) -> CodeAssumptions {
    let mut assumptions = CodeAssumptions::default();
    for line in stripped {
        if line.in_test {
            continue;
        }
        let trimmed = line.code.trim();
        if trimmed.starts_with("#[allow(") || trimmed.starts_with("#![allow(") {
            assumptions.allow_attributes += 1;
        }
        if has_unsafe_token(trimmed) {
            assumptions.unsafe_blocks += 1;
        }
        if has_word(trimmed, "extern") && trimmed.contains('"') {
            assumptions.ffi_externs += 1;
        }
        if has_macro_call(trimmed, "asm")
            || has_macro_call(trimmed, "naked_asm")
            || has_macro_call(trimmed, "global_asm")
        {
            assumptions.inline_asm += 1;
        }
    }
    assumptions
}

fn merge_assumptions(mut a: CodeAssumptions, b: CodeAssumptions) -> CodeAssumptions {
    a.allow_attributes = a.allow_attributes.saturating_add(b.allow_attributes);
    a.unsafe_blocks = a.unsafe_blocks.saturating_add(b.unsafe_blocks);
    a.ffi_externs = a.ffi_externs.saturating_add(b.ffi_externs);
    a.inline_asm = a.inline_asm.saturating_add(b.inline_asm);
    a
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CrateKind {
    Library,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseMode {
    Ast,
    Lexical,
}

struct FileScanMeta<'a> {
    file: &'a ScannedFile,
    path_index: &'a BTreeSet<&'a str>,
    crate_kind: CrateKind,
    parse_mode: ParseMode,
    stripped: &'a [StrippedLine],
    full_code_cell: OnceLock<String>,
}

impl FileScanMeta<'_> {
    fn full_code(&self) -> &str {
        self.full_code_cell.get_or_init(|| {
            let mut out = String::new();
            for l in self.stripped {
                if !l.in_test {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&l.code);
                }
            }
            out
        })
    }
}

#[derive(Default)]
struct FileScanAccum {
    clone_count: usize,
    piped_line: Option<(usize, String)>,
    deflate_line: Option<(usize, String)>,
}

fn scan_single_rust_file(root: &Path, file: &ScannedFile, path_index: &BTreeSet<&str>) -> PackScan {
    let Some(raw) = read_file_text(file) else {
        return PackScan::default();
    };
    let raw_lines: Vec<&str> = raw.lines().collect();
    let parsed = syn::parse_file(raw).ok();
    let stripped = strip_rust_with_parsed_ast(raw, parsed.as_ref());
    let mut findings = Vec::new();

    if let Some(ast_file) = &parsed {
        collect_ast_signature_findings(file, &raw_lines, &stripped, ast_file, &mut findings);
    } else if file.scope.is_production_code() {
        collect_lexical_signature_findings(file, &raw_lines, &stripped, &mut findings);
    }

    let is_prod = file.scope == FileScope::Production;
    let assumptions = if is_prod {
        count_stripped_assumptions(&stripped)
    } else {
        CodeAssumptions::default()
    };
    let crate_kind = if is_prod && is_library_source(root, file, path_index) {
        CrateKind::Library
    } else {
        CrateKind::Other
    };

    let meta = FileScanMeta {
        file,
        path_index,
        crate_kind,
        parse_mode: if parsed.is_some() {
            ParseMode::Ast
        } else {
            ParseMode::Lexical
        },
        stripped: &stripped,
        full_code_cell: OnceLock::new(),
    };

    if let Some(ast_file) = &parsed {
        if raw.contains("async") || raw.contains("std::sync::") {
            let async_hint = if raw.contains("std::sync::") || raw.contains("use std::") {
                meta.full_code()
            } else {
                ""
            };
            collect_async_findings(
                file,
                &raw_lines,
                &stripped,
                ast_file,
                async_hint,
                &mut findings,
            );
        }
        if raw.contains("Regex::new(") {
            collect_uncached_regex_findings(file, &raw_lines, &stripped, ast_file, &mut findings);
        }
    }

    let mut accum = FileScanAccum::default();

    for (idx, line) in stripped.iter().enumerate() {
        let raw_line = raw_lines.get(idx).copied().unwrap_or("").trim();
        check_unsafe_and_lint_attrs(file, &raw_lines, &stripped, idx, &mut findings);
        if has_unjustified_ignore_test(raw_line, line.code.as_str()) {
            findings.push(make_finding(
                "RUST_UNJUSTIFIED_IGNORE_TEST",
                file,
                idx + 1,
                raw_line,
            ));
        }
        if line.in_test || !file.scope.is_production_code() {
            continue;
        }
        scan_idiom_and_panic_line(&meta, &stripped, idx, raw_line, &mut findings);
        scan_resource_and_module_line(&meta, &stripped, idx, raw_line, &mut accum, &mut findings);
        if is_prod {
            accum.clone_count += line.code.matches(".clone()").count();
        }
    }

    append_file_level_findings(&meta, &accum, &mut findings);
    PackScan {
        findings,
        assumptions,
    }
}

fn collect_lexical_signature_findings(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    findings: &mut Vec<Finding>,
) {
    for (idx, line) in stripped.iter().enumerate() {
        if line.in_test {
            continue;
        }
        let line_no = idx + 1;
        let raw_line = raw_lines.get(idx).copied().unwrap_or("").trim();
        if has_borrowed_owned_param(stripped, idx) {
            findings.push(make_finding(
                "RUST_BORROWED_OWNED_PARAM",
                file,
                line_no,
                raw_line,
            ));
        }
        if has_raw_bool_param(stripped, idx) {
            findings.push(make_finding("RUST_RAW_BOOL_PARAM", file, line_no, raw_line));
        }
        if has_box_dyn_error_pub_api(stripped, idx) {
            findings.push(make_finding(
                "RUST_BOX_DYN_ERROR_API",
                file,
                line_no,
                raw_line,
            ));
        }
    }
}

fn scan_idiom_and_panic_line(
    meta: &FileScanMeta<'_>,
    stripped: &[StrippedLine],
    idx: usize,
    raw_line: &str,
    findings: &mut Vec<Finding>,
) {
    let file = meta.file;
    let is_prod = file.scope == FileScope::Production;
    let line = &stripped[idx];
    let code = line.code.as_str();
    let line_no = idx + 1;

    if has_deny_warnings_attr(code) {
        findings.push(make_finding(
            "RUST_DENY_WARNINGS_IN_SRC",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_prod && is_non_prelude_glob_import(code) {
        findings.push(make_finding("RUST_GLOB_IMPORT", file, line_no, raw_line));
    }
    if has_poison_into_inner(stripped, idx) {
        findings.push(make_finding(
            "RUST_POISON_INTO_INNER",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_prod && has_mem_forget(code) {
        findings.push(make_finding("RUST_MEM_FORGET", file, line_no, raw_line));
    }
    if is_prod && (has_method_call(code, "unwrap") || has_method_call(code, "expect")) {
        let rule_id = if line.in_drop_impl {
            "RUST_DROP_PANIC"
        } else {
            "RUST_PROD_UNWRAP"
        };
        findings.push(make_finding(rule_id, file, line_no, raw_line));
    }
    if has_macro_call(code, "dbg") || has_macro_call(code, "todo") {
        findings.push(make_finding("RUST_DBG_OR_TODO", file, line_no, raw_line));
    }
    if is_prod
        && (has_macro_call(code, "panic")
            || has_macro_call(code, "unimplemented")
            || has_macro_call(code, "unreachable"))
    {
        let rule_id = if line.in_drop_impl {
            "RUST_DROP_PANIC"
        } else {
            "RUST_PROD_PANIC"
        };
        findings.push(make_finding(rule_id, file, line_no, raw_line));
    }
    if meta.crate_kind == CrateKind::Library
        && (has_macro_call(code, "println") || has_macro_call(code, "eprintln"))
    {
        findings.push(make_finding("RUST_PRINTLN_IN_LIB", file, line_no, raw_line));
    }
    if meta.parse_mode == ParseMode::Lexical
        && line.in_async_fn
        && has_std_mutex_across_await(stripped, idx, meta.full_code())
    {
        findings.push(make_finding(
            "RUST_MUTEX_ACROSS_AWAIT",
            file,
            line_no,
            raw_line,
        ));
    }
    if meta.parse_mode == ParseMode::Lexical
        && line.in_async_fn
        && is_blocking_call(code, meta.full_code())
    {
        findings.push(make_finding(
            "RUST_BLOCKING_IN_ASYNC",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_silent_error_drop(stripped, idx) {
        findings.push(make_finding(
            "RUST_SILENT_ERROR_DROP",
            file,
            line_no,
            raw_line,
        ));
    }
}

fn scan_resource_and_module_line(
    meta: &FileScanMeta<'_>,
    stripped: &[StrippedLine],
    idx: usize,
    raw_line: &str,
    accum: &mut FileScanAccum,
    findings: &mut Vec<Finding>,
) {
    let file = meta.file;
    let is_prod = file.scope == FileScope::Production;
    let code = stripped[idx].code.as_str();
    let trimmed = code.trim();
    let line_no = idx + 1;

    if code.contains("mem::transmute") {
        findings.push(make_finding("RUST_TRANSMUTE", file, line_no, raw_line));
    }
    if is_unbounded_channel(code) {
        findings.push(make_finding(
            "RUST_UNBOUNDED_CHANNEL",
            file,
            line_no,
            raw_line,
        ));
    }
    if code.contains("Stdio::piped(") && !code.contains(".stdin(") && accum.piped_line.is_none() {
        accum.piped_line = Some((line_no, raw_line.to_string()));
    }
    if code.contains("DeflateDecoder::new") && accum.deflate_line.is_none() {
        accum.deflate_line = Some((line_no, raw_line.to_string()));
    }
    if (has_method_call(code, "transaction")
        && !code.contains(".await")
        && meta.full_code().contains("rusqlite"))
        || has_sql_begin_deferred(raw_line)
    {
        findings.push(make_finding(
            "RUST_SQLITE_DEFERRED_TX",
            file,
            line_no,
            raw_line,
        ));
    }
    if meta.parse_mode == ParseMode::Lexical
        && code.contains("Regex::new(")
        && !raw_line.contains("OnceLock")
        && !raw_line.contains("LazyLock")
        && !trimmed.starts_with("static ")
    {
        findings.push(make_finding("RUST_UNCACHED_REGEX", file, line_no, raw_line));
    }
    if trimmed.starts_with("pub use ")
        && trimmed.contains("::*;")
        && !trimmed.contains("self::*")
        && !trimmed.contains("super::*")
    {
        findings.push(make_finding(
            "RUST_WILDCARD_REEXPORT",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_prod && let Some(mod_name) = missing_mod_target(stripped, idx, file, meta.path_index) {
        let mut f = make_finding("RUST_MISSING_MOD_FILE", file, line_no, raw_line);
        f.what = format!(
            "Out-of-line `mod {mod_name};` in '{}' has no matching '{mod_name}.rs' or '{mod_name}/mod.rs'.",
            file.rel_path
        );
        findings.push(f);
    }
}

fn append_file_level_findings(
    meta: &FileScanMeta<'_>,
    accum: &FileScanAccum,
    findings: &mut Vec<Finding>,
) {
    let file = meta.file;
    if let Some((line_no, snip)) = &accum.piped_line {
        let full = meta.full_code();
        if full.contains(".spawn(") && !has_piped_drain(full) {
            findings.push(make_finding(
                "RUST_UNREAD_PIPED_STDIO",
                file,
                *line_no,
                snip,
            ));
        }
    }
    if let Some((line_no, snip)) = &accum.deflate_line {
        let full = meta.full_code();
        if full.contains(".read_to_end(") && !full.contains(".take(") {
            findings.push(make_finding("RUST_UNBOUNDED_DEFLATE", file, *line_no, snip));
        }
    }
    if file.scope == FileScope::Production && accum.clone_count >= CLONE_DENSITY_THRESHOLD {
        let mut f = make_finding(
            "RUST_CLONE_DENSITY",
            file,
            1,
            &format!("{} .clone() calls", accum.clone_count),
        );
        f.what = format!(
            "File '{}' has {} `.clone()` calls (threshold: {CLONE_DENSITY_THRESHOLD}).",
            file.rel_path, accum.clone_count
        );
        findings.push(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_scanner::walker::new_scanned_file;

    #[test]
    fn falls_back_to_lexical_signature_rules_when_syntax_is_invalid() {
        let broken = "pub fn broken(s: &String, force: bool) -> Result<(), Box<dyn Error>> {\n    let unfinished = (\n";
        let file = new_scanned_file(
            "src/lib.rs".to_string(),
            "src/lib.rs".into(),
            Lang::Rust,
            FileScope::Production,
        );
        let raw_lines: Vec<&str> = broken.lines().collect();
        let stripped = strip_rust_with_parsed_ast(broken, None);
        let mut findings = Vec::new();
        collect_lexical_signature_findings(&file, &raw_lines, &stripped, &mut findings);
        assert_eq!(findings.len(), 3);
        assert!(findings.iter().all(|f| f.line == 1));
    }
}
