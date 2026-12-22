//! Directory-layer dependency boundary check for TypeScript/TSX modules (`TS_ARCH_BOUNDARY`).

use std::collections::BTreeSet;

use core_contract::types::{FileScope, Finding, Lang};
use core_scanner::alloc_util::LineIndex;
use core_scanner::walker::{ScannedFile, read_file_text};
use oxc_ast::ast::{ImportExpression, Statement};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use rayon::prelude::*;

use crate::ast::with_ts_allocator;
use crate::rules_catalog::build_ts_finding;

/// Checks `ts_layer_order` dependency direction across production TypeScript files.
#[must_use]
pub fn check_ts_arch_boundaries(files: &[ScannedFile], ts_layer_order: &[String]) -> Vec<Finding> {
    if ts_layer_order.len() < 2 {
        return Vec::new();
    }

    let prod_files: Vec<&ScannedFile> = files
        .iter()
        .filter(|f| {
            f.lang == Lang::TypeScript && !f.is_manifest && f.scope == FileScope::Production
        })
        .collect();
    if prod_files.is_empty() {
        return Vec::new();
    }

    let mut out: Vec<Finding> = prod_files
        .par_iter()
        .filter_map(|file| check_single_file(file, ts_layer_order))
        .flatten()
        .collect();
    out.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
    out
}

fn check_single_file(file: &ScannedFile, ts_layer_order: &[String]) -> Option<Vec<Finding>> {
    let (src_rank, src_layer) = resolve_path_layer(&file.rel_path, ts_layer_order)?;
    let raw = read_file_text(file)?;
    let raw_lines: Vec<&str> = raw.lines().collect();
    let specs = extract_import_specifiers(file, raw);

    let mut findings = Vec::new();
    let mut emitted_lines = BTreeSet::new();
    for (spec, line_no) in specs {
        let Some(target_rel) = resolve_specifier_rel(&file.rel_path, &spec) else {
            continue;
        };
        let Some((target_rank, target_layer)) = resolve_path_layer(&target_rel, ts_layer_order)
        else {
            continue;
        };
        if target_rank > src_rank && emitted_lines.insert(line_no) {
            let snip = raw_lines
                .get(line_no.saturating_sub(1))
                .copied()
                .unwrap_or("")
                .trim();
            let mut f = build_ts_finding("TS_ARCH_BOUNDARY", &file.rel_path, line_no, snip);
            f.what = format!(
                "TypeScript module in lower layer '{src_layer}' imports higher layer '{target_layer}' via '{spec}'."
            );
            findings.push(f);
        }
    }
    Some(findings)
}

fn resolve_path_layer<'a>(rel_path: &str, layers: &'a [String]) -> Option<(usize, &'a str)> {
    let parent = rel_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    if parent.is_empty() {
        return None;
    }
    for (rank, layer) in layers.iter().enumerate() {
        let pat = layer.trim().trim_matches('/');
        if pat.is_empty() {
            continue;
        }
        if pat.contains('/') {
            if parent == pat
                || parent.strip_prefix(pat).is_some_and(|r| r.starts_with('/'))
                || parent.strip_suffix(pat).is_some_and(|l| l.ends_with('/'))
                || parent.match_indices(pat).any(|(idx, _)| {
                    idx > 0
                        && parent.as_bytes().get(idx - 1) == Some(&b'/')
                        && parent.as_bytes().get(idx + pat.len()) == Some(&b'/')
                })
            {
                return Some((rank, layer.as_str()));
            }
        } else if parent.split('/').any(|seg| seg == pat) {
            return Some((rank, layer.as_str()));
        }
    }
    None
}

fn resolve_specifier_rel(src_rel: &str, spec: &str) -> Option<String> {
    if let Some(rest) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
        return normalize_posix_path(&format!("src/{}", rest.trim_start_matches('/')));
    }
    if !spec.starts_with("./") && !spec.starts_with("../") {
        return None;
    }
    let parent = src_rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    let combined = if parent.is_empty() {
        spec.to_string()
    } else {
        format!("{parent}/{spec}")
    };
    normalize_posix_path(&combined)
}

