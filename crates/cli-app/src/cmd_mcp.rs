//! CLI handlers for `deslop mcp` (`serve`, `print`, `status`, `install`, `uninstall`).

use std::path::Path;

use core_io::{Style, Tone, probe_tool, run_command_bounded};
use core_runner::pack::LanguagePack;
use serde_json::{Map, Value, json};

use crate::args_mcp::{
    CliOutput, McpAction, McpClientFilter, McpDryRun, McpProvider, McpScope, McpTokensaveMode,
};
use crate::cmd_mcp_config::{McpMutateOp, check_json_mcp_status, home_dir, mutate_json_config};
use crate::help::all_help_pages;
use crate::io_out::{write_err, write_out};

pub(crate) fn handle_mcp_action(action: McpAction, packs: &[&dyn LanguagePack]) -> i32 {
    match action {
        McpAction::Serve => match mcp_server::run_stdio_server(packs, all_help_pages()) {
            Ok(()) => 0,
            Err(err) => {
                write_err(&format!("MCP server error: {err}\n"));
                1
            }
        },
        McpAction::Print { client, tokensave } => handle_mcp_print(client, tokensave),
        McpAction::Status { output } => handle_mcp_status(output),
        McpAction::Install {
            provider,
            scope,
            dry_run,
            output,
        } => handle_mcp_mutate(provider, scope, McpMutateOp::Install, dry_run, output),
        McpAction::Uninstall {
            provider,
            scope,
            dry_run,
            output,
        } => handle_mcp_mutate(provider, scope, McpMutateOp::Uninstall, dry_run, output),
    }
}

fn resolved_exe_path() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(ToString::to_string))
        .unwrap_or_else(|| "deslop".to_string())
}

fn handle_mcp_print(client: McpClientFilter, tokensave: McpTokensaveMode) -> i32 {
    let exe = resolved_exe_path();
    let json_snippet = render_json_mcp_snippet(&exe, tokensave);
    let codex_snippet = render_codex_mcp_snippet(&exe, tokensave);

    match client {
        McpClientFilter::Claude => {
            write_out("# Claude Code (.mcp.json or ~/.claude.json)\n");
            write_out(&json_snippet);
        }
        McpClientFilter::Cursor => {
            write_out("# Cursor (.cursor/mcp.json or ~/.cursor/mcp.json)\n");
            write_out(&json_snippet);
        }
        McpClientFilter::Antigravity => {
            write_out(
                "# Google Antigravity (~/.gemini/config/mcp_config.json global or .agents/mcp_config.json workspace)\n",
            );
            write_out(&json_snippet);
        }
        McpClientFilter::Codex => {
            write_out("# OpenAI Codex (~/.codex/config.toml)\n");
            write_out(&codex_snippet);
        }
        McpClientFilter::All => {
            write_out(
                "# Claude Code (.mcp.json) / Cursor (.cursor/mcp.json) / Google Antigravity (~/.gemini/config/mcp_config.json or .agents/mcp_config.json)\n",
            );
            write_out(&json_snippet);
            write_out("\n# OpenAI Codex (~/.codex/config.toml)\n");
            write_out(&codex_snippet);
        }
    }
    0
}

fn render_json_mcp_snippet(exe: &str, tokensave: McpTokensaveMode) -> String {
    let mut servers = Map::new();
    servers.insert(
        "deslop".to_string(),
        json!({
            "type": "stdio",
            "command": exe,
            "args": ["mcp"],
        }),
    );
    if tokensave == McpTokensaveMode::WithTokensave {
        servers.insert(
            "tokensave".to_string(),
            json!({
                "type": "stdio",
                "command": "tokensave",
                "args": ["serve"],
            }),
        );
    }
    let doc = json!({ "mcpServers": Value::Object(servers) });
    format!("{doc:#}\n")
}

fn render_codex_mcp_snippet(exe: &str, tokensave: McpTokensaveMode) -> String {
    let mut out = format!("[mcp_servers.deslop]\ncommand = \"{exe}\"\nargs = [\"mcp\"]\n");
    if tokensave == McpTokensaveMode::WithTokensave {
        out.push_str("\n[mcp_servers.tokensave]\ncommand = \"tokensave\"\nargs = [\"serve\"]\n");
    }
    out
}

