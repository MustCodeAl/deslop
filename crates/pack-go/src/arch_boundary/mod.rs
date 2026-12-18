//! Clean-room static checker for `.go-arch-lint.yml` (v3) component and vendor boundaries.

mod yaml;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use core_contract::types::{FileScope, Finding, Lang, Layer, Severity};
use core_scanner::walker::{ScannedFile, read_file_text};
use rayon::prelude::*;

use self::yaml::{DepScope, parse_arch_yaml, parse_go_imports, parse_go_module};

/// Evaluates Go package imports against `.go-arch-lint.yml` at `root` and any nested
/// Go module subdirectory discovered in `files` (supporting Rust+Go monorepos).
#[must_use]
pub fn check_go_arch_boundaries(root: &Path, files: &[ScannedFile]) -> Vec<Finding> {
    let mut mod_prefixes: BTreeSet<String> = BTreeSet::new();
    if root.join(".go-arch-lint.yml").is_file() && root.join("go.mod").is_file() {
        mod_prefixes.insert(String::new());
    }
    for f in files {
        if f.rel_path == "go.mod" {
            if root.join(".go-arch-lint.yml").is_file() {
                mod_prefixes.insert(String::new());
            }
        } else if let Some(prefix) = f.rel_path.strip_suffix("/go.mod") {
            let mod_dir = root.join(prefix);
            if mod_dir.join(".go-arch-lint.yml").is_file() {
                mod_prefixes.insert(prefix.to_string());
            }
        }
    }
    let mut all_findings = Vec::new();
    for prefix in mod_prefixes {
        all_findings.extend(check_single_go_module_arch(root, &prefix, files));
    }
    all_findings
}

fn check_single_go_module_arch(
    root: &Path,
    mod_prefix: &str,
    files: &[ScannedFile],
) -> Vec<Finding> {
    let mod_root = if mod_prefix.is_empty() {
        root.to_path_buf()
    } else {
        root.join(mod_prefix)
    };
    let arch_path = mod_root.join(".go-arch-lint.yml");
    let mod_path = mod_root.join("go.mod");
    if !arch_path.is_file() || !mod_path.is_file() {
        return Vec::new();
    }
    let (Ok(arch_raw), Ok(mod_raw)) = (
        fs::read_to_string(&arch_path),
        fs::read_to_string(&mod_path),
    ) else {
        return Vec::new();
    };
    let Some(module_name) = parse_go_module(&mod_raw) else {
        return Vec::new();
    };
    let spec = parse_arch_yaml(&arch_raw);

    let mod_rel = |rel: &str| -> Option<String> {
        if mod_prefix.is_empty() {
            Some(rel.to_string())
        } else {
            rel.strip_prefix(&format!("{mod_prefix}/"))
                .map(ToString::to_string)
        }
    };

    let go_prod: Vec<(&ScannedFile, String)> = files
        .iter()
        .filter(|f| f.lang == Lang::Go && !f.is_manifest && f.scope == FileScope::Production)
        .filter_map(|f| {
            let local_rel = mod_rel(&f.rel_path)?;
            if in_workdir(&local_rel, &spec.workdir, &spec.exclude) {
                Some((f, local_rel))
            } else {
                None
            }
        })
        .collect();
    if go_prod.is_empty() {
        return Vec::new();
    }

    let pkg_of = |local_rel: &str| -> String {
        let dir = local_rel.rsplit_once('/').map_or("", |(d, _)| d);
        strip_workdir(dir, &spec.workdir)
    };

    let mut comp_file_counts: BTreeMap<String, usize> = BTreeMap::new();
    for comp in spec.components.keys() {
        comp_file_counts.insert(comp.clone(), 0);
    }
    for (_, local_rel) in &go_prod {
        let pkg = pkg_of(local_rel);
        for (comp, globs) in &spec.components {
            if globs.iter().any(|g| glob_matches(g, &pkg))
                && let Some(cnt) = comp_file_counts.get_mut(comp)
            {
                *cnt += 1;
            }
        }
    }

    let mut file_component: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut pkg_to_components: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (f, local_rel) in &go_prod {
        let pkg = pkg_of(local_rel);
        let winner = pick_winning_component(&pkg, &spec.components, &comp_file_counts);
        if let Some(ref comp) = winner {
            pkg_to_components
                .entry(pkg)
                .or_default()
                .insert(comp.clone());
        }
        file_component.insert(f.rel_path.clone(), winner);
    }

    let mut findings = Vec::new();
    let eval_file = |(f, _): &(&ScannedFile, String)| -> Vec<Finding> {
        let Some(comp) = file_component.get(&f.rel_path).and_then(|c| c.as_ref()) else {
            return vec![arch_finding(
                &f.rel_path,
                1,
                format!(
                    "Go package file '{}' does not match any `components.*.in` pattern in .go-arch-lint.yml.",
                    f.rel_path
                ),
                "Assign every production Go package to an explicit architectural component in .go-arch-lint.yml.",
                &f.rel_path,
            )];
        };

        let Some(src) = read_file_text(f) else {
            return Vec::new();
        };
        let rule = spec.deps.get(comp);
        let mut local = Vec::new();
        for (imp, line) in parse_go_imports(src) {
            let is_project_imp = imp == module_name || imp.starts_with(&format!("{module_name}/"));
            let first_seg = imp.split('/').next().unwrap_or("");
            if !is_project_imp && !first_seg.contains('.') {
                continue;
            }
            if is_project_imp {
                let rel_pkg = imp
                    .strip_prefix(&format!("{module_name}/"))
                    .unwrap_or("")
                    .to_string();
                let target_pkg = strip_workdir(&rel_pkg, &spec.workdir);
                let any_proj = rule.is_some_and(|r| r.project_deps == DepScope::Any);
                if any_proj {
                    continue;
                }
                let target_comps = pkg_to_components.get(&target_pkg);
                let allowed = target_comps.is_some_and(|tcs| {
                    tcs.iter().any(|tc| {
                        tc == comp
                            || spec.common_components.contains(tc)
                            || rule.is_some_and(|r| r.may_depend_on.contains(tc))
                    })
                });
                if !allowed {
                    local.push(arch_finding(
                        &f.rel_path,
                        line,
                        format!("Component '{comp}' imports forbidden project package '{imp}'."),
                        &format!(
                            "Remove this dependency or update `deps.{comp}.mayDependOn` in .go-arch-lint.yml if intended."
                        ),
                        &imp,
                    ));
                }
            } else {
                let any_vendor = spec.dep_on_any_vendor == DepScope::Any
                    || rule.is_some_and(|r| r.vendor_deps == DepScope::Any);
                if any_vendor {
                    continue;
                }
                let allowed = vendor_allowed(
                    &imp,
                    &spec.common_vendors,
                    rule.map(|r| &r.can_use),
                    &spec.vendors,
                );
                if !allowed {
                    local.push(arch_finding(
                        &f.rel_path,
                        line,
                        format!("Component '{comp}' imports unapproved vendor package '{imp}'."),
                        &format!(
                            "Declare the vendor in .go-arch-lint.yml and add it to `deps.{comp}.canUse`, or use a pure stdlib alternative."
                        ),
                        &imp,
                    ));
                }
            }
        }
        local
    };

    if go_prod.len() >= 16 {
        let batches: Vec<Vec<Finding>> = go_prod.par_iter().map(eval_file).collect();
        for batch in batches {
            findings.extend(batch);
        }
    } else {
        for item in &go_prod {
            findings.extend(eval_file(item));
        }
    }

    findings
}

