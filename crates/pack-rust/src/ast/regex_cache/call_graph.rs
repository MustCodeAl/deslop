//! Whole-file private helper call-graph analysis for `RUST_UNCACHED_REGEX`.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};
use syn::{
    Expr, ExprCall, ExprMethodCall, ExprPath, File, ImplItem, ImplItemFn, Item, ItemFn, ItemMacro,
    ItemStatic, Macro, Path, Visibility,
};

use crate::ast::macro_descent::{
    MAX_MACRO_DEPTH, is_macro_definition, parse_macro_body, visit_item_macro_body,
    visit_parsed_macro_body,
};
use crate::ast::regions::{has_test_attr, item_attrs};

#[derive(Default)]
struct PrivateFnCollector {
    private_fns: BTreeSet<String>,
    public_names: BTreeSet<String>,
    macro_depth: u8,
}

impl<'ast> Visit<'ast> for PrivateFnCollector {
    fn visit_item(&mut self, item: &'ast Item) {
        if has_test_attr(item_attrs(item)) {
            return;
        }
        match item {
            Item::Fn(f) => {
                let name = f.sig.ident.to_string();
                if matches!(f.vis, Visibility::Public(_)) || name == "main" {
                    self.public_names.insert(name);
                } else {
                    self.private_fns.insert(name);
                }
            }
            Item::Impl(imp) => {
                for impl_item in &imp.items {
                    if let ImplItem::Fn(m) = impl_item {
                        if has_test_attr(&m.attrs) {
                            continue;
                        }
                        let name = m.sig.ident.to_string();
                        if imp.trait_.is_some()
                            || matches!(m.vis, Visibility::Public(_))
                            || name == "main"
                        {
                            self.public_names.insert(name);
                        } else {
                            self.private_fns.insert(name);
                        }
                    }
                }
            }
            Item::Mod(m) => {
                if let Some((_, items)) = &m.content {
                    for sub in items {
                        self.visit_item(sub);
                    }
                }
            }
            Item::Macro(mac)
                if !is_macro_definition(&mac.mac) && self.macro_depth < MAX_MACRO_DEPTH =>
            {
                if let Some(body) = parse_macro_body(&mac.mac) {
                    self.macro_depth += 1;
                    visit_parsed_macro_body(self, &body);
                    self.macro_depth -= 1;
                }
            }
            _ => {}
        }
    }
}

impl PrivateFnCollector {
    fn into_private_fns(self) -> BTreeSet<String> {
        let public = self.public_names;
        self.private_fns
            .into_iter()
            .filter(|name| !public.contains(name))
            .collect()
    }
}

pub(super) fn compute_lazy_only_private_helpers(parsed: &File) -> BTreeSet<String> {
    let mut fn_collector = PrivateFnCollector::default();
    fn_collector.visit_file(parsed);
    let private_fns = fn_collector.into_private_fns();

    let mut collector = CallGraphCollector::new(&private_fns);
    collector.visit_file(parsed);
    collector.resolve()
}

fn propagate_reachability(set: &mut BTreeSet<String>, edges: &BTreeMap<String, BTreeSet<String>>) {
    let mut changed = true;
    while changed {
        changed = false;
        for (caller, callees) in edges {
            if set.contains(caller) {
                for callee in callees {
                    if set.insert(callee.clone()) {
                        changed = true;
                    }
                }
            }
        }
    }
}

struct CallGraphCollector<'a> {
    private_fns: &'a BTreeSet<String>,
    called_in_lazy: BTreeSet<String>,
    called_directly_outside_lazy: BTreeSet<String>,
    called_inside_fn: BTreeMap<String, BTreeSet<String>>,
    in_lazy_depth: usize,
    macro_depth: u8,
    current_private_fn: Option<String>,
}

impl<'a> CallGraphCollector<'a> {
    fn new(private_fns: &'a BTreeSet<String>) -> Self {
        Self {
            private_fns,
            called_in_lazy: BTreeSet::new(),
            called_directly_outside_lazy: BTreeSet::new(),
            called_inside_fn: BTreeMap::new(),
            in_lazy_depth: 0,
            macro_depth: 0,
            current_private_fn: None,
        }
    }

