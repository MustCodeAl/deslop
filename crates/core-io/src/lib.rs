//! Symlink-safe atomic writes, path normalization, terminal sanitization, styling, and bounded subprocesses.

mod exec;
mod fs;
pub mod style;

pub use crate::exec::{CommandOutput, probe_tool, run_command_bounded, run_command_bounded_env};
pub use crate::fs::{atomic_write, normalize_rel_path, sanitize_terminal_text};
pub use crate::style::{Style, Tone};
