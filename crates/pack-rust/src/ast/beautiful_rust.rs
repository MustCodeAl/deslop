//! AST-backed BeautifulRust (`rust-best-practices`, `rust-review`, `rust-port`) D0 rules:
//! `RUST_STATIC_MUT`, `RUST_UNSAFE_FN_NO_SAFETY_DOC`, `RUST_PUBLIC_GET_PREFIX`,
//! `RUST_PUBLIC_WEAK_ERROR`, `RUST_RC_IN_PUBLIC_API`, `RUST_BOX_DYN_ANY`,
//! `RUST_CHECK_THEN_UNWRAP`, and `RUST_LOSSY_MAP_ERR`.

use core_contract::types::Finding;
use core_scanner::walker::ScannedFile;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, BinOp, Expr, ExprIf, ExprMethodCall, File, FnArg, GenericArgument, ImplItemFn,
    ItemFn, ItemImpl, ItemMacro, ItemStatic, ItemTrait, Lit, Macro, Member, Meta, Pat,
    PathArguments, ReceiverKind, ReturnType, Safety, Signature, StaticMutability, TraitItemFn,
    Type, TypeParamBound, Visibility,
};

use crate::ast::macro_descent::{BoundedMacroVisitor, visit_bounded_macro, visit_item_macro_body};
use crate::rules_catalog::make_finding;
use crate::strip::StrippedLine;

/// Distinguishes library crates (subject to strict public API rules) from binaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetKind {
    Library,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApiVisibility {
    Public,
    NonPublic,
}

impl ApiVisibility {
    fn from_syn(vis: &Visibility) -> Self {
        if matches!(vis, Visibility::Public(_)) {
            Self::Public
        } else {
            Self::NonPublic
        }
    }
}

const EXEMPT_GETTERS: &[&str] = &[
    "get_ref",
    "get_mut",
    "get_pin_ref",
    "get_pin_mut",
    "get_unchecked",
    "get_unchecked_mut",
    "get_key_value",
    "get_or_init",
    "get_or_insert",
    "get_or_default",
    "get_clone",
];

const EXEMPT_ANY_HOOKS: &[&str] = &["as_any", "as_any_mut", "into_any"];

const LOCK_METHODS: &[&str] = &["lock", "read", "write", "try_lock", "try_read", "try_write"];

/// Evaluates BeautifulRust AST rules on a parsed `syn::File` for production code.
pub(crate) fn collect_beautiful_rust_findings(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    ast_file: &File,
    target_kind: TargetKind,
    findings: &mut Vec<Finding>,
) {
    if !file.scope.is_production_code() {
        return;
    }
    let mut visitor = BeautifulRustVisitor {
        file,
        raw_lines,
        stripped,
        target_kind,
        trait_vis: ApiVisibility::NonPublic,
        trait_impl_depth: 0,
        macro_depth: 0,
        findings,
    };
    visitor.visit_file(ast_file);
}

struct BeautifulRustVisitor<'a> {
    file: &'a ScannedFile,
    raw_lines: &'a [&'a str],
    stripped: &'a [StrippedLine],
    target_kind: TargetKind,
    trait_vis: ApiVisibility,
    trait_impl_depth: usize,
    macro_depth: u8,
    findings: &'a mut Vec<Finding>,
}

