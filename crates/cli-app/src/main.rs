//! `deslop` CLI entrypoint.

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod args;
mod args_mcp;
mod args_sub;
mod args_types;
mod cmd_ai;
mod cmd_arch;
mod cmd_mcp;
mod cmd_mcp_config;
mod cmd_receipt;
mod cmd_rust;
mod commands;
mod help;
mod io_out;

use std::process::ExitCode;

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let code = commands::dispatch(&raw_args);
    let byte = u8::try_from(code.clamp(0, 255)).unwrap_or(1);
    ExitCode::from(byte)
}
