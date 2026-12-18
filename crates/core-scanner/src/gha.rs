//! Static GitHub Actions workflow D0 rules (`CORE_GHA_*`), distilled from `zizmor`.

use std::collections::BTreeSet;

use core_contract::types::{Finding, Lang, Layer, Severity};

use crate::walker::ScannedFile;

const UNTRUSTED_GHA_CONTEXTS: &[&str] = &[
    "github.event.issue.title",
    "github.event.issue.body",
    "github.event.pull_request.title",
    "github.event.pull_request.body",
    "github.event.pull_request.head.ref",
    "github.event.pull_request.head.label",
    "github.event.comment.body",
    "github.event.review.body",
    "github.event.review_comment.body",
    "github.event.discussion.title",
    "github.event.discussion.body",
    "github.event.commits",
    "github.event.head_commit.message",
    "github.head_ref",
];

/// Returns true when `rel_path` is a GitHub Actions workflow YAML file.
#[must_use]
pub fn is_gha_workflow_path(rel_path: &str) -> bool {
    rel_path.starts_with(".github/workflows/")
        && (rel_path.ends_with(".yml") || rel_path.ends_with(".yaml"))
}

/// Scans a `.github/workflows/*.yml` file for script template injections and unsafe triggers/permissions.
pub(crate) fn scan_gha_workflow(
    file: &ScannedFile,
    content: &str,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let check_injection = !disabled.contains("CORE_GHA_TEMPLATE_INJECTION");
    let check_trigger_perms = !disabled.contains("CORE_GHA_UNSAFE_TRIGGER_OR_PERMS");
    let check_tar_metadata = !disabled.contains("CORE_GHA_TAR_MACOS_METADATA");
    if !check_injection && !check_trigger_perms && !check_tar_metadata {
        return;
    }

    let workflow_has_copyfile_env = content.contains("COPYFILE_DISABLE");
    let mut run_block_indent: Option<usize> = None;
    let mut has_pull_request_target = false;
    let mut pr_head_checkout_line: Option<(usize, String)> = None;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        let trimmed_start = raw_line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len().saturating_sub(trimmed_start.len());

        if let Some(base_indent) = run_block_indent {
            if indent <= base_indent {
                run_block_indent = None;
            } else {
                if check_injection && line_has_untrusted_interpolation(trimmed) {
                    findings.push(gha_finding(
                        "CORE_GHA_TEMPLATE_INJECTION",
                        Severity::Error,
                        file,
                        line_no,
                        "Untrusted GitHub event expression `${{ ... }}` interpolated directly into a workflow `run:` shell script.",
                        "Attackers controlling issue/PR titles, bodies, branch names, or comments can inject arbitrary shell commands into CI.",
                        "Bind `${{ ... }}` to an `env:` variable first and reference it safely via double-quoted `\"$VAR\"` inside `run:`.",
                        trimmed,
                    ));
                }
                if check_tar_metadata
                    && !workflow_has_copyfile_env
                    && line_has_unguarded_tar_create(trimmed)
                {
                    findings.push(gha_finding(
                        "CORE_GHA_TAR_MACOS_METADATA",
                        Severity::Warning,
                        file,
                        line_no,
                        "`tar` archive creation in workflow `run:` script omits `COPYFILE_DISABLE=1` / `--no-mac-metadata`.",
                        "macOS BSD `tar` embeds `._*` AppleDouble resource-fork entries inside release tarballs, breaking Linux/Windows unpackers and archive verifiers.",
                        "Use `COPYFILE_DISABLE=1 tar ...` or pass `--no-mac-metadata` (or set `COPYFILE_DISABLE: \"1\"` in step `env:`).",
                        trimmed,
                    ));
                }
            }
        }

        if let Some(after_run) = strip_yaml_run_key(trimmed) {
            if after_run == "|" || after_run == "|-" || after_run == ">" || after_run == ">-" {
                run_block_indent = Some(indent);
            } else {
                if check_injection && line_has_untrusted_interpolation(after_run) {
                    findings.push(gha_finding(
                        "CORE_GHA_TEMPLATE_INJECTION",
                        Severity::Error,
                        file,
                        line_no,
                        "Untrusted GitHub event expression `${{ ... }}` interpolated directly into a workflow `run:` shell command.",
                        "Attackers controlling issue/PR titles, bodies, branch names, or comments can inject arbitrary shell commands into CI.",
                        "Bind `${{ ... }}` to an `env:` variable first and reference it safely via double-quoted `\"$VAR\"` inside `run:`.",
                        trimmed,
                    ));
                }
                if check_tar_metadata
                    && !workflow_has_copyfile_env
                    && line_has_unguarded_tar_create(after_run)
                {
                    findings.push(gha_finding(
                        "CORE_GHA_TAR_MACOS_METADATA",
                        Severity::Warning,
                        file,
                        line_no,
                        "`tar` archive creation in workflow `run:` command omits `COPYFILE_DISABLE=1` / `--no-mac-metadata`.",
                        "macOS BSD `tar` embeds `._*` AppleDouble resource-fork entries inside release tarballs, breaking Linux/Windows unpackers and archive verifiers.",
                        "Use `COPYFILE_DISABLE=1 tar ...` or pass `--no-mac-metadata` (or set `COPYFILE_DISABLE: \"1\"` in step `env:`).",
                        trimmed,
                    ));
                }
            }
        }

        if check_trigger_perms {
            let normalized = strip_inline_yaml_comment(trimmed);
            if has_write_all_permissions(normalized) {
                findings.push(gha_finding(
                    "CORE_GHA_UNSAFE_TRIGGER_OR_PERMS",
                    Severity::Warning,
                    file,
                    line_no,
                    "Workflow grants overly broad `permissions: write-all`.",
                    "`write-all` gives every step read/write access across contents, packages, actions, and secrets.",
                    "Follow least privilege: declare `permissions: {}` at workflow top and grant only the exact job permissions needed (e.g. `contents: read`).",
                    trimmed,
                ));
            }
            if contains_yaml_key_token(normalized, "pull_request_target") {
                has_pull_request_target = true;
            }
            if pr_head_checkout_line.is_none() && is_pr_head_ref_line(normalized) {
                pr_head_checkout_line = Some((line_no, trimmed.to_string()));
            }
        }
    }

    if check_trigger_perms
        && has_pull_request_target
        && let Some((line_no, snip)) = pr_head_checkout_line
    {
        findings.push(gha_finding(
            "CORE_GHA_UNSAFE_TRIGGER_OR_PERMS",
            Severity::Warning,
            file,
            line_no,
            "Workflow uses `pull_request_target` while checking out untrusted PR head ref/SHA.",
            "`pull_request_target` runs with base-repo write tokens and secrets; checking out untrusted fork code allows secret exfiltration.",
            "Switch to `pull_request` for untrusted code execution, or avoid checking out `github.event.pull_request.head.*` under `pull_request_target`.",
            &snip,
        ));
    }
}

