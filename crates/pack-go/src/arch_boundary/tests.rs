use std::fs;
use std::path::PathBuf;

use core_contract::types::RepoConfig;
use core_scanner::walker::discover_files;

use super::check_go_arch_boundaries;

#[test]
fn nested_monorepo_go_module_with_dot_free_name_enforces_boundaries() {
    let root: PathBuf =
        std::env::temp_dir().join(format!("deslop-go-arch-nested-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let ui = root.join("ui");
    fs::create_dir_all(ui.join("internal/theme")).expect("mkdir theme");
    fs::create_dir_all(ui.join("internal/source")).expect("mkdir source");
    fs::create_dir_all(ui.join("internal/app")).expect("mkdir app");

    fs::write(ui.join("go.mod"), "module ragazzi-ui\n\ngo 1.24\n").expect("write go.mod");
    fs::write(
        ui.join(".go-arch-lint.yml"),
        r#"version: 3
workdir: .
allow:
  depOnAnyVendor: true
components:
  theme:
    in: internal/theme
  source:
    in: internal/source
  app:
    in: internal/app
  main:
    in: "."
deps:
  source:
    mayDependOn: [theme]
  app:
    mayDependOn: [theme, source]
  main:
    mayDependOn: [app]
"#,
    )
    .expect("write arch yml");

    fs::write(
        ui.join("main.go"),
        "package main\n\nimport _ \"ragazzi-ui/internal/app\"\n\nfunc main() {}\n",
    )
    .expect("write main.go");
    fs::write(
        ui.join("internal/theme/tokens.go"),
        "package theme\n\nimport _ \"ragazzi-ui/internal/app\"\n",
    )
    .expect("write theme");
    fs::write(
        ui.join("internal/source/rpc.go"),
        "package source\n\nimport _ \"ragazzi-ui/internal/theme\"\n",
    )
    .expect("write source");
    fs::write(
        ui.join("internal/app/shell.go"),
        "package app\n\nimport _ \"ragazzi-ui/internal/source\"\n",
    )
    .expect("write app");

    let cfg = RepoConfig::default();
    let files = discover_files(&root, &cfg);
    let findings = check_go_arch_boundaries(&root, &files);
    let _ = fs::remove_dir_all(&root);

    assert_eq!(findings.len(), 1, "unexpected findings: {findings:?}");
    assert_eq!(findings[0].file, "ui/internal/theme/tokens.go");
    assert!(
        findings[0].what.contains("ragazzi-ui/internal/app"),
        "finding: {:?}",
        findings[0]
    );
}
