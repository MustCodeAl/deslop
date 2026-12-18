//! AST-backed check for direct non-zero byte-range indexing on Rust strings (`RUST_UTF8_BYTE_SLICE`).

use std::collections::BTreeSet;

use core_contract::types::Finding;
use core_scanner::walker::ScannedFile;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Block, Expr, ExprClosure, ExprIndex, File, FnArg, GenericArgument, ImplItemFn, Item, ItemFn,
    ItemMacro, Lit, Local, Macro, Pat, PathArguments, TraitItemFn, Type,
};

use super::macro_descent::{
    MAX_MACRO_DEPTH, parse_macro_body, visit_item_macro_body, visit_parsed_macro_body,
};
use super::regions::has_test_attr;
use crate::rules_catalog::make_finding;
use crate::strip::StrippedLine;

/// Scans a parsed Rust file for panicking byte-range slices on `str`/`String` values.
pub(crate) fn collect_utf8_byte_slice_findings(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    parsed: &File,
    findings: &mut Vec<Finding>,
) {
    if !file.scope.is_production_code() {
        return;
    }
    let mut visitor = Utf8SliceVisitor {
        file,
        raw_lines,
        stripped,
        scopes: Vec::new(),
        emitted_lines: BTreeSet::new(),
        macro_depth: 0,
        findings,
    };
    visitor.visit_file(parsed);
}

struct Utf8SliceVisitor<'a> {
    file: &'a ScannedFile,
    raw_lines: &'a [&'a str],
    stripped: &'a [StrippedLine],
    scopes: Vec<BTreeSet<String>>,
    emitted_lines: BTreeSet<usize>,
    macro_depth: u8,
    findings: &'a mut Vec<Finding>,
}

impl Utf8SliceVisitor<'_> {
    fn emit(&mut self, line_no: usize) {
        if self
            .stripped
            .get(line_no.saturating_sub(1))
            .is_some_and(|l| l.in_test)
        {
            return;
        }
        if self.emitted_lines.insert(line_no) {
            let snip = self
                .raw_lines
                .get(line_no.saturating_sub(1))
                .copied()
                .unwrap_or("")
                .trim();
            self.findings.push(make_finding(
                "RUST_UTF8_BYTE_SLICE",
                self.file,
                line_no,
                snip,
            ));
        }
    }

    fn is_known_string_var(&self, ident: &str) -> bool {
        self.scopes.iter().rev().any(|s| s.contains(ident))
    }

    fn record_string_var(&mut self, ident: String) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(ident);
        }
    }

    fn remove_var(&mut self, ident: &str) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.remove(ident);
        }
    }

    fn visit_fn_body<'ast>(&mut self, inputs: impl Iterator<Item = &'ast Pat>, body: &'ast Block) {
        self.visit_fn_body_with_typed_inputs(inputs.map(|p| (p, None)), body);
    }

    fn visit_fn_body_with_typed_inputs<'ast>(
        &mut self,
        inputs: impl Iterator<Item = (&'ast Pat, Option<&'ast Type>)>,
        body: &'ast Block,
    ) {
        if block_has_char_boundary_guard(body) {
            return;
        }
        let mut scope = BTreeSet::new();
        for (pat, opt_ty) in inputs {
            let is_str = match opt_ty {
                Some(ty) => is_string_type(ty),
                None => pat_has_string_type(pat),
            };
            if is_str {
                collect_pat_idents(pat, &mut scope);
            }
        }
        self.scopes.push(scope);
        self.visit_block(body);
        self.scopes.pop();
    }
}

