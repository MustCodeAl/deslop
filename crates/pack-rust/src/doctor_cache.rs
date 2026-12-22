//! Compiler-wrapper, `mr-boxington` (`mbx`), and multi-worktree build-cache probes.

use std::fs;
use std::path::{Path, PathBuf};

use core_io::{probe_tool, run_command_bounded};
use core_runner::pack::{DoctorCheck, ProbeLevel};

/// Detects conflicting `RUSTC_WRAPPER` settings or missing wrapper executables.
pub(crate) fn check_rustc_wrapper_conflict(root: &Path) -> DoctorCheck {
    let env_val = std::env::var("RUSTC_WRAPPER")
        .ok()
        .filter(|s| !s.is_empty());
    let proj_val = read_rustc_wrapper(&root.join(".cargo/config.toml"));
    let home_val = home_dir().and_then(|h| read_rustc_wrapper(&h.join(".cargo/config.toml")));
    let mbx_active = is_mbx_active(root);

    match (env_val, proj_val, home_val) {
        (Some(env_w), Some(proj_w), _) if env_w != proj_w => DoctorCheck {
            name: "rustc_wrapper".to_string(),
            level: ProbeLevel::Blocking,
            observation: format!(
                "conflict: env RUSTC_WRAPPER='{env_w}' vs .cargo/config.toml '{proj_w}'"
            ),
            action: "Unset RUSTC_WRAPPER in your shell or align .cargo/config.toml so Cargo does not thrash incremental caches.".to_string(),
        },
        (_, Some(proj_w), Some(home_w)) if proj_w != home_w => DoctorCheck {
            name: "rustc_wrapper".to_string(),
            level: ProbeLevel::Degraded,
            observation: format!("differs: project '{proj_w}' vs ~/.cargo/config.toml '{home_w}'"),
            action: "Align build.rustc-wrapper between project and global Cargo config if builds recompile unexpectedly.".to_string(),
        },
        (Some(w), _, _) | (_, Some(w), _) | (_, _, Some(w)) => {
            if !wrapper_executable_exists(&w, root) {
                DoctorCheck {
                    name: "rustc_wrapper".to_string(),
                    level: ProbeLevel::Blocking,
                    observation: format!("configured '{w}' was not found on PATH"),
                    action: format!(
                        "Install `{w}` or unset `RUSTC_WRAPPER` / remove `rustc-wrapper` from Cargo config so `cargo` builds can invoke rustc."
                    ),
                }
            } else if mbx_active && !w.contains("mbx") {
                DoctorCheck {
                    name: "rustc_wrapper".to_string(),
                    level: ProbeLevel::Degraded,
                    observation: format!(
                        "wrapper '{w}' is set alongside active mr-boxington (mbx) integration"
                    ),
                    action: "Unset `RUSTC_WRAPPER` / remove `build.rustc-wrapper` when using `mbx` so mr-boxington manages Cargo caching without double-wrapping.".to_string(),
                }
            } else {
                DoctorCheck {
                    name: "rustc_wrapper".to_string(),
                    level: ProbeLevel::Healthy,
                    observation: format!("consistent ({w})"),
                    action: String::new(),
                }
            }
        }
        (None, None, None) => DoctorCheck {
            name: "rustc_wrapper".to_string(),
            level: ProbeLevel::Healthy,
            observation: "none configured (clean)".to_string(),
            action: String::new(),
        },
    }
}

