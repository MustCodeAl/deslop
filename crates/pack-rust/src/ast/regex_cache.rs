//! AST-backed `RUST_UNCACHED_REGEX` check handling multi-line `LazyLock`/`OnceLock`
//! initializers, function-local static caches, and private helper functions invoked
//! strictly from cached static initializers.

use std::collections::{BTreeMap, BTreeSet};

use core_contract::types::{FileScope, Finding};
use core_scanner::walker::ScannedFile;
use proc_macro2::{TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Expr, ExprCall, File, ImplItemFn, Item, ItemFn, ItemStatic, Macro, Path, Stmt, Visibility,
};

use crate::scan_checks::make_finding;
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
        findings,
    };
    visitor.visit_file(parsed);
}

fn compute_lazy_only_private_helpers(parsed: &File) -> BTreeSet<String> {
    let mut private_fns = BTreeSet::new();
    for item in &parsed.items {
        if let Item::Fn(f) = item
            && !matches!(f.vis, Visibility::Public(_))
            && f.sig.ident != "main"
        {
            private_fns.insert(f.sig.ident.to_string());
        }
    }
    let mut collector = CallGraphCollector {
        private_fns: &private_fns,
        called_in_lazy: BTreeSet::new(),
        called_directly_outside_lazy: BTreeSet::new(),
        called_inside_fn: BTreeMap::new(),
        in_lazy_depth: 0,
        current_private_fn: None,
    };
    collector.visit_file(parsed);

    // Transitively mark helpers called from lazy-init helpers as lazy-reachable.
    let mut lazy_reachable = collector.called_in_lazy;
    let mut changed = true;
    while changed {
        changed = false;
        for (caller, callees) in &collector.called_inside_fn {
            if lazy_reachable.contains(caller) {
                for callee in callees {
                    if lazy_reachable.insert(callee.clone()) {
                        changed = true;
                    }
                }
            }
        }
    }

    // Any private fn NOT lazy-reachable, or called directly outside lazy init, poisons callees.
    let mut unsafe_fns = collector.called_directly_outside_lazy;
    for pfn in &private_fns {
        if !lazy_reachable.contains(pfn) {
            unsafe_fns.insert(pfn.clone());
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (caller, callees) in &collector.called_inside_fn {
            if unsafe_fns.contains(caller) {
                for callee in callees {
                    if unsafe_fns.insert(callee.clone()) {
                        changed = true;
                    }
                }
            }
        }
    }

    private_fns
        .into_iter()
        .filter(|name| lazy_reachable.contains(name) && !unsafe_fns.contains(name))
        .collect()
}

struct CallGraphCollector<'a> {
    private_fns: &'a BTreeSet<String>,
    called_in_lazy: BTreeSet<String>,
    called_directly_outside_lazy: BTreeSet<String>,
    called_inside_fn: BTreeMap<String, BTreeSet<String>>,
    in_lazy_depth: usize,
    current_private_fn: Option<String>,
}

