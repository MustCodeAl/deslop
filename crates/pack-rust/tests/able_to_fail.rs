//! "Able to fail" verification proof for all 47 Rust static D0 rules.
//! Every rule MUST fail on its broken fixture AND stay silent on its clean counterpart.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use core_contract::config::load_repo_config;
use core_contract::types::{Finding, RepoConfig};
use core_runner::pack::{LanguagePack, ScanContext};
use core_scanner::walker::discover_files;
use pack_rust::RustPack;
use pack_rust::rules_catalog::RUST_RULES;

static FIXTURE_SEQ: AtomicU64 = AtomicU64::new(0);

fn scan_fixture(files: &[(&str, &str)]) -> Result<Vec<Finding>, String> {
    let seq = FIXTURE_SEQ.fetch_add(1, Ordering::Relaxed);
    let root: PathBuf =
        std::env::temp_dir().join(format!("deslop-rust-atf-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    for (rel, body) in files {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&full, body).map_err(|e| e.to_string())?;
    }
    let cfg = load_repo_config(&root)?;
    let discovered = discover_files(&root, &cfg);
    let pack = RustPack;
    let ctx = ScanContext {
        root: &root,
        files: &discovered,
        config: &cfg,
    };
    let findings = pack.scan_static(&ctx).findings;
    let _ = fs::remove_dir_all(&root);
    Ok(findings)
}

#[test]
fn all_47_rust_rules_prove_able_to_fail_and_pass_clean() {
    let probes = RustPack.rule_probes();
    let tested_ids: BTreeSet<&str> = probes.iter().map(|p| p.rule_id).collect();
    let catalog_ids: BTreeSet<&str> = RUST_RULES.iter().map(|r| r.id).collect();
    assert_eq!(
        tested_ids, catalog_ids,
        "Every rule in RUST_RULES must have a RuleProbe"
    );

    for probe in probes {
        let bad_hits = scan_fixture(probe.bad_files).unwrap();
        assert!(
            bad_hits.iter().any(|f| f.rule_id == probe.rule_id),
            "Rule {} failed to fire on broken fixture",
            probe.rule_id
        );

        let good_hits = scan_fixture(probe.good_files).unwrap();
        assert!(
            !good_hits.iter().any(|f| f.rule_id == probe.rule_id),
            "Rule {} false-fired on clean fixture\nFindings: {good_hits:?}",
            probe.rule_id
        );
    }
}

#[test]
fn nested_test_attribute_inside_cfg_test_does_not_trigger_prod_unwrap() {
    let src = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn a() {}\n    fn helper() { None::<i32>.unwrap(); }\n}\n";
    let hits = scan_fixture(&[("src/lib.rs", src)]).unwrap();
    assert!(
        !hits.iter().any(|f| f.rule_id == "RUST_PROD_UNWRAP"),
        "unexpected RUST_PROD_UNWRAP inside #[cfg(test)]: {hits:?}"
    );
}

#[test]
fn blocking_in_async_catches_imported_std_fs_and_allows_tokio_fs() {
    let bad = "use std::fs;\nasync fn f() { let _ = fs::read_to_string(\"a\"); }\n";
    let bad_hits = scan_fixture(&[("src/lib.rs", bad)]).unwrap();
    assert!(
        bad_hits
            .iter()
            .any(|f| f.rule_id == "RUST_BLOCKING_IN_ASYNC"),
        "expected RUST_BLOCKING_IN_ASYNC for imported std::fs: {bad_hits:?}"
    );

    let good = "use tokio::fs;\nasync fn f() { let _ = tokio::fs::read_to_string(\"a\"); }\n";
    let good_hits = scan_fixture(&[("src/lib.rs", good)]).unwrap();
    assert!(
        !good_hits
            .iter()
            .any(|f| f.rule_id == "RUST_BLOCKING_IN_ASYNC"),
        "unexpected RUST_BLOCKING_IN_ASYNC for tokio::fs: {good_hits:?}"
    );
}

#[test]
fn sqlite_deferred_tx_ignores_non_rusqlite_transaction_methods() {
    let clean = "fn f(db: &OtherDb) { let _tx = db.transaction(); }\n";
    let clean_hits = scan_fixture(&[("src/lib.rs", clean)]).unwrap();
    assert!(
        !clean_hits
            .iter()
            .any(|f| f.rule_id == "RUST_SQLITE_DEFERRED_TX"),
        "unexpected RUST_SQLITE_DEFERRED_TX on non-rusqlite .transaction(): {clean_hits:?}"
    );

    let bad =
        "use rusqlite::Connection;\nfn f(conn: &Connection) { let _tx = conn.transaction(); }\n";
    let bad_hits = scan_fixture(&[("src/lib.rs", bad)]).unwrap();
    assert!(
        bad_hits
            .iter()
            .any(|f| f.rule_id == "RUST_SQLITE_DEFERRED_TX"),
        "expected RUST_SQLITE_DEFERRED_TX on rusqlite .transaction(): {bad_hits:?}"
    );
}