fn handle_mcp_status(output: CliOutput) -> i32 {
    let cwd = Path::new(".");
    let style = Style::stdout();
    let cli_providers = [
        ("claude", &["mcp", "get", "deslop"][..]),
        ("codex", &["mcp", "get", "deslop"][..]),
    ];
    let mut rows = Vec::new();
    let mut text = style.section("MCP Registration Status");

    for (cli, args) in cli_providers {
        let installed = probe_tool(cli, "--version", cwd).is_some();
        let (state, detail) = if !installed {
            ("cli-missing", format!("`{cli}` CLI not found on PATH"))
        } else {
            match run_command_bounded(cli, args, cwd, 5_000) {
                Ok(out) if out.exit_code == Some(0) => {
                    ("registered", "deslop MCP server is registered".to_string())
                }
                Ok(_) => (
                    "not-registered",
                    format!("not registered (run `deslop mcp install --provider {cli}`)"),
                ),
                Err(err) => ("error", err),
            }
        };
        push_status_row(&mut text, &mut rows, style, cli, state, &detail);
    }

    let (cur_state, cur_detail) = check_json_mcp_status(
        "cursor",
        &cwd.join(".cursor/mcp.json"),
        home_dir().map(|h| h.join(".cursor/mcp.json")).as_deref(),
    );
    push_status_row(
        &mut text,
        &mut rows,
        style,
        "cursor",
        cur_state,
        &cur_detail,
    );

    let (agy_state, agy_detail) = check_json_mcp_status(
        "antigravity",
        &cwd.join(".agents/mcp_config.json"),
        home_dir()
            .map(|h| h.join(".gemini/config/mcp_config.json"))
            .as_deref(),
    );
    push_status_row(
        &mut text,
        &mut rows,
        style,
        "antigravity",
        agy_state,
        &agy_detail,
    );

    let (ts_state, ts_detail) = check_tokensave_status(cwd);
    push_status_row(
        &mut text,
        &mut rows,
        style,
        "tokensave",
        ts_state,
        &ts_detail,
    );

    if output == CliOutput::Json {
        let obj = json!({ "providers": rows });
        write_out(&format!("{obj:#}\n"));
    } else {
        write_out(&text);
    }
    0
}

fn push_status_row(
    text: &mut String,
    rows: &mut Vec<Value>,
    style: Style,
    provider: &str,
    state: &str,
    detail: &str,
) {
    let badge = match state {
        "registered" | "ready" => style.paint(Tone::GreenBold, &format!("{state:<14}")),
        "not-registered" | "unindexed" => style.paint(Tone::Yellow, &format!("{state:<14}")),
        "error" => style.paint(Tone::RedBold, &format!("{state:<14}")),
        _ => style.paint(Tone::Dim, &format!("{state:<14}")),
    };
    text.push_str(&format!(
        "  {:<12} {badge}  {}\n",
        style.paint(Tone::Bold, provider),
        style.paint(Tone::Dim, detail)
    ));
    rows.push(json!({
        "provider": provider,
        "status": state,
        "detail": detail,
    }));
}

fn check_tokensave_status(cwd: &Path) -> (&'static str, String) {
    match probe_tool("tokensave", "--version", cwd) {
        Some(ver) if cwd.join(".tokensave").is_dir() => (
            "ready",
            format!("{ver}; local code graph initialized (.tokensave/)"),
        ),
        Some(ver) => (
            "unindexed",
            format!("{ver}; run `tokensave init` to index this workspace"),
        ),
        None => (
            "not-installed",
            "install via `cargo install tokensave` for local semantic code-graph MCP tools"
                .to_string(),
        ),
    }
}