/// Checks `mr-boxington` (`mbx`) installation and Cargo shim/integration health.
pub(crate) fn check_mbx_integration(root: &Path) -> DoctorCheck {
    match probe_tool("mbx", "--version", root) {
        Some(ver) => {
            let doctor_ok = run_command_bounded("mbx", &["doctor"], root, 3_000)
                .is_ok_and(|o| o.exit_code == Some(0));
            if doctor_ok {
                DoctorCheck {
                    name: "mbx".to_string(),
                    level: ProbeLevel::Healthy,
                    observation: format!("{ver}; `mbx doctor` passed (shared Cargo build cache active)"),
                    action: String::new(),
                }
            } else {
                DoctorCheck {
                    name: "mbx".to_string(),
                    level: ProbeLevel::Degraded,
                    observation: format!("{ver} installed, but `mbx doctor` reported setup issues"),
                    action: "Run `mbx setup` and `mbx doctor` to wire Cargo to mr-boxington (https://mr-boxington.jdx.dev/setup).".to_string(),
                }
            }
        }
        None => DoctorCheck {
            name: "mbx".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install mr-boxington (`cargo install mbx --locked && mbx setup` or via https://mr-boxington.jdx.dev/setup) to share Cargo builds across worktrees and bound target/ disk usage.".to_string(),
        },
    }
}

/// Checks multi-worktree Cargo target contention and shared build cache readiness (`mbx`, `kache`, `sccache`).
pub(crate) fn check_worktree_and_build_cache(root: &Path) -> DoctorCheck {
    let worktree_count =
        run_command_bounded("git", &["worktree", "list", "--porcelain"], root, 3_000)
            .ok()
            .filter(|o| o.exit_code == Some(0))
            .map_or(0, |o| {
                o.stdout
                    .lines()
                    .filter(|l| l.starts_with("worktree "))
                    .count()
            });
    let shared_target = std::env::var("CARGO_TARGET_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| read_cargo_config_key(&root.join(".cargo/config.toml"), "target-dir"));
    let mbx = probe_tool("mbx", "--version", root);
    let kache = probe_tool("kache", "--version", root);
    let sccache = probe_tool("sccache", "--version", root);

    if worktree_count > 1 && shared_target.is_some() {
        return DoctorCheck {
            name: "worktree_cache".to_string(),
            level: ProbeLevel::Degraded,
            observation: format!(
                "{worktree_count} git worktrees share CARGO_TARGET_DIR ({})",
                shared_target.unwrap_or_default()
            ),
            action: "Unset shared `CARGO_TARGET_DIR` and use `mbx` (`cargo install mbx --locked && mbx setup`) or `kache` to avoid Cargo directory locks and duplicate builds across agent worktrees.".to_string(),
        };
    }

    if worktree_count > 1 && mbx.is_none() && kache.is_none() && sccache.is_none() {
        return DoctorCheck {
            name: "worktree_cache".to_string(),
            level: ProbeLevel::Degraded,
            observation: format!(
                "{worktree_count} git worktrees detected without mbx, kache, or sccache"
            ),
            action: "Install `mbx` (`cargo install mbx --locked && mbx setup`) to reuse Cargo compiler outputs across worktrees.".to_string(),
        };
    }

    let cache_note = match (mbx, kache, sccache) {
        (Some(m), _, _) => format!("mbx ready ({m})"),
        (None, Some(k), _) => format!("kache ready ({k})"),
        (None, None, Some(s)) => format!("sccache ready ({s})"),
        (None, None, None) => "single-worktree local target/".to_string(),
    };
    DoctorCheck {
        name: "worktree_cache".to_string(),
        level: ProbeLevel::Healthy,
        observation: format!("{} worktree(s), {cache_note}", worktree_count.max(1)),
        action: String::new(),
    }
}

fn is_mbx_active(root: &Path) -> bool {
    probe_tool("mbx", "--version", root).is_some()
        && run_command_bounded("mbx", &["doctor"], root, 3_000)
            .is_ok_and(|o| o.exit_code == Some(0))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn wrapper_executable_exists(wrapper: &str, root: &Path) -> bool {
    let p = Path::new(wrapper);
    if p.is_absolute() || wrapper.contains('/') {
        return p.is_file();
    }
    probe_tool(wrapper, "--version", root).is_some()
        || run_command_bounded("which", &[wrapper], root, 2_000)
            .is_ok_and(|o| o.exit_code == Some(0))
}

fn read_cargo_config_key(path: &Path, target_key: &str) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let clean = line.split('#').next().unwrap_or("").trim();
        if let Some((k, v)) = clean.split_once('=')
            && k.trim() == target_key
        {
            return Some(v.trim().trim_matches('"').trim_matches('\'').to_string());
        }
    }
    None
}

fn read_rustc_wrapper(path: &Path) -> Option<String> {
    read_cargo_config_key(path, "rustc-wrapper")
}