fn vendor_allowed(
    imp: &str,
    common: &BTreeSet<String>,
    can_use: Option<&BTreeSet<String>>,
    vendors: &BTreeMap<String, Vec<String>>,
) -> bool {
    let matches_vendor = |vendor_name: &str| -> bool {
        vendors
            .get(vendor_name)
            .is_some_and(|globs| globs.iter().any(|g| glob_matches(g, imp)))
    };
    common.iter().any(|v| matches_vendor(v))
        || can_use.is_some_and(|set| set.iter().any(|v| matches_vendor(v)))
}

fn pick_winning_component(
    pkg: &str,
    components: &BTreeMap<String, Vec<String>>,
    counts: &BTreeMap<String, usize>,
) -> Option<String> {
    let mut candidates: Vec<(&str, usize, usize)> = Vec::new();
    for (name, globs) in components {
        if globs.iter().any(|g| glob_matches(g, pkg)) {
            let file_count = counts.get(name).copied().unwrap_or(usize::MAX);
            let slashes = globs
                .iter()
                .map(|g| g.matches('/').count())
                .max()
                .unwrap_or(0);
            candidates.push((name.as_str(), file_count, slashes));
        }
    }
    candidates.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| b.0.len().cmp(&a.0.len()))
            .then_with(|| a.0.cmp(b.0))
    });
    candidates.first().map(|(n, _, _)| (*n).to_string())
}

fn normalize_pkg_pattern(raw: &str) -> &str {
    let trimmed = raw.trim_matches('/');
    if trimmed == "." { "" } else { trimmed }
}

fn glob_matches(pattern: &str, candidate: &str) -> bool {
    let pat = normalize_pkg_pattern(pattern);
    let cand = normalize_pkg_pattern(candidate);
    if pat == cand {
        return true;
    }
    let pat_segs: Vec<&str> = pat.split('/').filter(|s| !s.is_empty()).collect();
    let cand_segs: Vec<&str> = cand.split('/').filter(|s| !s.is_empty()).collect();
    seg_match(&pat_segs, &cand_segs)
}

fn seg_match(pat: &[&str], cand: &[&str]) -> bool {
    if pat.is_empty() {
        return cand.is_empty();
    }
    if pat[0] == "**" {
        if pat.len() == 1 {
            return true;
        }
        return (0..=cand.len()).any(|i| seg_match(&pat[1..], &cand[i..]));
    }
    if cand.is_empty() {
        return false;
    }
    if pat[0] == "*" || pat[0] == cand[0] {
        return seg_match(&pat[1..], &cand[1..]);
    }
    false
}

fn in_workdir(rel: &str, workdir: &str, exclude: &[String]) -> bool {
    let wd = workdir.trim_matches('/');
    if !wd.is_empty() && wd != "." && !rel.starts_with(&format!("{wd}/")) {
        return false;
    }
    !exclude
        .iter()
        .any(|ex| rel == ex || rel.starts_with(&format!("{ex}/")))
}

fn strip_workdir(dir: &str, workdir: &str) -> String {
    let wd = workdir.trim_matches('/');
    if wd.is_empty() || wd == "." {
        return dir.to_string();
    }
    dir.strip_prefix(&format!("{wd}/"))
        .or_else(|| if dir == wd { Some("") } else { None })
        .unwrap_or(dir)
        .to_string()
}

fn arch_finding(file: &str, line: usize, what: String, fix: &str, snippet: &str) -> Finding {
    Finding {
        rule_id: "GO_ARCH_BOUNDARY".to_string(),
        lang: Lang::Go,
        layer: Layer::StaticD0,
        severity: Severity::Error,
        file: file.to_string(),
        line,
        what,
        why: "Unchecked cross-layer Go package imports erode component isolation and create tangled dependencies.".to_string(),
        fix: fix.to_string(),
        snippet: snippet.to_string(),
    }
}