impl CallGraphCollector<'_> {
    fn record_macro_calls(&mut self, tokens: TokenStream) {
        for tt in tokens {
            match tt {
                TokenTree::Ident(id) => {
                    let s = id.to_string();
                    if self.private_fns.contains(&s) {
                        if self.in_lazy_depth > 0 {
                            self.called_in_lazy.insert(s);
                        } else if let Some(ref cur) = self.current_private_fn {
                            self.called_inside_fn
                                .entry(cur.clone())
                                .or_default()
                                .insert(s);
                        } else {
                            self.called_directly_outside_lazy.insert(s);
                        }
                    }
                }
                TokenTree::Group(g) => self.record_macro_calls(g.stream()),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for CallGraphCollector<'_> {
    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        if is_lazy_or_once_static(node) {
            self.in_lazy_depth += 1;
            visit::visit_item_static(self, node);
            self.in_lazy_depth -= 1;
        } else {
            visit::visit_item_static(self, node);
        }
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        let name = node.sig.ident.to_string();
        let is_priv = self.private_fns.contains(&name);
        let prev = self.current_private_fn.take();
        if is_priv {
            self.current_private_fn = Some(name.clone());
            self.called_inside_fn.entry(name).or_default();
        }
        visit::visit_item_fn(self, node);
        self.current_private_fn = prev;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        let prev = self.current_private_fn.take();
        visit::visit_impl_item_fn(self, node);
        self.current_private_fn = prev;
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if let Some(callee) = simple_ident_path(&node.func)
            && self.private_fns.contains(&callee)
        {
            if self.in_lazy_depth > 0 {
                self.called_in_lazy.insert(callee);
            } else if let Some(ref cur) = self.current_private_fn {
                self.called_inside_fn
                    .entry(cur.clone())
                    .or_default()
                    .insert(callee);
            } else {
                self.called_directly_outside_lazy.insert(callee);
            }
        }
        if is_lazy_init_call(node) {
            self.in_lazy_depth += 1;
            visit::visit_expr_call(self, node);
            self.in_lazy_depth -= 1;
        } else {
            visit::visit_expr_call(self, node);
        }
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let m = node.method.to_string();
        if matches!(m.as_str(), "get_or_init" | "get_or_try_init") {
            self.in_lazy_depth += 1;
            visit::visit_expr_method_call(self, node);
            self.in_lazy_depth -= 1;
        } else {
            visit::visit_expr_method_call(self, node);
        }
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        self.record_macro_calls(node.tokens.clone());
        visit::visit_macro(self, node);
    }
}

struct RegexVisitor<'a> {
    file: &'a ScannedFile,
    raw_lines: &'a [&'a str],
    stripped: &'a [StrippedLine],
    safe_private_fns: BTreeSet<String>,
    safe_scope_depth: usize,
    findings: &'a mut Vec<Finding>,
}

impl<'ast> Visit<'ast> for RegexVisitor<'_> {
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
        let is_safe = self.safe_private_fns.contains(&node.sig.ident.to_string())
            || block_has_lazy_static(&node.block);
        if is_safe {
            self.safe_scope_depth += 1;
            visit::visit_item_fn(self, node);
            self.safe_scope_depth -= 1;
        } else {
            visit::visit_item_fn(self, node);
        }
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if block_has_lazy_static(&node.block) {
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
        if self.safe_scope_depth == 0 && is_regex_new_call(&node.func) {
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

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let m = node.method.to_string();
        if matches!(m.as_str(), "get_or_init" | "get_or_try_init") {
            self.safe_scope_depth += 1;
            visit::visit_expr_method_call(self, node);
            self.safe_scope_depth -= 1;
        } else {
            visit::visit_expr_method_call(self, node);
        }
    }
}

fn is_lazy_or_once_static(node: &ItemStatic) -> bool {
    type_contains_lazy_or_once(&node.ty)
}

fn type_contains_lazy_or_once(ty: &syn::Type) -> bool {
    let syn::Type::Path(tp) = ty else {
        return false;
    };
    let Some(last) = tp.path.segments.last() else {
        return false;
    };
    matches!(
        last.ident.to_string().as_str(),
        "LazyLock" | "OnceLock" | "Lazy"
    )
}

fn block_has_lazy_static(block: &syn::Block) -> bool {
    block.stmts.iter().any(|stmt| {
        if let Stmt::Item(Item::Static(st)) = stmt {
            is_lazy_or_once_static(st)
        } else {
            false
        }
    })
}

fn is_lazy_init_call(call: &ExprCall) -> bool {
    let Expr::Path(ep) = call.func.as_ref() else {
        return false;
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    matches!(
        segs.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        [.., "LazyLock" | "Lazy", "new"]
    )
}

fn is_regex_new_call(func: &Expr) -> bool {
    let Expr::Path(ep) = func else {
        return false;
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    matches!(
        segs.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        ["Regex", "new"] | [.., "regex", "Regex", "new"]
    )
}

fn simple_ident_path(expr: &Expr) -> Option<String> {
    let Expr::Path(ep) = expr else {
        return None;
    };
    as_single_ident(&ep.path)
}

fn as_single_ident(path: &Path) -> Option<String> {
    if path.leading_colon.is_none() && path.segments.len() == 1 {
        Some(path.segments[0].ident.to_string())
    } else {
        None
    }
}