fn normalize_posix_path(raw: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 {
        Some(format!("{}/index.ts", parts[0]))
    } else {
        Some(parts.join("/"))
    }
}

fn extract_import_specifiers(file: &ScannedFile, raw: &str) -> Vec<(String, usize)> {
    let source_type = SourceType::from_path(&file.rel_path).unwrap_or_else(|_| SourceType::ts());
    with_ts_allocator(|allocator| {
        let ret = Parser::new(allocator, raw, source_type).parse();
        if ret.panicked || !ret.errors.is_empty() {
            return extract_specifiers_lexical(raw);
        }

        let mut collector = ImportCollector {
            lines: LineIndex::new(raw),
            found: Vec::new(),
        };
        collector.visit_program(&ret.program);
        collector.found
    })
}

struct ImportCollector {
    lines: LineIndex,
    found: Vec<(String, usize)>,
}

impl ImportCollector {
    fn line_of(&self, offset: u32) -> usize {
        self.lines.line_of(offset as usize)
    }
}

impl<'a> Visit<'a> for ImportCollector {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        match it {
            Statement::ImportDeclaration(decl) => {
                self.found
                    .push((decl.source.value.to_string(), self.line_of(decl.span.start)));
            }
            Statement::ExportNamedDeclaration(decl) => {
                if let Some(ref src) = decl.source {
                    self.found
                        .push((src.value.to_string(), self.line_of(decl.span.start)));
                }
            }
            Statement::ExportAllDeclaration(decl) => {
                self.found
                    .push((decl.source.value.to_string(), self.line_of(decl.span.start)));
            }
            _ => {}
        }
        walk::walk_statement(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        if let oxc_ast::ast::Expression::StringLiteral(s) = &it.source {
            self.found
                .push((s.value.to_string(), self.line_of(it.span().start)));
        }
        walk::walk_import_expression(self, it);
    }
}

fn extract_specifiers_lexical(raw: &str) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find(" from ") {
            let after = trimmed[pos + 6..].trim();
            if let Some(spec) = extract_quoted_head(after) {
                found.push((spec.to_string(), idx + 1));
            }
        }
    }
    found
}

fn extract_quoted_head(text: &str) -> Option<&str> {
    let mut chars = text.chars();
    let quote = chars.next().filter(|&c| c == '\'' || c == '"')?;
    let rest = chars.as_str();
    let end = rest.find(quote)?;
    Some(&rest[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_scanner::walker::new_scanned_file;

    #[test]
    fn enforces_lower_triangular_ts_layer_imports() {
        let layers = vec!["domain".to_string(), "app".to_string(), "ui".to_string()];
        let bad = new_scanned_file(
            "src/domain/user.ts".to_string(),
            "src/domain/user.ts".into(),
            Lang::TypeScript,
            FileScope::Production,
        );
        let good = new_scanned_file(
            "src/ui/page.tsx".to_string(),
            "src/ui/page.tsx".into(),
            Lang::TypeScript,
            FileScope::Production,
        );

        let dir = std::env::temp_dir().join(format!("deslop-ts-arch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/domain")).unwrap();
        std::fs::create_dir_all(dir.join("src/ui")).unwrap();

        let bad_disk = new_scanned_file(
            bad.rel_path.clone(),
            dir.join(&bad.rel_path),
            Lang::TypeScript,
            FileScope::Production,
        );
        let good_disk = new_scanned_file(
            good.rel_path.clone(),
            dir.join(&good.rel_path),
            Lang::TypeScript,
            FileScope::Production,
        );
        std::fs::write(
            &bad_disk.abs_path,
            "import { Button } from '../ui/button';\n",
        )
        .unwrap();
        std::fs::write(
            &good_disk.abs_path,
            "import type { User } from '@/domain/user';\n",
        )
        .unwrap();

        let hits = check_ts_arch_boundaries(&[bad_disk, good_disk], &layers);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rule_id, "TS_ARCH_BOUNDARY");
        assert_eq!(hits[0].file, "src/domain/user.ts");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
