//! Companion toolchain & agent probes for `deslop doctor` (`mise`, `tokensave`, `anti-slop`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::pack::{DoctorCheck, ProbeLevel};

/// Probes optional workspace companions (`mise`, `tokensave`, and `anti-slop`).
#[must_use]
pub(crate) fn probe_companions(root: &Path) -> Vec<DoctorCheck> {
    vec![
        probe_mise(root),
        probe_tokensave(root),
        probe_antislop(root),
    ]
}

fn probe_mise(root: &Path) -> DoctorCheck {
    match core_io::probe_tool("mise", "--version", root) {
        Some(ver) => {
            let project_cfg = ["mise.toml", ".mise.toml"]
                .iter()
                .find(|rel| root.join(rel).is_file())
                .copied();
            let has_mbx_opt = mise_has_mr_boxington(root);
            let detail = match (project_cfg, has_mbx_opt) {
                (Some(cfg), true) => format!("{ver}; {cfg} present (mr_boxington = true)"),
                (Some(cfg), false) => format!("{ver}; {cfg} present"),
                (None, true) => format!("{ver}; global mr_boxington = true enabled"),
                (None, false) => format!("{ver}; no project mise.toml (optional)"),
            };
            DoctorCheck {
                name: "mise".to_string(),
                level: ProbeLevel::Healthy,
                observation: detail,
                action: String::new(),
            }
        }
        None => DoctorCheck {
            name: "mise".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install `mise` (https://mise.jdx.dev) for reproducible polyglot toolchains and optional native `mr-boxington` integration.".to_string(),
        },
    }
}

fn mise_has_mr_boxington(root: &Path) -> bool {
    let mut candidates = vec![root.join("mise.toml"), root.join(".mise.toml")];
    if let Some(home) = home_dir() {
        candidates.push(home.join(".config/mise/config.toml"));
    }
    candidates.into_iter().any(|path| {
        fs::read_to_string(path).is_ok_and(|raw| {
            raw.lines().any(|line| {
                let clean = line.split('#').next().unwrap_or("");
                clean.contains("mr_boxington") && clean.contains("true")
            })
        })
    })
}

fn probe_tokensave(root: &Path) -> DoctorCheck {
    match core_io::probe_tool("tokensave", "--version", root) {
        Some(ver) if root.join(".tokensave").is_dir() => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Healthy,
            observation: format!("{ver}; project graph initialized (.tokensave/)"),
            action: String::new(),
        },
        Some(ver) => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Degraded,
            observation: format!("{ver}; project not indexed yet"),
            action: "Run `tokensave init` to build the local semantic code graph (.tokensave/) and `tokensave install` to wire coding agents.".to_string(),
        },
        None => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install `tokensave` (`cargo install tokensave` or `brew install aovestdipaperino/tap/tokensave`) for local semantic code-graph MCP intelligence.".to_string(),
        },
    }
}

fn probe_antislop(root: &Path) -> DoctorCheck {
    let project_markers = [
        ".agents/skills/antislop/SKILL.md",
        ".claude/skills/antislop/SKILL.md",
        ".cursor/skills/antislop/SKILL.md",
        ".codex/skills/antislop/SKILL.md",
        "skills/antislop/SKILL.md",
        "antislop.md",
    ];
    if let Some(found) = project_markers.iter().find(|rel| root.join(rel).is_file()) {
        let design_note = if root.join("DESIGN.md").is_file() {
            "DESIGN.md present"
        } else {
            "add DESIGN.md for UI visual direction"
        };
        return DoctorCheck {
            name: "anti-slop".to_string(),
            level: ProbeLevel::Healthy,
            observation: format!("installed in project ({found}; {design_note})"),
            action: String::new(),
        };
    }

    if let Some(home) = home_dir() {
        let global_markers = [
            home.join(".agents/skills/antislop/SKILL.md"),
            home.join(".config/antislop/settings.json"),
        ];
        if let Some(found) = global_markers.iter().find(|p| p.is_file()) {
            return DoctorCheck {
                name: "anti-slop".to_string(),
                level: ProbeLevel::Healthy,
                observation: format!("installed globally ({})", found.display()),
                action: String::new(),
            };
        }
    }

    DoctorCheck {
        name: "anti-slop".to_string(),
        level: ProbeLevel::Degraded,
        observation: "not installed".to_string(),
        action: "Install `anti-slop` for AI UI, copy, accessibility, and code-comment filtering: `npx antislop-ai` or `agy plugin install https://github.com/miqdadbadjuber/anti-slop`.".to_string(),
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}
