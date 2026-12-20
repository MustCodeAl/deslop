//! Orchestration engine dispatching check, gate, doctor, and init across language packs.

mod companion_antislop;
mod companion_deep_tools;
mod companion_deslop_please;
mod companion_findings;
mod companion_rust_ecosystem;
mod companion_tokensave;
mod companion_util;
mod doctor_companions;
pub mod pack;
pub mod runner;
pub mod selftest;
mod selftest_fixtures;
pub mod step_exec;