impl BeautifulRustVisitor<'_> {
    fn in_test_line(&self, line_no: usize) -> bool {
        self.stripped
            .get(line_no.saturating_sub(1))
            .is_some_and(|l| l.in_test)
    }

    fn raw_line(&self, line_no: usize) -> &str {
        self.raw_lines
            .get(line_no.saturating_sub(1))
            .copied()
            .unwrap_or("")
            .trim()
    }

    fn push_rule(&mut self, rule_id: &str, line_no: usize) {
        if self.in_test_line(line_no) {
            return;
        }
        let raw = self.raw_line(line_no);
        self.findings
            .push(make_finding(rule_id, self.file, line_no, raw));
    }

    fn check_fn_api(&mut self, attrs: &[Attribute], sig: &Signature, api_vis: ApiVisibility) {
        let line_no = sig.span().start().line;
        if self.in_test_line(line_no) || api_vis != ApiVisibility::Public {
            return;
        }
        if matches!(sig.safety, Safety::Unsafe(_)) && !has_safety_doc_section(attrs) {
            self.push_rule("RUST_UNSAFE_FN_NO_SAFETY_DOC", line_no);
        }
        if self.trait_impl_depth > 0 {
            return;
        }
        let fn_name = sig.ident.to_string();
        if !EXEMPT_ANY_HOOKS.contains(&fn_name.as_str()) && sig_uses_dyn_any(sig) {
            self.push_rule("RUST_BOX_DYN_ANY", line_no);
        }
        if self.target_kind != TargetKind::Library {
            return;
        }
        if is_non_idiomatic_getter(sig, &fn_name) {
            self.push_rule("RUST_PUBLIC_GET_PREFIX", line_no);
        }
        if sig_returns_weak_error(sig) {
            self.push_rule("RUST_PUBLIC_WEAK_ERROR", line_no);
        }
        if sig_uses_rc_or_refcell(sig) {
            self.push_rule("RUST_RC_IN_PUBLIC_API", line_no);
        }
    }
}

impl BoundedMacroVisitor for BeautifulRustVisitor<'_> {
    fn macro_depth_mut(&mut self) -> &mut u8 {
        &mut self.macro_depth
    }
}

