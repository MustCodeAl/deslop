//! Environment diagnostics (`deslop doctor`) and dry-run-first starter setup (`deslop init`) for Rust.

use std::path::Path;

use core_io::{probe_tool, run_command_bounded};
use core_runner::pack::{DoctorCheck, InitAction, InitExecutable, ProbeLevel};

use crate::doctor_cache::{
    check_mbx_integration, check_rustc_wrapper_conflict, check_worktree_and_build_cache,
};

/// Probes Rust toolchain binaries, `deslopfy`, `mbx`, and `RUSTC_WRAPPER` conflicts.
#[must_use]
pub fn probe_rust_environment(root: &Path) -> Vec<DoctorCheck> {
    let mut checks = Vec::new();

    std::thread::scope(|scope| {
        let h_rustc = scope.spawn(|| {
            probe_required(
                "rustc",
                "--version",
                root,
                "Install Rust via https://rustup.rs",
            )
        });
        let h_cargo = scope
            .spawn(|| probe_required("cargo", "--version", root, "Install Cargo alongside rustup"));
        let h_fmt = scope
            .spawn(|| probe_optional("rustfmt", "--version", root, "rustup component add rustfmt"));
        let h_clippy = scope.spawn(|| {
            probe_optional(
                "cargo-clippy",
                "--version",
                root,
                "rustup component add clippy",
            )
        });
        let h_deny = scope.spawn(|| {
            probe_optional(
                "cargo-deny",
                "--version",
                root,
                "cargo install cargo-deny --locked",
            )
        });
        let h_audit = scope.spawn(|| {
            probe_optional(
                "cargo-audit",
                "--version",
                root,
                "cargo install cargo-audit --locked",
            )
        });
        let h_geiger = scope.spawn(|| {
            probe_optional(
                "cargo-geiger",
                "--version",
                root,
                "cargo install cargo-geiger --locked",
            )
        });
        let h_llvm_cov = scope.spawn(|| {
            probe_optional(
                "cargo-llvm-cov",
                "--version",
                root,
                "cargo install cargo-llvm-cov --locked && rustup component add llvm-tools-preview",
            )
        });
        let h_careful = scope.spawn(|| {
            probe_optional(
                "cargo-careful",
                "--version",
                root,
                "cargo install cargo-careful --locked && rustup component add rust-src --toolchain nightly",
            )
        });
        let h_mutants = scope.spawn(|| {
            probe_optional(
                "cargo-mutants",
                "--version",
                root,
                "cargo install cargo-mutants --locked",
            )
        });
        let h_anneal = scope.spawn(|| {
            probe_optional(
                "cargo-anneal",
                "--version",
                root,
                "cargo install --locked cargo-anneal && cargo anneal setup",
            )
        });
        let h_hakari = scope.spawn(|| {
            probe_optional(
                "cargo-hakari",
                "--version",
                root,
                "cargo install cargo-hakari --locked",
            )
        });
        let h_vet = scope.spawn(|| {
            probe_optional(
                "cargo-vet",
                "--version",
                root,
                "cargo install cargo-vet --locked",
            )
        });
        let h_machete = scope.spawn(|| {
            if let Some(ver) = probe_tool("cargo-shear", "--version", root) {
                DoctorCheck {
                    name: "cargo-shear".to_string(),
                    level: ProbeLevel::Healthy,
                    observation: ver,
                    action: String::new(),
                }
            } else {
                probe_optional(
                    "cargo-machete",
                    "--version",
                    root,
                    "cargo install cargo-shear --locked (or cargo-machete)",
                )
            }
        });
        let h_nextest = scope.spawn(|| {
            probe_optional(
                "cargo-nextest",
                "--version",
                root,
                "cargo install cargo-nextest --locked",
            )
        });
        let h_deslop_please = scope.spawn(|| {
            if let Some(ver) = probe_tool("deslop-please", "--version", root) {
                DoctorCheck {
                    name: "deslop-please".to_string(),
                    level: ProbeLevel::Healthy,
                    observation: ver,
                    action: String::new(),
                }
            } else {
                DoctorCheck {
                    name: "deslop-please".to_string(),
                    level: ProbeLevel::Degraded,
                    observation: "not installed".to_string(),
                    action: "Install via `cargo install deslop-please --locked` for v0.3+ multi-language module-cycle, field-leak, and time-in-test checks.".to_string(),
                }
            }
        });
        let h_deslopfy = scope.spawn(|| probe_deslopfy(root));
        let h_ra = scope.spawn(|| {
            probe_optional(
                "rust-analyzer",
                "--version",
                root,
                "rustup component add rust-analyzer",
            )
        });
        let h_mbx = scope.spawn(|| check_mbx_integration(root));
        let h_wrapper = scope.spawn(|| check_rustc_wrapper_conflict(root));
        let h_worktree = scope.spawn(|| check_worktree_and_build_cache(root));
        let h_lints = scope.spawn(|| probe_beautifulrust_lints(root));

        for handle in [
            h_rustc,
            h_cargo,
            h_fmt,
            h_clippy,
            h_deny,
            h_audit,
            h_geiger,
            h_llvm_cov,
            h_careful,
            h_mutants,
            h_anneal,
            h_hakari,
            h_vet,
            h_machete,
            h_nextest,
            h_deslop_please,
            h_deslopfy,
            h_ra,
            h_mbx,
            h_wrapper,
            h_worktree,
            h_lints,
        ] {
            if let Ok(item) = handle.join() {
                checks.push(item);
            }
        }
    });

    if crate::build_gate::repo_has_kani_proofs(root) {
        checks.push(probe_optional(
            "cargo-kani",
            "--version",
            root,
            "cargo install --locked kani-verifier && cargo kani setup",
        ));
    }

    if crate::build_gate::repo_has_semver_target(root) {
        checks.push(probe_optional(
            "cargo-semver-checks",
            "--version",
            root,
            "cargo install cargo-semver-checks --locked",
        ));
    }

    checks
}

