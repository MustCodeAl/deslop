//! Workspace metadata extraction and Markdown rendering for `deslop ai crate-context`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;

/// Metadata for a single workspace or standalone crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceCrateInfo {
    /// Cargo package name.
    pub name: String,
    /// Relative path to crate directory (e.g. `.` or `crates/pack-rust`).
    pub rel_dir: String,
    /// `lib`, `bin`, or `lib+bin`.
    pub kind: &'static str,
    /// Declared `[features]` keys.
    pub features: Vec<String>,
    /// Internal workspace crate dependencies declared by this package.
    pub internal_deps: Vec<String>,
}

use crate::crate_guides::EcosystemGuide;

/// Workspace-wide toolchain, lint policy, profile, and config signals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspacePolicySummary {
    /// Pinned toolchain channel from `rust-toolchain.toml`, if present.
    pub toolchain_channel: Option<String>,
    /// Cargo dependency resolver version (`"2"`, `"3"`, etc.).
    pub resolver: Option<String>,
    /// Key `[workspace.lints.rust]` entries (e.g. `unsafe_code = "forbid"`).
    pub rust_lints: Vec<String>,
    /// Denied `[workspace.lints.clippy]` lint names.
    pub denied_clippy_lints: Vec<String>,
    /// Notable `[profile.*]` tuning hints (e.g. `release: lto=thin, panic=abort`).
    pub profile_notes: Vec<String>,
    /// Enforced `crate_order` layering from `deslop.toml`, if configured.
    pub crate_order: Vec<String>,
    /// Detected repo config/tooling files (`mise.toml`, `deslop.toml`, `clippy.toml`, etc.).
    pub detected_configs: Vec<&'static str>,
}

#[derive(Deserialize)]
struct ToolchainDoc {
    toolchain: Option<ToolchainSection>,
}

#[derive(Deserialize)]
struct ToolchainSection {
    channel: Option<String>,
}