impl<'ast> Visit<'ast> for Utf8SliceVisitor<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        match item {
            Item::Fn(func) if has_test_attr(&func.attrs) => return,
            Item::Mod(m) if has_test_attr(&m.attrs) => return,
            Item::Impl(imp) if has_test_attr(&imp.attrs) => return,
            _ => {}
        }
        visit::visit_item(self, item);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        self.visit_fn_body_with_typed_inputs(
            node.sig.inputs.iter().filter_map(|arg| match arg {
                FnArg::Typed(pt) => Some((pt.pat.as_ref(), Some(pt.ty.as_ref()))),
                FnArg::Receiver(_) => None,
            }),
            &node.block,
        );
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        self.visit_fn_body_with_typed_inputs(
            node.sig.inputs.iter().filter_map(|arg| match arg {
                FnArg::Typed(pt) => Some((pt.pat.as_ref(), Some(pt.ty.as_ref()))),
                FnArg::Receiver(_) => None,
            }),
            &node.block,
        );
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        if let Some(body) = &node.default {
            self.visit_fn_body_with_typed_inputs(
                node.sig.inputs.iter().filter_map(|arg| match arg {
                    FnArg::Typed(pt) => Some((pt.pat.as_ref(), Some(pt.ty.as_ref()))),
                    FnArg::Receiver(_) => None,
                }),
                body,
            );
        }
    }

    fn visit_expr_closure(&mut self, node: &'ast ExprClosure) {
        if let Expr::Block(block) = node.body.as_ref() {
            if block_has_char_boundary_guard(&block.block) {
                return;
            }
            self.visit_fn_body(node.inputs.iter(), &block.block);
        } else {
            let mut scope = BTreeSet::new();
            for pat in &node.inputs {
                if pat_has_string_type(pat) {
                    collect_pat_idents(pat, &mut scope);
                }
            }
            self.scopes.push(scope);
            self.visit_expr(&node.body);
            self.scopes.pop();
        }
    }

    fn visit_local(&mut self, local: &'ast Local) {
        visit::visit_local(self, local);
        let ty_is_string = pat_has_string_type(&local.pat);
        let init_is_string = local
            .init
            .as_ref()
            .is_some_and(|init| is_string_expr(&init.expr));
        let mut names = BTreeSet::new();
        collect_pat_idents(&local.pat, &mut names);
        if ty_is_string || init_is_string {
            for name in names {
                self.record_string_var(name);
            }
        } else {
            // Explicit non-string shadowing replaces any same-named outer string binding.
            for name in names {
                self.remove_var(&name);
            }
        }
    }

    fn visit_expr_index(&mut self, node: &'ast ExprIndex) {
        if is_nonzero_range_expr(&node.index) && self.expr_is_string_value(&node.expr) {
            self.emit(node.index.span().start().line);
        }
        visit::visit_expr_index(self, node);
    }

    fn visit_item_macro(&mut self, item: &'ast ItemMacro) {
        visit_item_macro_body(self, item);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        if self.macro_depth >= MAX_MACRO_DEPTH {
            return;
        }
        if let Some(body) = parse_macro_body(mac) {
            self.macro_depth += 1;
            visit_parsed_macro_body(self, &body);
            self.macro_depth -= 1;
        }
    }
}

impl Utf8SliceVisitor<'_> {
    fn expr_is_string_value(&self, expr: &Expr) -> bool {
        let unwrapped = unwrap_parens_and_refs(expr);
        if is_string_expr(unwrapped) {
            return true;
        }
        if let Expr::Path(p) = unwrapped
            && let Some(ident) = p.path.get_ident()
        {
            return self.is_known_string_var(&ident.to_string());
        }
        false
    }
}

fn pat_has_string_type(pat: &Pat) -> bool {
    matches!(pat, Pat::Type(pt) if is_string_type(&pt.ty))
}

fn is_string_type(ty: &Type) -> bool {
    match ty {
        Type::Reference(r) => is_string_type(&r.elem),
        Type::Paren(p) => is_string_type(&p.elem),
        Type::Group(g) => is_string_type(&g.elem),
        Type::Path(tp) => {
            let Some(last) = tp.path.segments.last() else {
                return false;
            };
            let name = last.ident.to_string();
            if matches!(name.as_str(), "str" | "String") {
                return true;
            }
            if matches!(name.as_str(), "Box" | "Arc" | "Rc" | "Cow")
                && let PathArguments::AngleBracketed(ab) = &last.arguments
            {
                return ab.args.iter().any(
                    |arg| matches!(arg, GenericArgument::Type(inner) if is_string_type(inner)),
                );
            }
            false
        }
        _ => false,
    }
}

fn is_string_expr(expr: &Expr) -> bool {
    match unwrap_parens_and_refs(expr) {
        Expr::Lit(l) => matches!(l.lit, Lit::Str(_)),
        Expr::Macro(m) => m
            .mac
            .path
            .segments
            .last()
            .is_some_and(|s| s.ident == "format"),
        Expr::Call(call) => is_string_constructor_call(&call.func),
        Expr::MethodCall(mc) => matches!(
            mc.method.to_string().as_str(),
            "as_str"
                | "trim"
                | "trim_start"
                | "trim_end"
                | "to_string"
                | "to_lowercase"
                | "to_uppercase"
                | "to_ascii_lowercase"
                | "to_ascii_uppercase"
        ),
        _ => false,
    }
}

fn is_string_constructor_call(func: &Expr) -> bool {
    let Expr::Path(p) = unwrap_parens_and_refs(func) else {
        return false;
    };
    let segs: Vec<String> = p
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    segs.len() >= 2
        && segs[segs.len() - 2] == "String"
        && matches!(segs[segs.len() - 1].as_str(), "from" | "new")
}

fn unwrap_parens_and_refs(mut expr: &Expr) -> &Expr {
    loop {
        match expr {
            Expr::Paren(p) => expr = &p.expr,
            Expr::Group(g) => expr = &g.expr,
            Expr::Reference(r) => expr = &r.expr,
            _ => return expr,
        }
    }
}

fn is_nonzero_range_expr(expr: &Expr) -> bool {
    let Expr::Range(r) = unwrap_parens_and_refs(expr) else {
        return false;
    };
    r.start.as_deref().is_some_and(expr_is_nonzero_int_lit)
        || r.end.as_deref().is_some_and(expr_is_nonzero_int_lit)
}

