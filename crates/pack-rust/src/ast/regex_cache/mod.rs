//! AST-backed `RUST_UNCACHED_REGEX` check handling multi-line `LazyLock`/`OnceLock`
//! initializers, typed local regex caches, private helper functions/methods invoked
//! strictly from cached static initializers, and higher-order function references.

mod call_graph;

use std::collections::BTreeSet;

use core_contract::types::{FileScope, Finding};
use core_scanner::walker::ScannedFile;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Expr, ExprCall, ExprMethodCall, File, ImplItemFn, Item, ItemFn, ItemMacro, ItemStatic, Macro,
    PathArguments, Stmt, Type,
};

use self::call_graph::{
    compute_lazy_only_private_helpers, is_lazy_cache_method, is_lazy_init_call,
    is_lazy_or_once_static,
};
use crate::ast::macro_descent::{
    MAX_MACRO_DEPTH, is_macro_definition, parse_macro_body, visit_item_macro_body,
    visit_parsed_macro_body,
};
use crate::ast::regions::{has_test_attr, item_attrs};
use crate::rules_catalog::make_finding;
use crate::strip::StrippedLine;

pub(crate) fn collect_uncached_regex_findings(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    parsed: &File,
    findings: &mut Vec<Finding>,
) {
    if file.scope != FileScope::Production {
        return;
    }
    let safe_private_fns = compute_lazy_only_private_helpers(parsed);
    let mut visitor = RegexVisitor {
        file,
        raw_lines,
        stripped,
        safe_private_fns,
        safe_scope_depth: 0,
        macro_depth: 0,
        findings,
    };
    visitor.visit_file(parsed);
}

struct RegexVisitor<'a> {
    file: &'a ScannedFile,
    raw_lines: &'a [&'a str],
    stripped: &'a [StrippedLine],
    safe_private_fns: BTreeSet<String>,
    safe_scope_depth: usize,
    macro_depth: u8,
    findings: &'a mut Vec<Finding>,
}

impl<'ast> Visit<'ast> for RegexVisitor<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if has_test_attr(item_attrs(item)) {
            return;
        }
        visit::visit_item(self, item);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        if is_lazy_or_once_static(node) {
            self.safe_scope_depth += 1;
            visit::visit_item_static(self, node);
            self.safe_scope_depth -= 1;
        } else {
            visit::visit_item_static(self, node);
        }
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        let is_safe = self.safe_private_fns.contains(&node.sig.ident.to_string())
            || block_has_regex_cache_static(&node.block);
        if is_safe {
            self.safe_scope_depth += 1;
            visit::visit_item_fn(self, node);
            self.safe_scope_depth -= 1;
        } else {
            visit::visit_item_fn(self, node);
        }
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        let is_safe = self.safe_private_fns.contains(&node.sig.ident.to_string())
            || block_has_regex_cache_static(&node.block);
        if is_safe {
            self.safe_scope_depth += 1;
            visit::visit_impl_item_fn(self, node);
            self.safe_scope_depth -= 1;
        } else {
            visit::visit_impl_item_fn(self, node);
        }
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if is_lazy_init_call(node) {
            self.safe_scope_depth += 1;
            visit::visit_expr_call(self, node);
            self.safe_scope_depth -= 1;
            return;
        }
        if self.safe_scope_depth == 0
            && is_regex_new_call(&node.func)
            && has_static_regex_pattern_arg(node)
        {
            let line_no = node.span().start().line;
            if !self
                .stripped
                .get(line_no.saturating_sub(1))
                .is_some_and(|l| l.in_test)
            {
                let raw_line = self
                    .raw_lines
                    .get(line_no.saturating_sub(1))
                    .copied()
                    .unwrap_or("")
                    .trim();
                self.findings.push(make_finding(
                    "RUST_UNCACHED_REGEX",
                    self.file,
                    line_no,
                    raw_line,
                ));
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        let m = node.method.to_string();
        if is_lazy_cache_method(&m) {
            self.visit_expr(&node.receiver);
            self.safe_scope_depth += 1;
            for arg in &node.args {
                self.visit_expr(arg);
            }
            self.safe_scope_depth -= 1;
        } else {
            visit::visit_expr_method_call(self, node);
        }
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        visit_item_macro_body(self, node);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        if self.macro_depth >= MAX_MACRO_DEPTH || is_macro_definition(node) {
            return;
        }
        if let Some(body) = parse_macro_body(node) {
            self.macro_depth += 1;
            visit_parsed_macro_body(self, &body);
            self.macro_depth -= 1;
        }
    }
}

