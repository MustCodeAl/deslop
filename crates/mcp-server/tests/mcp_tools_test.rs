//! Integration tests for MCP tool execution, structured triage output, and governance guards.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mcp_server::tools::execute_tool;
use pack_rust::RustPack;
use serde_json::{Map, Value, json};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(1);

fn temp_repo(label: &str) -> PathBuf {
    let seq = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "deslop-mcp-test-{label}-{}-{seq}",
        std::process::id()
    ));
    if dir.exists() {
        assert!(fs::remove_dir_all(&dir).is_ok());
    }
    assert!(fs::create_dir_all(dir.join("src")).is_ok());
    dir
}

fn cleanup_dir(dir: &Path) {
    if dir.exists() {
        assert!(fs::remove_dir_all(dir).is_ok());
    }
}

fn cwd_args(root: &Path, extra: &[(&str, Value)]) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("cwd".to_string(), json!(root.to_string_lossy()));
    for (k, v) in extra {
        map.insert((*k).to_string(), v.clone());
    }
    map
}

#[test]
fn deslop_check_returns_by_file_batch_hints_and_why() {
    let root = temp_repo("check-hints");
    assert!(
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .is_ok()
    );
    assert!(
        fs::write(
            root.join("src/lib.rs"),
            "pub fn a(v: Option<i32>) -> i32 { v.unwrap() }\npub fn b(v: Option<i32>) -> i32 { v.unwrap() }\n",
        )
        .is_ok()
    );

    let rust = RustPack;
    let packs: [&dyn core_runner::pack::LanguagePack; 1] = [&rust];
    let args = cwd_args(&root, &[("strict", json!(true))]);
    let res = execute_tool("deslop_check", Some(&args), &packs, &[]);

    assert!(res.is_error, "strict check on unwrap() should fail");
    assert!(res.structured.is_some());
    if let Some(structured) = res.structured {
        assert!(
            structured["by_file"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
            "expected non-empty by_file triage grouping"
        );
        assert!(
            structured["batch_hints"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
            "expected non-empty batch_hints"
        );
        assert_eq!(
            structured["batch_hints"][0]["tool_recipes"]["edit_order"],
            "bottom_up"
        );
        assert!(structured["batch_hints"][0]["targets"][0]["lines_desc"].is_array());
        assert!(structured["batch_hints"][0]["targets"][0]["inspect_cmd"].is_string());
        assert!(structured["concurrency_plan"]["waves"].is_array());
        assert!(structured["concurrency_plan"]["hazards"].is_array());

        let first = &structured["findings"][0];
        assert!(first["why"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(first["fix"].as_str().is_some_and(|s| !s.is_empty()));
    }

    cleanup_dir(&root);
}

#[test]
fn deslop_waive_is_blocked_via_mcp_governance() {
    let rust = RustPack;
    let packs: [&dyn core_runner::pack::LanguagePack; 1] = [&rust];
    let res = execute_tool("deslop_waive", None, &packs, &[]);
    assert!(res.is_error);
    assert!(res.text.contains("human-only governance"));
    assert!(res.structured.is_none());
}

#[test]
fn unknown_mcp_tool_returns_clear_error() {
    let rust = RustPack;
    let packs: [&dyn core_runner::pack::LanguagePack; 1] = [&rust];
    let res = execute_tool("deslop_nonexistent", None, &packs, &[]);
    assert!(res.is_error);
    assert!(res.text.contains("Unknown MCP tool"));
}

#[test]
fn deslop_rules_and_summary_only_check_succeed() {
    let root = temp_repo("rules-summary");
    assert!(
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"clean\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .is_ok()
    );
    assert!(
        fs::write(
            root.join("src/lib.rs"),
            "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
        )
        .is_ok()
    );

    let rust = RustPack;
    let packs: [&dyn core_runner::pack::LanguagePack; 1] = [&rust];

    let rules_res = execute_tool("deslop_rules", None, &packs, &[]);
    assert!(!rules_res.is_error);
    assert!(rules_res.structured.is_some());

    let args = cwd_args(&root, &[("summary_only", json!(true))]);
    let check_res = execute_tool("deslop_check", Some(&args), &packs, &[]);
    assert!(!check_res.is_error);
    assert!(check_res.text.starts_with("Summary:"));

    cleanup_dir(&root);
}

#[test]
fn deslop_check_supports_rule_and_file_filters() {
    let root = temp_repo("rule-file-filter");
    assert!(
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"filt\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .is_ok()
    );
    assert!(
        fs::write(
            root.join("src/lib.rs"),
            "pub fn a(v: Option<i32>) -> i32 { v.unwrap() }\n",
        )
        .is_ok()
    );
    let rust = RustPack;
    let packs: [&dyn core_runner::pack::LanguagePack; 1] = [&rust];

    let no_match = cwd_args(
        &root,
        &[("rule", json!("NONEXISTENT_RULE")), ("strict", json!(true))],
    );
    let res = execute_tool("deslop_check", Some(&no_match), &packs, &[]);
    assert!(
        !res.is_error,
        "filtered check with zero matches should pass"
    );
    if let Some(s) = res.structured {
        assert_eq!(s["errors"], 0);
        assert_eq!(s["findings"].as_array().map(Vec::len), Some(0));
    }

    let file_match = cwd_args(
        &root,
        &[("file", json!("src/lib.rs")), ("strict", json!(true))],
    );
    let res2 = execute_tool("deslop_check", Some(&file_match), &packs, &[]);
    assert!(res2.is_error, "matching file with unwrap should fail");
    if let Some(s) = res2.structured {
        assert_eq!(s["findings"][0]["priority"], "P1");
        assert_eq!(s["batch_hints"][0]["priority"], "P1");
    }

    cleanup_dir(&root);
}