/// Proposes starter config files and git hooks for a Rust repository.
#[must_use]
pub fn plan_rust_init(root: &Path) -> Vec<InitAction> {
    let candidates = [
        (
            "clippy.toml",
            "BeautifulRust clippy.toml: enforces zero raw boolean parameters while permitting unwrap/expect/panic/dbg/print inside unit tests.",
            "max-fn-params-bools = 0\nallow-unwrap-in-tests = true\nallow-expect-in-tests = true\nallow-panic-in-tests = true\nallow-dbg-in-tests = true\nallow-print-in-tests = true\n",
            InitExecutable::Regular,
        ),
        (
            "deny.toml",
            "Restricts dependencies to permissive licenses and flags multiple versions or unknown registries.",
            "[graph]\nall-features = true\n\n[advisories]\nversion = 2\nyanked = \"warn\"\n\n[licenses]\nversion = 2\nallow = [\"MIT\", \"Apache-2.0\", \"BSD-2-Clause\", \"BSD-3-Clause\", \"ISC\", \"Unicode-3.0\", \"Zlib\"]\n\n[bans]\nmultiple-versions = \"warn\"\nwildcards = \"deny\"\nallow-wildcard-paths = true\n",
            InitExecutable::Regular,
        ),
        (
            "deslop.toml",
            "Configures deslop languages, max production file lines, and module layer order.",
            "languages = [\"rust\"]\nmax_prod_file_lines = 500\nlayer_order = [\"core\", \"pack\", \"ai\", \"cli\", \"mcp\"]\nexclude_dirs = []\ndisabled_rules = []\n",
            InitExecutable::Regular,
        ),
        (
            ".deslop/rust-lints.toml",
            "Idiomatic [workspace.lints] starter snippet (paste into Cargo.toml) enforcing #[expect], SAFETY comments, and zero unwrap/transmute.",
            STARTER_RUST_LINTS_TOML,
            InitExecutable::Regular,
        ),
        (
            ".deslop/hooks/post-edit.sh",
            "Sub-second D0 check hook runnable by agents after editing Rust files.",
            "#!/bin/sh\nset -eu\ndeslop check --changed --strict\n",
            InitExecutable::Script,
        ),
    ];

    candidates
        .into_iter()
        .map(|(rel_path, purpose, content, executable)| {
            let exists = root.join(rel_path).is_file();
            InitAction {
                rel_path: rel_path.to_string(),
                purpose: purpose.to_string(),
                disposition: if exists {
                    "keep".to_string()
                } else {
                    "create".to_string()
                },
                content: content.to_string(),
                executable,
            }
        })
        .collect()
}