fn expr_is_nonzero_int_lit(expr: &Expr) -> bool {
    let Expr::Lit(l) = unwrap_parens_and_refs(expr) else {
        return false;
    };
    let Lit::Int(int_lit) = &l.lit else {
        return false;
    };
    int_lit.base10_parse::<u128>().ok().is_some_and(|v| v > 0)
}

fn collect_pat_idents(pat: &Pat, out: &mut BTreeSet<String>) {
    match pat {
        Pat::Ident(pi) => {
            out.insert(pi.ident.to_string());
        }
        Pat::Type(pt) => collect_pat_idents(&pt.pat, out),
        Pat::Reference(pr) => collect_pat_idents(&pr.pat, out),
        Pat::Paren(pp) => collect_pat_idents(&pp.pat, out),
        Pat::Tuple(tup) => {
            for elem in &tup.elems {
                collect_pat_idents(elem, out);
            }
        }
        _ => {}
    }
}

struct GuardScanner {
    guarded: bool,
}

impl<'ast> Visit<'ast> for GuardScanner {
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if matches!(
            node.method.to_string().as_str(),
            "is_char_boundary" | "is_ascii"
        ) {
            self.guarded = true;
            return;
        }
        visit::visit_expr_method_call(self, node);
    }
}

fn block_has_char_boundary_guard(block: &Block) -> bool {
    let mut scanner = GuardScanner { guarded: false };
    scanner.visit_block(block);
    scanner.guarded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::regions::strip_rust_with_parsed_ast;
    use core_contract::types::{FileScope, Lang};
    use core_scanner::walker::new_scanned_file;

    fn run_utf8_ast(src: &str) -> Vec<Finding> {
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
        collect_utf8_byte_slice_findings(&file, &raw_lines, &stripped, &parsed, &mut findings);
        findings
    }

    #[test]
    fn flags_nonzero_byte_ranges_on_strings_and_ignores_bytes_slices_and_guards() {
        let src = r#"
pub fn bad_param(s: &str) -> &str { &s[..8] }
pub fn bad_local() -> String {
    let owned = format!("hello {}", 1);
    owned[1..4].to_string()
}
pub fn bad_direct(s: &str) -> &str { &s.trim()[..12] }
pub fn safe_bytes(bytes: &[u8]) -> &[u8] { &bytes[..4] }
pub fn safe_str_slice<'a>(parts: &'a [&'a str]) -> &'a [&'a str] { &parts[..2] }
pub fn safe_vec_slice(items: &[String]) -> &[String] { &items[..1] }
pub fn safe_zero_start(s: &str) -> &str { &s[0..] }
pub fn safe_full(s: &str) -> &str { &s[..] }
pub fn safe_guarded(s: &str, n: usize) -> &str {
    if s.is_char_boundary(n) { &s[..n] } else { &s[..0] }
}
pub fn safe_ascii(s: &str) -> &str {
    if s.is_ascii() { &s[..4] } else { "" }
}
pub fn shadowed_to_bytes(s: &str) -> &[u8] {
    let s = s.as_bytes();
    &s[..4]
}
#[cfg(test)]
mod tests {
    fn ok_in_test(s: &str) -> &str { &s[..5] }
}
"#;
        let hits = run_utf8_ast(src);
        let lines: Vec<usize> = hits.iter().map(|f| f.line).collect();
        assert_eq!(lines, vec![2, 5, 7], "unexpected hits: {hits:?}");
    }

    #[test]
    fn detects_utf8_slice_inside_macro_body() {
        let src = r#"
cfg_if::cfg_if! {
    if #[cfg(unix)] {
        pub fn slice_it(msg: String) -> String { msg[..3].to_string() }
    }
}
"#;
        let hits = run_utf8_ast(src);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rule_id, "RUST_UTF8_BYTE_SLICE");
        assert_eq!(hits[0].line, 4);
    }

    #[test]
    fn covers_impl_trait_closure_constructors_and_test_attrs() {
        let src = r#"
struct S;
impl S { pub fn f(&self, s: &str) -> &str { &s[..2] } }
trait T { fn d(&self, s: String) -> String { s[1..].to_string() } }
pub fn misc(xs: &[u8]) {
    let f = |s: &str| s[..2].to_string();
    let from_ctor = String::from("abc");
    let lit = "abcdef";
    let (a,) = (String::from("hi"),);
    let not_str = Other::from("xyz");
    let _ = (&f, &from_ctor[..1], &lit[..2], &a[..1], &not_str[..1], &xs[..1]);
}
#[test] fn direct_test(s: &str) { let _ = &s[..2]; }
#[cfg(test)] impl S { fn t(&self, s: &str) { let _ = &s[..2]; } }
"#;
        let hits = run_utf8_ast(src);
        let lines: Vec<usize> = hits.iter().map(|f| f.line).collect();
        assert_eq!(lines, vec![3, 4, 6, 11]);
    }
}
