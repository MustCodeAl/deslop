//! Shared CLI output flags and `usage-rs` argument definitions for `deslop mcp`.

use usage_rs::{Args, Subcommands};

/// Output encoding for subcommands supporting human text or structured JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CliOutput {
    /// Human-readable terminal text.
    Human,
    /// Structured RFC-8259 JSON.
    Json,
}

/// Whether `deslop gate` fails with exit code 2 when the emitted receipt is `TAINTED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaintPolicy {
    /// Exit solely based on executed step results and `--strict`.
    Allow,
    /// Exit 2 whenever `receipt.tainted` is true.
    Reject,
}

/// Whether `deslop mcp print` also includes a companion `tokensave` MCP server block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpTokensaveMode {
    DeslopOnly,
    WithTokensave,
}

/// Target MCP client config format for `deslop mcp print`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpClientFilter {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    All,
}

/// Target CLI/config provider for `deslop mcp install|uninstall`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpProvider {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    All,
}

/// MCP registration scope (`user`, `project`, or `local`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpScope {
    User,
    Project,
    Local,
}

impl McpScope {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Local => "local",
        }
    }
}

/// Whether `deslop mcp install|uninstall` executes or prints commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpDryRun {
    Execute,
    DryRun,
}

/// Parsed `deslop mcp` action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum McpAction {
    Serve,
    Print {
        client: McpClientFilter,
        tokensave: McpTokensaveMode,
    },
    Status {
        output: CliOutput,
    },
    Install {
        provider: McpProvider,
        scope: McpScope,
        dry_run: McpDryRun,
        output: CliOutput,
    },
    Uninstall {
        provider: McpProvider,
        scope: McpScope,
        dry_run: McpDryRun,
        output: CliOutput,
    },
}

/// `deslop mcp` arguments parsed by `usage-rs`.
#[derive(Debug, Args)]
pub(crate) struct McpArgs {
    /// Optional MCP action (defaults to `serve` when omitted).
    #[usage(subcommand)]
    pub(crate) action: Option<McpSubcommand>,
}

/// Subcommands under `deslop mcp`.
#[derive(Debug, Subcommands)]
pub(crate) enum McpSubcommand {
    /// Run the stdio JSON-RPC 2.0 MCP server.
    Serve,
    /// Print ready-to-paste MCP client configuration snippets.
    Print(McpPrintArgs),
    /// Check MCP registration and `tokensave` status across clients.
    Status(McpStatusArgs),
    /// Register `deslop` MCP server with Claude Code, Codex, Cursor, or Antigravity.
    Install(McpMutateArgs),
    /// Remove `deslop` MCP server registration from Claude Code, Codex, Cursor, or Antigravity.
    Uninstall(McpMutateArgs),
}

/// Arguments for `deslop mcp print`.
#[derive(Debug, Args)]
pub(crate) struct McpPrintArgs {
    /// Target client: `claude`, `codex`, `cursor`, `antigravity`, or `all`.
    #[usage(long, default = "all")]
    pub(crate) client: String,
    /// Also include the companion `tokensave` MCP server block in printed configs.
    #[usage(long)]
    pub(crate) with_tokensave: bool,
}

/// Arguments for `deslop mcp status`.
#[derive(Debug, Args)]
pub(crate) struct McpStatusArgs {
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

/// Arguments for `deslop mcp install` and `deslop mcp uninstall`.
#[derive(Debug, Args)]
pub(crate) struct McpMutateArgs {
    /// Target provider: `claude`, `codex`, `cursor`, `antigravity` (`agy`), or `all`.
    #[usage(long)]
    pub(crate) provider: Option<String>,
    /// Registration scope: `user`, `project`, or `local`.
    #[usage(long, default = "user")]
    pub(crate) scope: String,
    /// Preview exact commands or config edits without modifying disk.
    #[usage(long)]
    pub(crate) dry_run: bool,
    /// Emit structured JSON output.
    #[usage(long)]
    pub(crate) json: bool,
}

pub(crate) fn convert_mcp_args(args: McpArgs) -> Result<McpAction, String> {
    match args.action {
        None | Some(McpSubcommand::Serve) => Ok(McpAction::Serve),
        Some(McpSubcommand::Print(p)) => {
            let client = parse_client(&p.client)?;
            let tokensave = if p.with_tokensave {
                McpTokensaveMode::WithTokensave
            } else {
                McpTokensaveMode::DeslopOnly
            };
            Ok(McpAction::Print { client, tokensave })
        }
        Some(McpSubcommand::Status(s)) => Ok(McpAction::Status {
            output: if s.json {
                CliOutput::Json
            } else {
                CliOutput::Human
            },
        }),
        Some(McpSubcommand::Install(m)) => convert_mutate(m, MutateKind::Install),
        Some(McpSubcommand::Uninstall(m)) => convert_mutate(m, MutateKind::Uninstall),
    }
}

fn parse_client(raw: &str) -> Result<McpClientFilter, String> {
    match raw.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => Ok(McpClientFilter::Claude),
        "codex" => Ok(McpClientFilter::Codex),
        "cursor" => Ok(McpClientFilter::Cursor),
        "antigravity" | "agy" | "google-antigravity" => Ok(McpClientFilter::Antigravity),
        "all" => Ok(McpClientFilter::All),
        other => Err(format!(
            "Unknown MCP client '{other}' for `--client`. Expected: claude, codex, cursor, antigravity, or all."
        )),
    }
}

#[derive(Clone, Copy)]
enum MutateKind {
    Install,
    Uninstall,
}

fn convert_mutate(m: McpMutateArgs, kind: MutateKind) -> Result<McpAction, String> {
    let raw_provider = m.provider.ok_or_else(|| {
        "Missing required `--provider <claude|codex|cursor|antigravity|all>`. Pass `--dry-run` to preview the exact registration commands first."
            .to_string()
    })?;
    let provider = match raw_provider.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => McpProvider::Claude,
        "codex" => McpProvider::Codex,
        "cursor" => McpProvider::Cursor,
        "antigravity" | "agy" | "google-antigravity" => McpProvider::Antigravity,
        "all" | "both" => McpProvider::All,
        other => {
            return Err(format!(
                "Unknown provider '{other}' for `--provider`. Expected: claude, codex, cursor, antigravity, or all."
            ));
        }
    };
    let scope = match m.scope.to_ascii_lowercase().as_str() {
        "user" => McpScope::User,
        "project" => McpScope::Project,
        "local" => McpScope::Local,
        other => {
            return Err(format!(
                "Unknown scope '{other}' for `--scope`. Expected: user, project, or local."
            ));
        }
    };
    let dry_run = if m.dry_run {
        McpDryRun::DryRun
    } else {
        McpDryRun::Execute
    };
    let output = if m.json {
        CliOutput::Json
    } else {
        CliOutput::Human
    };
    match kind {
        MutateKind::Uninstall => Ok(McpAction::Uninstall {
            provider,
            scope,
            dry_run,
            output,
        }),
        MutateKind::Install => Ok(McpAction::Install {
            provider,
            scope,
            dry_run,
            output,
        }),
    }
}