#[test]
fn single_pass_scan_counts_production_assumptions_and_skips_test_regions() {
    let dir = std::env::temp_dir().join(format!("deslop-assump-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/lib.rs"),
        r#"#[allow(dead_code, reason = "fixture keeps unused helper for layout tests")]
fn helper() {}
pub fn raw(p: *const u8) -> u8 {
    // SAFETY: caller guarantees p is valid for reads.
    unsafe { *p }
}
#[cfg(test)]
mod tests {
    #[allow(dead_code)]
    fn t() { unsafe {} }
}
"#,
    )
    .unwrap();

    let cfg = RepoConfig::default();
    let discovered = discover_files(&dir, &cfg);
    let ctx = ScanContext {
        root: &dir,
        files: &discovered,
        config: &cfg,
    };
    let scan = RustPack.scan_static(&ctx);
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(scan.assumptions.allow_attributes, 1);
    assert_eq!(scan.assumptions.unsafe_blocks, 1);
    assert_eq!(scan.assumptions.ffi_externs, 0);
    assert_eq!(scan.assumptions.inline_asm, 0);
}

#[test]
fn uncached_regex_allows_lazy_helpers_and_local_caches_while_catching_direct_calls() {
    let clean = r#"
use std::sync::{LazyLock, Mutex};
static LIST: LazyLock<Vec<Regex>> = LazyLock::new(|| compile_all(&["a"]));
fn compile_one(pat: &str) -> Option<Regex> {
    Regex::new(pat).ok()
}
fn compile_all(pats: &[&str]) -> Vec<Regex> {
    pats.iter().filter_map(compile_one).collect()
}
fn with_local_cache(pat: &str) -> Option<Regex> {
    static CACHE: LazyLock<Mutex<Vec<Regex>>> = LazyLock::new(|| Mutex::new(Vec::new()));
    let _g = CACHE.lock();
    Regex::new(pat).ok()
}
#[cfg(test)]
mod tests {
    use super::compile_one;
    #[test]
    fn unit_calls_helper() {
        let _ = compile_one("a");
    }
}
"#;
    let clean_hits = scan_fixture(&[("src/lib.rs", clean)]).unwrap();
    assert!(
        !clean_hits
            .iter()
            .any(|f| f.rule_id == "RUST_UNCACHED_REGEX"),
        "unexpected RUST_UNCACHED_REGEX false positive: {clean_hits:?}"
    );

    let bad = r#"
fn helper() -> Option<Regex> { Regex::new("^[a-z]+$").ok() }
pub fn handle() -> Option<Regex> { helper() }
"#;
    let bad_hits = scan_fixture(&[("src/lib.rs", bad)]).unwrap();
    assert!(
        bad_hits.iter().any(|f| f.rule_id == "RUST_UNCACHED_REGEX"),
        "expected RUST_UNCACHED_REGEX on non-lazy helper: {bad_hits:?}"
    );

    let unrelated_lazy_bad = r#"
use std::sync::{LazyLock, Mutex};
fn compile_each() -> Option<Regex> {
    static OTHER: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));
    let _g = OTHER.lock();
    Regex::new("^[0-9]+$").ok()
}
"#;
    let unrelated_hits = scan_fixture(&[("src/lib.rs", unrelated_lazy_bad)]).unwrap();
    assert!(
        unrelated_hits
            .iter()
            .any(|f| f.rule_id == "RUST_UNCACHED_REGEX"),
        "expected RUST_UNCACHED_REGEX when local LazyLock is unrelated to Regex: {unrelated_hits:?}"
    );
}