fn has_static_regex_pattern_arg(call: &ExprCall) -> bool {
    let Some(first_arg) = call.args.first() else {
        return false;
    };
    is_static_str_expr(first_arg)
}

fn is_static_str_expr(mut expr: &Expr) -> bool {
    loop {
        match expr {
            Expr::Group(g) => expr = &g.expr,
            Expr::Paren(p) => expr = &p.expr,
            Expr::Reference(r) => expr = &r.expr,
            Expr::Lit(lit) => return matches!(lit.lit, syn::Lit::Str(_)),
            Expr::Macro(mac) => {
                return mac
                    .mac
                    .path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "concat");
            }
            _ => return false,
        }
    }
}

fn block_has_regex_cache_static(block: &syn::Block) -> bool {
    block.stmts.iter().any(|stmt| {
        if let Stmt::Item(Item::Static(st)) = stmt {
            is_lazy_or_once_static(st) && type_mentions_regex(&st.ty)
        } else {
            false
        }
    })
}

fn type_mentions_regex(ty: &Type) -> bool {
    match ty {
        Type::Path(tp) => tp.path.segments.iter().any(|seg| {
            let id = seg.ident.to_string();
            if id == "Regex" || id == "RegexSet" {
                return true;
            }
            match &seg.arguments {
                PathArguments::AngleBracketed(ab) => ab.args.iter().any(|arg| {
                    matches!(arg, syn::GenericArgument::Type(inner) if type_mentions_regex(inner))
                }),
                PathArguments::Parenthesized(p) => {
                    p.inputs.iter().any(|arg| type_mentions_regex(&arg.ty))
                        || matches!(&p.output, syn::ReturnType::Type(_, out) if type_mentions_regex(out))
                }
                PathArguments::None => false,
            }
        }),
        Type::Reference(r) => type_mentions_regex(&r.elem),
        Type::Tuple(t) => t.elems.iter().any(type_mentions_regex),
        Type::Array(a) => type_mentions_regex(&a.elem),
        Type::Slice(s) => type_mentions_regex(&s.elem),
        Type::Paren(p) => type_mentions_regex(&p.elem),
        Type::Group(g) => type_mentions_regex(&g.elem),
        _ => false,
    }
}

fn is_regex_new_call(func: &Expr) -> bool {
    let Expr::Path(ep) = func else {
        return false;
    };
    let segs: Vec<&syn::Ident> = ep.path.segments.iter().map(|s| &s.ident).collect();
    match segs.as_slice() {
        [a, b] => *a == "Regex" && *b == "new",
        [.., pkg, cls, method] => *pkg == "regex" && *cls == "Regex" && *method == "new",
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::regions::strip_rust_with_parsed_ast;
    use core_contract::types::{FileScope, Lang};
    use core_scanner::walker::new_scanned_file;

    #[test]
    fn covers_impl_methods_statics_lazy_methods_and_regex_paths() {
        let src = r#"
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};
static TOP: LazyLock<Regex> = LazyLock::new(|| Regex::new("a").unwrap());
struct Engine;
impl Engine {
    fn bad(&self) -> regex::Regex { regex::Regex::new("^[a-z]+$").unwrap() }
    fn dynamic_ok(&self, pat: &str) -> regex::Regex { regex::Regex::new(pat).unwrap() }
    fn cached(&self, map: &mut HashMap<String, Regex>, k: String) {
        static IN_CELL: OnceLock<(&str, Regex)> = OnceLock::new();
        let _ = IN_CELL.get_or_init(|| ("x", Regex::new("b").unwrap()));
        let _ = map.entry(k).or_insert_with(|| Regex::new("c").unwrap());
    }
    #[cfg(test)]
    fn test_only(&self) { let _ = Regex::new("d"); }
}
pub fn other_new() { let _ = OtherType::new("x"); }
"#;
        let parsed = syn::parse_file(src).unwrap();
        let file = new_scanned_file(
            "src/lib.rs".to_string(),
            "src/lib.rs".into(),
            Lang::Rust,
            FileScope::Production,
        );
        let raw_lines: Vec<&str> = src.lines().collect();
        let stripped = strip_rust_with_parsed_ast(src, Some(&parsed));
        let mut findings = Vec::new();
        collect_uncached_regex_findings(&file, &raw_lines, &stripped, &parsed, &mut findings);
        let lines: Vec<usize> = findings.iter().map(|f| f.line).collect();
        assert_eq!(lines, vec![7], "unexpected hits: {findings:?}");
    }
}