fn probe_beautifulrust_lints(root: &Path) -> DoctorCheck {
    let manifest_path = root.join("Cargo.toml");
    let Ok(text) = std::fs::read_to_string(&manifest_path) else {
        return DoctorCheck {
            name: "beautifulrust-lints".to_string(),
            level: ProbeLevel::Healthy,
            observation: "no root Cargo.toml".to_string(),
            action: String::new(),
        };
    };
    let has_lints = text.contains("[lints.") || text.contains("[workspace.lints.");
    if has_lints {
        DoctorCheck {
            name: "beautifulrust-lints".to_string(),
            level: ProbeLevel::Healthy,
            observation: "Cargo.toml defines [lints] / [workspace.lints]".to_string(),
            action: String::new(),
        }
    } else {
        DoctorCheck {
            name: "beautifulrust-lints".to_string(),
            level: ProbeLevel::Degraded,
            observation: "Cargo.toml has no [lints] or [workspace.lints] table".to_string(),
            action: "Run `deslop init --apply` and paste `.deslop/rust-lints.toml` (BeautifulRust lints/lints.toml) into Cargo.toml.".to_string(),
        }
    }
}

fn probe_deslopfy(root: &Path) -> DoctorCheck {
    if let Some(ver) = probe_tool("cargo-deslopfy", "--version", root) {
        return DoctorCheck {
            name: "deslopfy".to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        };
    }
    let ok = run_command_bounded("cargo", &["deslopfy", "--help"], root, 3_000)
        .is_ok_and(|o| o.exit_code == Some(0));
    if ok {
        DoctorCheck {
            name: "deslopfy".to_string(),
            level: ProbeLevel::Healthy,
            observation: "available via `cargo deslopfy`".to_string(),
            action: String::new(),
        }
    } else {
        DoctorCheck {
            name: "deslopfy".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install via `cargo install deslopfy --locked` (https://github.com/Miki000000/deslopfy) for deterministic AI-slop and bug-prone Rust linting.".to_string(),
        }
    }
}

fn probe_required(cmd: &str, arg: &str, root: &Path, fix: &str) -> DoctorCheck {
    match probe_tool(cmd, arg, root) {
        Some(ver) => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        None => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Blocking,
            observation: "missing from PATH".to_string(),
            action: format!("Required tool '{cmd}' is missing. {fix}."),
        },
    }
}

fn probe_optional(cmd: &str, arg: &str, root: &Path, install: &str) -> DoctorCheck {
    match probe_tool(cmd, arg, root) {
        Some(ver) => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        None => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: format!(
                "Optional tool '{cmd}' is missing; install with `{install}` so full gates pass cleanly."
            ),
        },
    }
}

const STARTER_RUST_LINTS_TOML: &str = "\
# BeautifulRust idiomatic lints starter (https://github.com/morganlinton/BeautifulRust)
# Paste [lints.*] or [workspace.lints.*] into Cargo.toml (requires rust-version >= 1.81)
[workspace.lints.rust]
unsafe_code = \"forbid\"
unsafe_op_in_unsafe_fn = \"deny\"
missing_debug_implementations = \"warn\"
unreachable_pub = \"warn\"

[workspace.lints.clippy]
unwrap_used = \"deny\"
expect_used = \"deny\"
panic = \"deny\"
panic_in_result_fn = \"deny\"
dbg_macro = \"deny\"
todo = \"deny\"
unimplemented = \"deny\"
undocumented_unsafe_blocks = \"deny\"
allow_attributes = \"deny\"
allow_attributes_without_reason = \"deny\"
await_holding_lock = \"deny\"
fn_params_excessive_bools = \"deny\"
struct_excessive_bools = \"deny\"
clone_on_ref_ptr = \"deny\"
rc_buffer = \"deny\"
map_err_ignore = \"warn\"
missing_assert_message = \"warn\"
exhaustive_enums = \"warn\"
cast_possible_truncation = \"warn\"
cast_sign_loss = \"warn\"
cast_possible_wrap = \"warn\"
cast_precision_loss = \"warn\"
string_add = \"warn\"
missing_errors_doc = \"warn\"
missing_panics_doc = \"warn\"
";
