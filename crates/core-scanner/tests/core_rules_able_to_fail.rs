//! Able-to-fail fixture tests verifying all `CORE_*` rules fail on broken inputs and pass on clean code.

use std::collections::BTreeSet;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use core_contract::types::{FileScope, Lang, RepoConfig};
use core_scanner::rules::{CORE_RULES, CoreScanOutput, scan_core};
use core_scanner::walker::new_scanned_file;

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn scan_single_file(
    rel: &str,
    body: &str,
    lang: Lang,
    max_lines: usize,
) -> Result<CoreScanOutput, String> {
    let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("deslop-core-int-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let full = dir.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&full, body).map_err(|e| e.to_string())?;
    let file = new_scanned_file(rel.to_string(), full, lang, FileScope::Production);
    let cfg = RepoConfig {
        max_prod_file_lines: max_lines,
        ..RepoConfig::default()
    };
    let out = scan_core(&dir, &[file], &cfg);
    let _ = fs::remove_dir_all(&dir);
    Ok(out)
}

fn scan_single_rust(rel: &str, body: &str, max_lines: usize) -> Result<CoreScanOutput, String> {
    scan_single_file(rel, body, Lang::Rust, max_lines)
}

#[test]
fn core_rules_fail_on_bad_code_and_pass_on_good_code() {
    let secret_bad = format!("const K: &str = \"{}{}\";", "ghp_", "abcdefghijklmnop");
    let bad = scan_single_rust(
        "src/lib.rs",
        &format!(
            "{secret_bad}\nfn f() {{ let _ = std::fs::write(\"secret.json\", b\"x\"); let _ = Err(\"error\"); }}\n"
        ),
        1,
    )
    .unwrap();
    let rules: BTreeSet<&str> = bad.findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(rules.contains("CORE_HARDCODED_SECRET"));
    assert!(rules.contains("CORE_LARGE_FILE"));
    assert!(rules.contains("CORE_NON_ATOMIC_SECRET_WRITE"));
    assert!(rules.contains("CORE_CRYPTIC_ERROR_COPY"));

    let good = scan_single_rust(
        "src/lib.rs",
        "fn ok() -> Result<(), String> { Err(\"Failed reading config file '/etc/app.toml': permission denied.\".into()) }\n",
        50,
    )
    .unwrap();
    assert!(
        good.findings.is_empty(),
        "expected clean scan, got {:?}",
        good.findings
    );
}

#[test]
fn core_trivial_waiver_rejects_placeholder_and_honors_valid() {
    let bad = scan_single_rust(
        "src/lib.rs",
        "// deslop:allow RUST_PROD_UNWRAP reason=\"fix\"\nfn f() {}\n",
        50,
    )
    .unwrap();
    assert!(
        bad.findings
            .iter()
            .any(|f| f.rule_id == "CORE_TRIVIAL_WAIVER")
    );
    assert!(bad.inline_waivers.is_empty());

    let good = scan_single_rust(
        "src/lib.rs",
        "// deslop:allow RUST_PROD_UNWRAP reason=\"Static compile-time constant guarantees valid regex\"\nfn f() {}\n",
        50,
    )
    .unwrap();
    assert!(good.findings.is_empty());
    assert_eq!(good.inline_waivers.len(), 1);
}

#[test]
fn core_rules_catalog_has_self_explanatory_copy() {
    for spec in CORE_RULES {
        assert!(spec.summary.len() >= 16, "short summary for {}", spec.id);
        assert!(spec.why.len() >= 16, "short why for {}", spec.id);
        assert!(spec.fix.len() >= 16, "short fix for {}", spec.id);
    }
}

#[test]
fn core_large_file_ignores_agnostic_non_source_files() {
    let long_readme = "documentation line\n".repeat(600);
    let out = scan_single_file("README.md", &long_readme, Lang::Agnostic, 500).unwrap();
    assert!(
        !out.findings.iter().any(|f| f.rule_id == "CORE_LARGE_FILE"),
        "expected no CORE_LARGE_FILE on README.md, got {:?}",
        out.findings
    );
}

#[test]
fn custom_rules_in_deslop_toml_enforce_project_patterns_and_respect_waivers() {
    use core_contract::config::load_repo_config;

    let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("deslop-custom-rule-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("deslop.toml"),
        r#"
[[custom_rules]]
id = "PROJ_NO_RAW_SQL"
lang = "rust"
severity = "error"
forbid = "raw_sql("
glob = "src/**"
exclude_glob = "src/db/**"
summary = "Disallows raw_sql() outside the typed repository module."
why = "Untyped raw SQL helpers bypass query sanitization and typed DTO decoding."
fix = "Move queries into src/db/ and invoke typed repository helpers."
"#,
    )
    .unwrap();
    let cfg = load_repo_config(&dir).unwrap();

    let bad_path = dir.join("src/handler.rs");
    fs::write(&bad_path, "fn run() { raw_sql(\"SELECT 1\"); }\n").unwrap();
    let bad_file = new_scanned_file(
        "src/handler.rs".to_string(),
        bad_path,
        Lang::Rust,
        FileScope::Production,
    );

    let exempt_path = dir.join("src/db/repo.rs");
    fs::create_dir_all(dir.join("src/db")).unwrap();
    fs::write(&exempt_path, "fn run() { raw_sql(\"SELECT 1\"); }\n").unwrap();
    let exempt_file = new_scanned_file(
        "src/db/repo.rs".to_string(),
        exempt_path,
        Lang::Rust,
        FileScope::Production,
    );

    let out = scan_core(&dir, &[bad_file, exempt_file], &cfg);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(out.findings.len(), 1, "findings: {:?}", out.findings);
    assert_eq!(out.findings[0].rule_id, "PROJ_NO_RAW_SQL");
    assert_eq!(out.findings[0].file, "src/handler.rs");
}

#[test]
fn custom_rules_support_forbid_any_and_multiple_exclude_globs() {
    use core_contract::config::load_repo_config;

    let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("deslop-custom-multi-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/seed")).unwrap();
    fs::write(
        dir.join("deslop.toml"),
        r#"
[[custom_rules]]
id = "PROJ_NO_HARDCODED_ID"
severity = "error"
forbid_any = ["\"ayuta\"", "\"scholar\""]
exclude_globs = ["src/seed/**", "src/aliases.rs"]
summary = "Disallows hardcoded identity literals outside seed tables."
why = "Branching on entity names blocks user-defined roles and decks."
fix = "Use capability flags or declarative settings instead of IDs."
"#,
    )
    .unwrap();
    let cfg = load_repo_config(&dir).unwrap();

    let bad_path = dir.join("src/dispatch.rs");
    fs::write(
        &bad_path,
        "fn pick() { let who = \"scholar\"; let _ = who; }\n",
    )
    .unwrap();
    let seed_path = dir.join("src/seed/defaults.rs");
    fs::write(
        &seed_path,
        "fn seed() { let who = \"ayuta\"; let _ = who; }\n",
    )
    .unwrap();
    let alias_path = dir.join("src/aliases.rs");
    fs::write(
        &alias_path,
        "fn alias() { let who = \"scholar\"; let _ = who; }\n",
    )
    .unwrap();

    let out = scan_core(
        &dir,
        &[
            new_scanned_file(
                "src/dispatch.rs".into(),
                bad_path,
                Lang::Rust,
                FileScope::Production,
            ),
            new_scanned_file(
                "src/seed/defaults.rs".into(),
                seed_path,
                Lang::Rust,
                FileScope::Production,
            ),
            new_scanned_file(
                "src/aliases.rs".into(),
                alias_path,
                Lang::Rust,
                FileScope::Production,
            ),
        ],
        &cfg,
    );
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(out.findings.len(), 1, "findings: {:?}", out.findings);
    assert_eq!(out.findings[0].rule_id, "PROJ_NO_HARDCODED_ID");
    assert_eq!(out.findings[0].file, "src/dispatch.rs");
}
