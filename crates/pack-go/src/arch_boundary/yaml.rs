//! Minimal parsers for `.go-arch-lint.yml` (v3), `go.mod`, and Go import blocks.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum DepScope {
    #[default]
    Allowlisted,
    Any,
}

#[derive(Debug, Default)]
pub(super) struct ArchSpec {
    pub(super) workdir: String,
    pub(super) dep_on_any_vendor: DepScope,
    pub(super) exclude: Vec<String>,
    pub(super) components: BTreeMap<String, Vec<String>>,
    pub(super) common_components: BTreeSet<String>,
    pub(super) vendors: BTreeMap<String, Vec<String>>,
    pub(super) common_vendors: BTreeSet<String>,
    pub(super) deps: BTreeMap<String, ComponentRule>,
}

#[derive(Debug, Default)]
pub(super) struct ComponentRule {
    pub(super) may_depend_on: BTreeSet<String>,
    pub(super) can_use: BTreeSet<String>,
    pub(super) project_deps: DepScope,
    pub(super) vendor_deps: DepScope,
}

pub(super) fn parse_go_module(mod_raw: &str) -> Option<String> {
    for raw in mod_raw.lines() {
        let clean = raw.split("//").next().unwrap_or("").trim();
        if let Some(rest) = clean.strip_prefix("module ") {
            return Some(rest.trim().trim_matches('"').to_string());
        }
    }
    None
}

pub(super) fn parse_go_imports(src: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut in_group = false;
    for (idx, raw) in src.lines().enumerate() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.starts_with("package ") || line.is_empty() {
            continue;
        }
        if !in_group {
            if let Some(after) = line.strip_prefix("import") {
                let tail = after.trim();
                if tail.starts_with('(') {
                    in_group = true;
                    if let Some(imp) = extract_quoted(tail) {
                        out.push((imp, idx + 1));
                    }
                    if tail.contains(')') {
                        in_group = false;
                    }
                } else if let Some(imp) = extract_quoted(tail) {
                    out.push((imp, idx + 1));
                }
            } else if line.starts_with("func ")
                || line.starts_with("type ")
                || line.starts_with("var ")
                || line.starts_with("const ")
            {
                break;
            }
        } else {
            if let Some(imp) = extract_quoted(line) {
                out.push((imp, idx + 1));
            }
            if line.contains(')') {
                in_group = false;
            }
        }
    }
    out
}

fn extract_quoted(s: &str) -> Option<String> {
    let (_, after) = s.split_once('"')?;
    let (body, _) = after.split_once('"')?;
    if body.is_empty() {
        None
    } else {
        Some(body.to_string())
    }
}

pub(super) fn parse_arch_yaml(raw: &str) -> ArchSpec {
    let mut spec = ArchSpec {
        workdir: ".".to_string(),
        ..ArchSpec::default()
    };
    let mut top = String::new();
    let mut sub = String::new();
    let mut sub_indent: Option<usize> = None;
    let mut list_target: Option<String> = None;

    for raw_line in raw.lines() {
        let clean = raw_line.split('#').next().unwrap_or("");
        if clean.trim().is_empty() {
            continue;
        }
        let indent = clean.len() - clean.trim_start().len();
        let trimmed = clean.trim();

        if let Some(item) = trimmed.strip_prefix("- ") {
            let val = unquote(item);
            match (top.as_str(), sub.as_str(), list_target.as_deref()) {
                ("exclude", _, _) => spec.exclude.push(val),
                ("commonComponents", _, _) => {
                    spec.common_components.insert(val);
                }
                ("commonVendors", _, _) => {
                    spec.common_vendors.insert(val);
                }
                ("components", comp, Some("in")) => {
                    spec.components
                        .entry(comp.to_string())
                        .or_default()
                        .push(val);
                }
                ("vendors", vend, Some("in")) => {
                    spec.vendors.entry(vend.to_string()).or_default().push(val);
                }
                ("deps", comp, Some("mayDependOn")) => {
                    spec.deps
                        .entry(comp.to_string())
                        .or_default()
                        .may_depend_on
                        .insert(val);
                }
                ("deps", comp, Some("canUse")) => {
                    spec.deps
                        .entry(comp.to_string())
                        .or_default()
                        .can_use
                        .insert(val);
                }
                _ => {}
            }
            continue;
        }

        let Some((k_raw, v_raw)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k_raw.trim();
        let val = v_raw.trim();

        if indent == 0 {
            top = key.to_string();
            sub.clear();
            sub_indent = None;
            list_target = None;
            if key == "workdir" && !val.is_empty() {
                spec.workdir = unquote(val);
            } else if key == "commonComponents" && val.starts_with('[') {
                spec.common_components.extend(parse_inline_list(val));
            } else if key == "commonVendors" && val.starts_with('[') {
                spec.common_vendors.extend(parse_inline_list(val));
            }
            continue;
        }

        let is_sub_level = sub_indent.is_none_or(|si| indent <= si);
        if is_sub_level {
            sub_indent = Some(indent);
            sub = key.to_string();
            list_target = None;
            if top == "allow" && key == "depOnAnyVendor" {
                spec.dep_on_any_vendor = if val == "true" {
                    DepScope::Any
                } else {
                    DepScope::Allowlisted
                };
            } else if top == "components" && val.contains("in:") {
                let inner = val.trim_start_matches('{').trim_end_matches('}');
                if let Some((_, rhs)) = inner.split_once("in:") {
                    append_globs(&mut spec.components, &sub, parse_inline_or_scalar(rhs));
                }
            } else if top == "vendors" && val.contains("in:") {
                let inner = val.trim_start_matches('{').trim_end_matches('}');
                if let Some((_, rhs)) = inner.split_once("in:") {
                    append_globs(&mut spec.vendors, &sub, parse_inline_or_scalar(rhs));
                }
            }
        } else {
            list_target = Some(key.to_string());
            if top == "components" && key == "in" && !val.is_empty() {
                append_globs(&mut spec.components, &sub, parse_inline_or_scalar(val));
            } else if top == "vendors" && key == "in" && !val.is_empty() {
                append_globs(&mut spec.vendors, &sub, parse_inline_or_scalar(val));
            } else if top == "deps" {
                let entry = spec.deps.entry(sub.to_string()).or_default();
                match key {
                    "mayDependOn" if !val.is_empty() => {
                        entry.may_depend_on.extend(parse_inline_list(val));
                    }
                    "canUse" if !val.is_empty() => {
                        entry.can_use.extend(parse_inline_list(val));
                    }
                    "anyProjectDeps" => {
                        entry.project_deps = if val == "true" {
                            DepScope::Any
                        } else {
                            DepScope::Allowlisted
                        };
                    }
                    "anyVendorDeps" => {
                        entry.vendor_deps = if val == "true" {
                            DepScope::Any
                        } else {
                            DepScope::Allowlisted
                        };
                    }
                    _ => {}
                }
            }
        }
    }
    spec
}

fn append_globs(map: &mut BTreeMap<String, Vec<String>>, key: &str, vals: Vec<String>) {
    if let Some(existing) = map.get_mut(key) {
        existing.extend(vals);
    } else {
        map.insert(key.to_string(), vals);
    }
}

fn parse_inline_or_scalar(raw: &str) -> Vec<String> {
    let t = raw.trim();
    if t.starts_with('[') {
        parse_inline_list(t)
    } else if t.is_empty() {
        Vec::new()
    } else {
        vec![unquote(t)]
    }
}

fn parse_inline_list(raw: &str) -> Vec<String> {
    raw.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(unquote)
        .filter(|s| !s.is_empty())
        .collect()
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').trim_matches('\'').to_string()
}