#[derive(Deserialize)]
struct DeslopConfigSummary {
    crate_order: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct RootCargoExtraDoc {
    workspace: Option<WsExtraSection>,
    profile: Option<BTreeMap<String, toml::Value>>,
}

#[derive(Deserialize)]
struct WsExtraSection {
    resolver: Option<String>,
    lints: Option<WsLintsSection>,
}

#[derive(Deserialize)]
struct WsLintsSection {
    rust: Option<BTreeMap<String, toml::Value>>,
    clippy: Option<BTreeMap<String, toml::Value>>,
}

/// Inspects `Cargo.toml`, `rust-toolchain.toml`, `deslop.toml`, and standard config files offline.
#[must_use]
pub(crate) fn inspect_workspace_policy(root: &Path) -> WorkspacePolicySummary {
    let mut policy = WorkspacePolicySummary::default();

    if let Ok(raw) = fs::read_to_string(root.join("rust-toolchain.toml"))
        && let Ok(doc) = toml::from_str::<ToolchainDoc>(&raw)
    {
        policy.toolchain_channel = doc.toolchain.and_then(|t| t.channel);
    }

    if let Ok(raw) = fs::read_to_string(root.join("deslop.toml"))
        && let Ok(doc) = toml::from_str::<DeslopConfigSummary>(&raw)
    {
        policy.crate_order = doc.crate_order.unwrap_or_default();
    }

    if let Ok(raw) = fs::read_to_string(root.join("Cargo.toml"))
        && let Ok(doc) = toml::from_str::<RootCargoExtraDoc>(&raw)
    {
        if let Some(ws) = doc.workspace {
            policy.resolver = ws.resolver;
            if let Some(lints) = ws.lints {
                if let Some(rust_map) = lints.rust {
                    for (name, val) in rust_map {
                        if let Some(level) = lint_level(&val) {
                            policy.rust_lints.push(format!("{name}={level}"));
                        }
                    }
                }
                if let Some(clippy_map) = lints.clippy {
                    for (name, val) in clippy_map {
                        if matches!(lint_level(&val), Some("deny" | "forbid")) {
                            policy.denied_clippy_lints.push(name);
                        }
                    }
                }
            }
        }
        if let Some(profiles) = doc.profile {
            for (prof_name, val) in profiles {
                if let Some(summary) = summarize_profile(&prof_name, &val) {
                    policy.profile_notes.push(summary);
                }
            }
        }
    }

    for candidate in [
        "deslop.toml",
        "mise.toml",
        "clippy.toml",
        "rustfmt.toml",
        "deny.toml",
        "rust-toolchain.toml",
        ".antigravity-plugin/plugin.json",
    ] {
        if root.join(candidate).is_file() {
            policy.detected_configs.push(candidate);
        }
    }

    policy
}

fn lint_level(val: &toml::Value) -> Option<&str> {
    if let Some(s) = val.as_str() {
        return Some(s);
    }
    val.as_table()
        .and_then(|t| t.get("level"))
        .and_then(toml::Value::as_str)
}

fn summarize_profile(name: &str, val: &toml::Value) -> Option<String> {
    let tbl = val.as_table()?;
    let mut bits = Vec::new();
    if let Some(lto) = tbl.get("lto") {
        bits.push(format!("lto={}", format_toml_scalar(lto)));
    }
    if let Some(opt) = tbl.get("opt-level") {
        bits.push(format!("opt-level={}", format_toml_scalar(opt)));
    }
    if let Some(cgu) = tbl.get("codegen-units") {
        bits.push(format!("codegen-units={}", format_toml_scalar(cgu)));
    }
    if let Some(panic_mode) = tbl.get("panic") {
        bits.push(format!("panic={}", format_toml_scalar(panic_mode)));
    }
    if let Some(dbg) = tbl.get("debug") {
        bits.push(format!("debug={}", format_toml_scalar(dbg)));
    }
    if let Some(pkg) = tbl.get("package").and_then(toml::Value::as_table)
        && let Some(star_opt) = pkg
            .get("*")
            .and_then(toml::Value::as_table)
            .and_then(|s| s.get("opt-level"))
    {
        bits.push(format!("deps.opt-level={}", format_toml_scalar(star_opt)));
    }
    if bits.is_empty() {
        None
    } else {
        Some(format!("`{name}` ({})", bits.join(", ")))
    }
}

fn format_toml_scalar(val: &toml::Value) -> String {
    match val {
        toml::Value::String(s) => s.clone(),
        toml::Value::Integer(n) => n.to_string(),
        toml::Value::Boolean(b) => b.to_string(),
        _ => "custom".to_string(),
    }
}

/// Renders the rich offline Markdown crate-context guide written to `.deslop/crate-context.md`.
#[must_use]
pub(crate) fn render_crate_context_markdown(
    edition: Option<&str>,
    rust_version: Option<&str>,
    policy: &WorkspacePolicySummary,
    workspace_crates: &[WorkspaceCrateInfo],
    direct_deps: &BTreeMap<String, Option<String>>,
    dep_features: &BTreeMap<String, BTreeSet<String>>,
    matched_guides: &[EcosystemGuide],
) -> String {
    let mut out = String::from("# Project Crate Context\n\n");
    out.push_str(&format!(
        "- **Edition**: {}\n- **MSRV (`rust-version`)**: {}\n",
        edition.unwrap_or("unspecified"),
        rust_version.unwrap_or("unspecified")
    ));
    if let Some(ref channel) = policy.toolchain_channel {
        out.push_str(&format!("- **Pinned Toolchain**: `{channel}`\n"));
    }
    if let Some(ref resolver) = policy.resolver {
        out.push_str(&format!("- **Cargo Resolver**: `{resolver}`\n"));
    }
    if !policy.detected_configs.is_empty() {
        out.push_str(&format!(
            "- **Config & Tooling Files**: {}\n",
            policy
                .detected_configs
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !policy.profile_notes.is_empty() {
        out.push_str(&format!(
            "- **Build Profiles**: {}\n",
            policy.profile_notes.join("; ")
        ));
    }
    if !policy.rust_lints.is_empty() || !policy.denied_clippy_lints.is_empty() {
        out.push_str("\n## Workspace Lint Guardrails\n");
        if !policy.rust_lints.is_empty() {
            out.push_str(&format!(
                "- **Rust lints**: {}\n",
                policy
                    .rust_lints
                    .iter()
                    .map(|l| format!("`{l}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !policy.denied_clippy_lints.is_empty() {
            out.push_str(&format!(
                "- **Denied Clippy lints**: {}\n",
                policy
                    .denied_clippy_lints
                    .iter()
                    .map(|l| format!("`{l}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    if !policy.crate_order.is_empty() {
        out.push_str(&format!(
            "\n## Enforced Crate Layering (`deslop.toml`)\n- Bottom-to-top order (lower crates must never depend on higher crates): {}\n",
            policy
                .crate_order
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(" -> ")
        ));
    }
    if !workspace_crates.is_empty() {
        out.push_str("\n## Workspace Crates\n");
        for c in workspace_crates {
            let feat_note = if c.features.is_empty() {
                String::new()
            } else {
                format!(" | features: {}", c.features.join(", "))
            };
            let dep_note = if c.internal_deps.is_empty() {
                String::new()
            } else {
                format!(" | workspace deps: {}", c.internal_deps.join(", "))
            };
            out.push_str(&format!(
                "- `{}` (`{}`, `{}`){feat_note}{dep_note}\n",
                c.name, c.kind, c.rel_dir
            ));
        }
    }
    out.push_str("\n## Direct Dependencies\n");
    if direct_deps.is_empty() {
        out.push_str("- None\n");
    } else {
        for (name, ver) in direct_deps {
            let v = ver.as_deref().unwrap_or("workspace/git/path");
            let feat_suffix = dep_features
                .get(name)
                .filter(|fs| !fs.is_empty())
                .map(|fs| {
                    let list: Vec<&str> = fs.iter().map(String::as_str).collect();
                    format!(" (features: `{}`)", list.join(", "))
                })
                .unwrap_or_default();
            out.push_str(&format!("- `{name}`: `{v}`{feat_suffix}\n"));
        }
    }
    out.push_str("\n## Ecosystem Guidance & Exemptions\n");
    if matched_guides.is_empty() {
        out.push_str(
            "- Pure `std` project: enforce strict `rust-best-practices` without external framework exemptions.\n",
        );
    } else {
        for g in matched_guides {
            out.push_str(&format!(
                "\n### {} (matched: {})\n{}\n",
                g.family,
                g.matched_crates.join(", "),
                g.rationale
            ));
            for rule in &g.rules {
                out.push_str(&format!("- {rule}\n"));
            }
        }
    }
    out
}