fn strip_yaml_run_key(trimmed: &str) -> Option<&str> {
    let candidate = trimmed.strip_prefix("- ").map_or(trimmed, str::trim_start);
    let rest = candidate.strip_prefix("run:")?;
    Some(rest.trim())
}

fn line_has_unguarded_tar_create(line: &str) -> bool {
    if line.contains("COPYFILE_DISABLE=1") || line.contains("--no-mac-metadata") {
        return false;
    }
    let words: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || matches!(c, '&' | '|' | ';'))
        .filter(|w| !w.is_empty())
        .collect();
    for (idx, word) in words.iter().enumerate() {
        if *word != "tar" {
            continue;
        }
        let Some(flag) = words.get(idx + 1).copied() else {
            continue;
        };
        if flag.starts_with("--create") {
            return true;
        }
        let bare = flag.strip_prefix('-').unwrap_or(flag);
        if bare.starts_with('c')
            && bare
                .bytes()
                .all(|b| matches!(b, b'c' | b'z' | b'j' | b'J' | b'v' | b'f' | b'p' | b'C'))
        {
            return true;
        }
    }
    false
}

fn line_has_untrusted_interpolation(text: &str) -> bool {
    let mut from = 0usize;
    while let Some(rel) = text[from..].find("${{") {
        let expr_start = from + rel + 3;
        let Some(end_rel) = text[expr_start..].find("}}") else {
            break;
        };
        let expr = &text[expr_start..expr_start + end_rel];
        if UNTRUSTED_GHA_CONTEXTS.iter().any(|ctx| expr.contains(ctx)) {
            return true;
        }
        from = expr_start + end_rel + 2;
    }
    false
}

fn strip_inline_yaml_comment(trimmed: &str) -> &str {
    trimmed.split('#').next().unwrap_or(trimmed).trim()
}