fn handle_mcp_mutate(
    provider: McpProvider,
    scope: McpScope,
    op: McpMutateOp,
    dry_run: McpDryRun,
    output: CliOutput,
) -> i32 {
    let exe = resolved_exe_path();
    let cwd = Path::new(".");
    let style = Style::stdout();
    let targets: &[&str] = match provider {
        McpProvider::Claude => &["claude"],
        McpProvider::Codex => &["codex"],
        McpProvider::Cursor => &["cursor"],
        McpProvider::Antigravity => &["antigravity"],
        McpProvider::All => &["claude", "codex", "cursor", "antigravity"],
    };

    let mut results = Vec::new();
    let mut any_error = false;
    let mut text = String::new();

    for &target in targets {
        let (status, rendered_cmd, detail, errored) = match target {
            "antigravity" => mutate_json_config(
                &exe,
                cwd,
                scope,
                op,
                dry_run,
                ".gemini/config/mcp_config.json",
                ".agents/mcp_config.json",
            ),
            "cursor" => mutate_json_config(
                &exe,
                cwd,
                scope,
                op,
                dry_run,
                ".cursor/mcp.json",
                ".cursor/mcp.json",
            ),
            _ => mutate_cli_provider(target, &exe, cwd, scope, op, dry_run),
        };
        if errored {
            any_error = true;
        }
        let badge = match status {
            "ok" => style.paint(Tone::GreenBold, "[ok]"),
            "dry-run" => style.paint(Tone::CyanBold, "[dry-run]"),
            "skipped" => style.paint(Tone::Yellow, "[skipped]"),
            _ => style.paint(Tone::RedBold, "[failed]"),
        };
        text.push_str(&format!(
            "{badge} {}: {detail}\n",
            style.paint(Tone::Bold, target)
        ));
        results.push(json!({
            "provider": target,
            "status": status,
            "command": rendered_cmd,
            "detail": detail,
        }));
    }

    if output == CliOutput::Json {
        let obj = json!({
            "dry_run": dry_run == McpDryRun::DryRun,
            "results": results,
        });
        write_out(&format!("{obj:#}\n"));
    } else {
        write_out(&text);
    }
    if any_error { 1 } else { 0 }
}

fn mutate_cli_provider(
    cli: &str,
    exe: &str,
    cwd: &Path,
    scope: McpScope,
    op: McpMutateOp,
    dry_run: McpDryRun,
) -> (&'static str, String, String, bool) {
    let cmd_args: Vec<String> = match (cli, op) {
        ("claude", McpMutateOp::Install) => vec![
            "mcp".to_string(),
            "add".to_string(),
            "--scope".to_string(),
            scope.as_str().to_string(),
            "deslop".to_string(),
            "--".to_string(),
            exe.to_string(),
            "mcp".to_string(),
        ],
        ("claude", McpMutateOp::Uninstall) => vec![
            "mcp".to_string(),
            "remove".to_string(),
            "--scope".to_string(),
            scope.as_str().to_string(),
            "deslop".to_string(),
        ],
        ("codex", McpMutateOp::Install) => vec![
            "mcp".to_string(),
            "add".to_string(),
            "deslop".to_string(),
            "--".to_string(),
            exe.to_string(),
            "mcp".to_string(),
        ],
        _ => vec![
            "mcp".to_string(),
            "remove".to_string(),
            "deslop".to_string(),
        ],
    };
    let rendered_cmd = format!("{cli} {}", cmd_args.join(" "));
    if dry_run == McpDryRun::DryRun {
        return ("dry-run", rendered_cmd.clone(), rendered_cmd, false);
    }
    if probe_tool(cli, "--version", cwd).is_none() {
        return (
            "skipped",
            rendered_cmd.clone(),
            format!("`{cli}` CLI not found on PATH (command would be: `{rendered_cmd}`)"),
            false,
        );
    }
    let refs: Vec<&str> = cmd_args.iter().map(String::as_str).collect();
    match run_command_bounded(cli, &refs, cwd, 10_000) {
        Ok(out) if out.exit_code == Some(0) => ("ok", rendered_cmd.clone(), rendered_cmd, false),
        Ok(out) => {
            let msg = out.stderr.trim();
            let detail = if msg.is_empty() {
                format!("`{rendered_cmd}` exited with {:?}", out.exit_code)
            } else {
                msg.to_string()
            };
            ("failed", rendered_cmd, detail, true)
        }
        Err(err) => ("failed", rendered_cmd, err, true),
    }
}