#[test]
fn field_report_precision_regressions_avoid_false_positives() {
    let lib_rs = r#"
use std::sync::LazyLock;

#[cfg(test)]
mod child_tests;

#[cfg(unix)]
#[path = "custom_mod.rs"]
mod custom_mod;

static SEL: LazyLock<String> = LazyLock::new(|| {
    Some("ok".to_string()).expect("constant selector is valid")
});

/// # Safety
/// Caller must ensure pointer is valid, aligned, and initialized for reads.
pub unsafe fn read_valid(ptr: *const u8) -> u8 {
    // SAFETY: Caller upholds the documented `# Safety` preconditions.
    unsafe { *ptr }
}

pub fn compile_user_regex(pattern: &str) -> Result<regex::Regex, regex::Error> {
    regex::Regex::new(pattern)
}

pub fn propagate_and_discard(w: &mut std::fs::File) -> std::io::Result<()> {
    let _ = std::io::Write::write(w, b"hi")?;
    Ok(())
}

pub struct Wrapper(String);
impl From<&String> for Wrapper {
    fn from(s: &String) -> Self {
        Self(s.clone())
    }
}
"#;
    let child_tests_rs = r#"
pub fn helper() {
    let _ = Some(1).unwrap();
    panic!("test-only helper");
}
"#;
    let hits = scan_fixture(&[
        ("src/lib.rs", lib_rs),
        ("src/child_tests.rs", child_tests_rs),
    ])
    .unwrap();
    let bad: Vec<_> = hits
        .iter()
        .filter(|f| {
            matches!(
                f.rule_id.as_str(),
                "RUST_PROD_UNWRAP"
                    | "RUST_PROD_PANIC"
                    | "RUST_UNDOCUMENTED_UNSAFE"
                    | "RUST_MISSING_MOD_FILE"
                    | "RUST_UNCACHED_REGEX"
                    | "RUST_SILENT_ERROR_DROP"
                    | "RUST_BORROWED_OWNED_PARAM"
            )
        })
        .collect();
    assert!(bad.is_empty(), "unexpected false positives: {bad:?}");
}

#[test]
fn v05_precision_fixes_eliminate_broad_allow_bin_test_and_expect_false_positives() {
    let bin_root = r#"
#[cfg(test)]
mod man;

#[allow(unused_braces, unused_imports, reason = "macro expansion produces nested braces")]
fn macro_wrapper() -> i32 {
    { 1 }
}

struct Page;
impl Page {
    fn expect(&self) -> Self { Self }
    fn timeout(self) {}
}

struct Parser;
impl Parser {
    fn expect(&self, _ch: char) -> Result<(), ()> { Ok(()) }
}

pub fn builders_and_parsers(page: &Page, parser: &Parser) -> Result<(), ()> {
    page.expect().timeout();
    parser.expect(']')?;
    Ok(())
}

#[expect(clippy::expect_used, reason = "constant pattern is validated by unit tests")]
pub fn justified_fn() -> i32 {
    Some(42).expect("constant is always Some")
}

pub fn justified_stmt() -> i32 {
    #[expect(clippy::expect_used, reason = "constant literal always serializes to JSON")]
    let v = Some(7).expect("always Some");
    v
}

#[expect(
    clippy::disallowed_methods,
    reason = "centralized process-wide registry lock recovery helper"
)]
pub fn justified_poison_recovery(m: &std::sync::Mutex<i32>) -> i32 {
    *m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn main() {}
"#;
    let man_test_mod = r#"
pub fn verify_man_page() {
    let _ = Some(1).expect("test-only man generator");
    panic!("man page mismatch in test");
}
"#;
    let hits = scan_fixture(&[
        ("crates/cli/src/mcp_server.rs", bin_root),
        ("crates/cli/src/man.rs", man_test_mod),
    ])
    .unwrap();
    let fp: Vec<_> = hits
        .iter()
        .filter(|f| {
            matches!(
                f.rule_id.as_str(),
                "RUST_BROAD_ALLOW"
                    | "RUST_PROD_UNWRAP"
                    | "RUST_PROD_PANIC"
                    | "RUST_POISON_INTO_INNER"
            )
        })
        .collect();
    assert!(fp.is_empty(), "unexpected v0.5 false positives: {fp:?}");

    // Negative checks: bare broad `unused`, leaked statement-level expect, and Drop expect still fail.
    let bad_src = r#"
#[allow(unused, reason = "broad lint group must still be rejected")]
fn broad() {}

fn leaked_stmt_expect(x: Option<i32>) -> i32 {
    #[expect(clippy::expect_used, reason = "only justifies the first constant")]
    let _a = Some(1).expect("const");
    x.expect("must still be flagged")
}

struct Guard;
impl Drop for Guard {
    #[expect(clippy::expect_used, reason = "drop panics are never exempted")]
    fn drop(&mut self) {
        let _ = Some(1).expect("boom in drop");
    }
}
"#;
    let bad_hits = scan_fixture(&[("src/main.rs", bad_src)]).unwrap();
    assert!(bad_hits.iter().any(|f| f.rule_id == "RUST_BROAD_ALLOW"));
    assert!(bad_hits.iter().any(|f| f.rule_id == "RUST_PROD_UNWRAP"));
    assert!(bad_hits.iter().any(|f| f.rule_id == "RUST_DROP_PANIC"));
}