impl<'ast> Visit<'ast> for BeautifulRustVisitor<'_> {
    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        let prev = self.trait_vis;
        self.trait_vis = ApiVisibility::from_syn(&node.vis);
        visit::visit_item_trait(self, node);
        self.trait_vis = prev;
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        if node.trait_.is_some() {
            self.trait_impl_depth += 1;
            visit::visit_item_impl(self, node);
            self.trait_impl_depth -= 1;
        } else {
            visit::visit_item_impl(self, node);
        }
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        if matches!(node.mutability, StaticMutability::Mut(_)) {
            self.push_rule("RUST_STATIC_MUT", node.span().start().line);
        }
        visit::visit_item_static(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.check_fn_api(&node.attrs, &node.sig, ApiVisibility::from_syn(&node.vis));
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.check_fn_api(&node.attrs, &node.sig, ApiVisibility::from_syn(&node.vis));
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        self.check_fn_api(&node.attrs, &node.sig, self.trait_vis);
        visit::visit_trait_item_fn(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        let line_no = node.span().start().line;
        if !self.in_test_line(line_no) {
            let mut checked = Vec::new();
            collect_checked_receivers(&node.cond, &mut checked);
            if !checked.is_empty() && block_unwraps_any(&node.then_branch, &checked) {
                self.push_rule("RUST_CHECK_THEN_UNWRAP", line_no);
            }
        }
        visit::visit_expr_if(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        let line_no = node.method.span().start().line;
        if !self.in_test_line(line_no)
            && node.method == "map_err"
            && node.args.len() == 1
            && let Some(Expr::Closure(closure)) = node.args.first()
            && closure.inputs.len() == 1
            && closure.inputs.first().is_some_and(is_wildcard_pat)
            && !receiver_chain_uses_lock(&node.receiver)
        {
            self.push_rule("RUST_LOSSY_MAP_ERR", line_no);
        }
        visit::visit_expr_method_call(self, node);
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        visit_item_macro_body(self, node);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit_bounded_macro(self, mac);
    }
}

fn has_safety_doc_section(attrs: &[Attribute]) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        if let Meta::NameValue(nv) = &attr.meta
            && let Expr::Lit(expr_lit) = &nv.value
            && let Lit::Str(lit_str) = &expr_lit.lit
        {
            for line in lit_str.value().lines() {
                let trimmed = line.trim();
                if trimmed.starts_with('#') {
                    let heading = trimmed.trim_start_matches('#').trim();
                    if heading.eq_ignore_ascii_case("safety") {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn is_non_idiomatic_getter(sig: &Signature, fn_name: &str) -> bool {
    if sig.asyncness.is_some()
        || !fn_name.starts_with("get_")
        || EXEMPT_GETTERS.contains(&fn_name)
        || !matches!(sig.output, ReturnType::Type(_, _))
        || sig.inputs.len() != 1
    {
        return false;
    }
    matches!(
        sig.inputs.first(),
        Some(FnArg::Receiver(r)) if matches!(r.kind, ReceiverKind::Reference(_, _, None))
    )
}

fn sig_returns_weak_error(sig: &Signature) -> bool {
    let ReturnType::Type(_, ret_ty) = &sig.output else {
        return false;
    };
    type_is_weak_result_error(ret_ty)
}

fn unwrap_paren(mut ty: &Type) -> &Type {
    while let Type::Paren(p) = ty {
        ty = &p.elem;
    }
    ty
}

fn type_is_weak_result_error(ty: &Type) -> bool {
    let Type::Path(tp) = unwrap_paren(ty) else {
        return false;
    };
    let Some(last) = tp.path.segments.last() else {
        return false;
    };
    if last.ident != "Result" {
        return false;
    }
    let has_anyhow = tp.path.segments.iter().any(|s| s.ident == "anyhow");
    if has_anyhow {
        return true;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return false;
    };
    let type_args: Vec<&Type> = args
        .args
        .iter()
        .filter_map(|a| match a {
            GenericArgument::Type(t) => Some(t),
            _ => None,
        })
        .collect();
    if type_args.len() != 2 {
        return false;
    }
    let err_ty = unwrap_paren(type_args[1]);
    match err_ty {
        Type::Tuple(t) => t.elems.is_empty(),
        Type::Path(ep) => {
            ep.path.segments.iter().any(|s| s.ident == "anyhow")
                && ep.path.segments.last().is_some_and(|s| s.ident == "Error")
        }
        _ => false,
    }
}

fn sig_uses_rc_or_refcell(sig: &Signature) -> bool {
    let param_hit = sig.inputs.iter().any(|arg| match arg {
        FnArg::Typed(pt) => type_contains_rc_or_refcell(&pt.ty),
        FnArg::Receiver(_) => false,
    });
    let ret_hit = match &sig.output {
        ReturnType::Type(_, ty) => type_contains_rc_or_refcell(ty),
        ReturnType::Default => false,
    };
    param_hit || ret_hit
}

fn type_contains_rc_or_refcell(ty: &Type) -> bool {
    match unwrap_paren(ty) {
        Type::Path(tp) => {
            if let Some(last) = tp.path.segments.last()
                && (last.ident == "Rc" || last.ident == "RefCell")
                && matches!(last.arguments, PathArguments::AngleBracketed(_))
            {
                return true;
            }
            tp.path.segments.iter().any(|seg| match &seg.arguments {
                PathArguments::AngleBracketed(args) => args.args.iter().any(|a| match a {
                    GenericArgument::Type(inner) => type_contains_rc_or_refcell(inner),
                    _ => false,
                }),
                _ => false,
            })
        }
        Type::Reference(r) => type_contains_rc_or_refcell(&r.elem),
        Type::Tuple(t) => t.elems.iter().any(type_contains_rc_or_refcell),
        Type::Slice(s) => type_contains_rc_or_refcell(&s.elem),
        Type::Array(a) => type_contains_rc_or_refcell(&a.elem),
        _ => false,
    }
}

fn sig_uses_dyn_any(sig: &Signature) -> bool {
    let param_hit = sig.inputs.iter().any(|arg| match arg {
        FnArg::Typed(pt) => type_contains_dyn_any(&pt.ty),
        FnArg::Receiver(_) => false,
    });
    let ret_hit = match &sig.output {
        ReturnType::Type(_, ty) => type_contains_dyn_any(ty),
        ReturnType::Default => false,
    };
    param_hit || ret_hit
}

fn type_contains_dyn_any(ty: &Type) -> bool {
    match unwrap_paren(ty) {
        Type::TraitObject(to) => to.bounds.iter().any(|b| match b {
            TypeParamBound::Trait(tb) => tb.path.segments.last().is_some_and(|s| s.ident == "Any"),
            _ => false,
        }),
        Type::Path(tp) => tp.path.segments.iter().any(|seg| match &seg.arguments {
            PathArguments::AngleBracketed(args) => args.args.iter().any(|a| match a {
                GenericArgument::Type(inner) => type_contains_dyn_any(inner),
                _ => false,
            }),
            _ => false,
        }),
        Type::Reference(r) => type_contains_dyn_any(&r.elem),
        Type::Tuple(t) => t.elems.iter().any(type_contains_dyn_any),
        Type::Slice(s) => type_contains_dyn_any(&s.elem),
        Type::Array(a) => type_contains_dyn_any(&a.elem),
        _ => false,
    }
}

fn collect_checked_receivers(cond: &Expr, out: &mut Vec<String>) {
    match cond {
        Expr::MethodCall(mc)
            if mc.args.is_empty() && (mc.method == "is_some" || mc.method == "is_ok") =>
        {
            if let Some(key) = simple_expr_key(&mc.receiver) {
                out.push(key);
            }
        }
        Expr::Binary(bin) if matches!(bin.op, BinOp::And(_)) => {
            collect_checked_receivers(&bin.left, out);
            collect_checked_receivers(&bin.right, out);
        }
        Expr::Paren(p) => collect_checked_receivers(&p.expr, out),
        Expr::Group(g) => collect_checked_receivers(&g.expr, out),
        _ => {}
    }
}

fn simple_expr_key(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Path(ep) if ep.qself.is_none() => {
            let parts: Vec<String> = ep
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            Some(parts.join("::"))
        }
        Expr::Field(ef) => {
            let base = simple_expr_key(&ef.base)?;
            let member = match &ef.member {
                Member::Named(id) => id.to_string(),
                Member::Unnamed(idx) => idx.index.to_string(),
            };
            Some(format!("{base}.{member}"))
        }
        Expr::Paren(p) => simple_expr_key(&p.expr),
        Expr::Reference(r) => simple_expr_key(&r.expr),
        _ => None,
    }
}

fn block_unwraps_any(block: &syn::Block, checked: &[String]) -> bool {
    struct UnwrapFinder<'a> {
        checked: &'a [String],
        found: bool,
    }
    impl<'ast> Visit<'ast> for UnwrapFinder<'_> {
        fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
            if self.found {
                return;
            }
            if (node.method == "unwrap" || node.method == "expect")
                && let Some(key) = simple_expr_key(&node.receiver)
                && self.checked.iter().any(|c| c == &key)
            {
                self.found = true;
                return;
            }
            visit::visit_expr_method_call(self, node);
        }
        fn visit_expr_closure(&mut self, _node: &'ast syn::ExprClosure) {}
        fn visit_item_fn(&mut self, _node: &'ast ItemFn) {}
    }
    let mut finder = UnwrapFinder {
        checked,
        found: false,
    };
    finder.visit_block(block);
    finder.found
}

fn is_wildcard_pat(pat: &Pat) -> bool {
    match pat {
        Pat::Wild(_) => true,
        Pat::Type(pt) => is_wildcard_pat(&pt.pat),
        _ => false,
    }
}

fn receiver_chain_uses_lock(expr: &Expr) -> bool {
    match expr {
        Expr::MethodCall(mc) => {
            if LOCK_METHODS.iter().any(|m| mc.method == *m) {
                true
            } else {
                receiver_chain_uses_lock(&mc.receiver)
            }
        }
        Expr::Try(t) => receiver_chain_uses_lock(&t.expr),
        Expr::Paren(p) => receiver_chain_uses_lock(&p.expr),
        _ => false,
    }
}