fn has_write_all_permissions(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix("permissions:") else {
        return false;
    };
    let val = rest.trim().trim_matches(['\'', '"']).trim();
    val == "write-all"
}

fn contains_yaml_key_token(trimmed: &str, key: &str) -> bool {
    trimmed
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|tok| tok == key)
}

fn is_pr_head_ref_line(trimmed: &str) -> bool {
    trimmed.starts_with("ref:")
        && (trimmed.contains("github.event.pull_request.head.")
            || trimmed.contains("github.head_ref"))
}

#[expect(
    clippy::too_many_arguments,
    reason = "Shared internal constructor avoids repeating Finding struct literals for GHA rules"
)]
fn gha_finding(
    rule_id: &str,
    severity: Severity,
    file: &ScannedFile,
    line: usize,
    what: &str,
    why: &str,
    fix: &str,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: Lang::Agnostic,
        layer: Layer::StaticD0,
        severity,
        file: file.rel_path.clone(),
        line,
        what: what.to_string(),
        why: why.to_string(),
        fix: fix.to_string(),
        snippet: snippet.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_contract::types::FileScope;
    use core_scanner_test_helper::make_workflow;

    mod core_scanner_test_helper {
        use crate::walker::{ScannedFile, new_scanned_file};
        use core_contract::types::{FileScope, Lang};

        pub(super) fn make_workflow(path: &str) -> ScannedFile {
            new_scanned_file(
                path.to_string(),
                path.into(),
                Lang::Agnostic,
                FileScope::Production,
            )
        }
    }

    #[test]
    fn catches_script_injection_and_allows_env_indirection() {
        let bad = "on: pull_request\njobs:\n  t:\n    steps:\n      - run: |\n          echo \"${{ github.event.pull_request.title }}\"\n";
        let good = "on: pull_request\njobs:\n  t:\n    steps:\n      - env:\n          PR_TITLE: ${{ github.event.pull_request.title }}\n        run: |\n          printf '%s\\n' \"$PR_TITLE\"\n";
        let file = make_workflow(".github/workflows/pr.yml");
        let disabled = BTreeSet::new();

        let mut bad_hits = Vec::new();
        scan_gha_workflow(&file, bad, &disabled, &mut bad_hits);
        assert_eq!(bad_hits.len(), 1);
        assert_eq!(bad_hits[0].rule_id, "CORE_GHA_TEMPLATE_INJECTION");

        let mut good_hits = Vec::new();
        scan_gha_workflow(&file, good, &disabled, &mut good_hits);
        assert!(good_hits.is_empty(), "unexpected hits: {good_hits:?}");
        assert_ne!(FileScope::Test, FileScope::Production);
    }

    #[test]
    fn catches_write_all_and_unsafe_pull_request_target_checkout() {
        let wf = "on: pull_request_target\npermissions: write-all\njobs:\n  ci:\n    steps:\n      - uses: actions/checkout@v4\n        with:\n          ref: ${{ github.event.pull_request.head.sha }}\n";
        let file = make_workflow(".github/workflows/ci.yml");
        let mut hits = Vec::new();
        scan_gha_workflow(&file, wf, &BTreeSet::new(), &mut hits);
        assert_eq!(hits.len(), 2);
        assert!(
            hits.iter()
                .all(|f| f.rule_id == "CORE_GHA_UNSAFE_TRIGGER_OR_PERMS")
        );
    }

    #[test]
    fn catches_unguarded_tar_archive_creation_and_allows_copyfile_disable() {
        let bad =
            "on: push\njobs:\n  pkg:\n    steps:\n      - run: cd dist && tar czf app.tar.gz app\n";
        let good = "on: push\njobs:\n  pkg:\n    steps:\n      - run: cd dist && COPYFILE_DISABLE=1 tar czf app.tar.gz app\n";
        let file = make_workflow(".github/workflows/release.yml");
        let disabled = BTreeSet::new();

        let mut bad_hits = Vec::new();
        scan_gha_workflow(&file, bad, &disabled, &mut bad_hits);
        assert_eq!(bad_hits.len(), 1);
        assert_eq!(bad_hits[0].rule_id, "CORE_GHA_TAR_MACOS_METADATA");

        let mut good_hits = Vec::new();
        scan_gha_workflow(&file, good, &disabled, &mut good_hits);
        assert!(good_hits.is_empty(), "unexpected hits: {good_hits:?}");
    }
}