    fn resolve(self) -> BTreeSet<String> {
        let mut lazy_reachable = self.called_in_lazy;
        propagate_reachability(&mut lazy_reachable, &self.called_inside_fn);

        let mut unsafe_fns = self.called_directly_outside_lazy;
        for pfn in self.private_fns {
            if !lazy_reachable.contains(pfn) {
                unsafe_fns.insert(pfn.clone());
            }
        }
        propagate_reachability(&mut unsafe_fns, &self.called_inside_fn);

        self.private_fns
            .iter()
            .filter(|name| lazy_reachable.contains(*name) && !unsafe_fns.contains(*name))
            .cloned()
            .collect()
    }

    fn record_ref(&mut self, name: String) {
        if !self.private_fns.contains(&name) {
            return;
        }
        if self.in_lazy_depth > 0 {
            self.called_in_lazy.insert(name);
        } else if let Some(ref cur) = self.current_private_fn {
            self.called_inside_fn
                .entry(cur.clone())
                .or_default()
                .insert(name);
        } else {
            self.called_directly_outside_lazy.insert(name);
        }
    }

    fn record_macro_calls(&mut self, tokens: TokenStream) {
        for tt in tokens {
            match tt {
                TokenTree::Ident(id) => self.record_ref(id.to_string()),
                TokenTree::Group(g) => self.record_macro_calls(g.stream()),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for CallGraphCollector<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if has_test_attr(item_attrs(item)) {
            return;
        }
        visit::visit_item(self, item);
    }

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
        if has_test_attr(&node.attrs) {
            return;
        }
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
        if has_test_attr(&node.attrs) {
            return;
        }
        let name = node.sig.ident.to_string();
        let is_priv = self.private_fns.contains(&name);
        let prev = self.current_private_fn.take();
        if is_priv {
            self.current_private_fn = Some(name.clone());
            self.called_inside_fn.entry(name).or_default();
        }
        visit::visit_impl_item_fn(self, node);
        self.current_private_fn = prev;
    }

    fn visit_expr_path(&mut self, node: &'ast ExprPath) {
        if let Some(target) = private_fn_path_ident(&node.path) {
            self.record_ref(target);
        }
        visit::visit_expr_path(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if is_lazy_init_call(node) {
            self.visit_expr(&node.func);
            self.in_lazy_depth += 1;
            for arg in &node.args {
                self.visit_expr(arg);
            }
            self.in_lazy_depth -= 1;
        } else {
            visit::visit_expr_call(self, node);
        }
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        let method_name = node.method.to_string();
        if self.private_fns.contains(&method_name) {
            self.record_ref(method_name.clone());
        }
        if is_lazy_cache_method(&method_name) {
            self.visit_expr(&node.receiver);
            self.in_lazy_depth += 1;
            for arg in &node.args {
                self.visit_expr(arg);
            }
            self.in_lazy_depth -= 1;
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
        } else {
            self.record_macro_calls(node.tokens.clone());
        }
    }
}

pub(super) fn is_lazy_cache_method(method: &str) -> bool {
    matches!(
        method,
        "get_or_init" | "get_or_try_init" | "or_insert_with" | "or_insert_with_key"
    )
}

pub(super) fn is_lazy_or_once_static(node: &ItemStatic) -> bool {
    let syn::Type::Path(tp) = node.ty.as_ref() else {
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

pub(super) fn is_lazy_init_call(call: &ExprCall) -> bool {
    let Expr::Path(ep) = call.func.as_ref() else {
        return false;
    };
    let mut segs = ep.path.segments.iter().rev();
    let Some(last) = segs.next() else {
        return false;
    };
    let Some(prev) = segs.next() else {
        return false;
    };
    last.ident == "new" && (prev.ident == "LazyLock" || prev.ident == "Lazy")
}

fn private_fn_path_ident(path: &Path) -> Option<String> {
    if path.leading_colon.is_none() && path.segments.len() == 1 {
        return Some(path.segments[0].ident.to_string());
    }
    if path.leading_colon.is_none() && path.segments.len() == 2 && path.segments[0].ident == "Self"
    {
        return Some(path.segments[1].ident.to_string());
    }
    None
}
