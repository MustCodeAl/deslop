# Toolchain & Companion Integrations

`deslop` integrates with five specialized tools across static linting, shared Rust build caching, semantic code-graph indexing, AI UI/copy slop filtering, and CLI ergonomics.

---

## 1. `deslopfy` — Deterministic AI-Slop Rust Linter

- **Repository**: <https://github.com/Miki000000/deslopfy>
- **Role in `deslop`**: Runs as the `rust_deslopfy` step in the Rust `D1` verification gate (`deslop gate`), complements `clippy` and `deslop`'s D0 static rules with additional deterministic Rust slop and bug-pattern detectors, and records its version in receipt provenance.

### Installation

```bash
cargo install deslopfy --locked
```

### How `deslop` Integrates It

1. **`deslop doctor`**: Probes `cargo deslopfy --version` and reports whether `cargo-deslopfy` is installed or `OPTIONAL` (with exact install instructions).
2. **`deslop gate`**: Executes `cargo deslopfy` as the `rust_deslopfy` step during `post-build` and `pre-pr` phases. If `cargo-deslopfy` is not installed, the step is marked `DEGRADED` and the receipt is marked `TAINTED` (never silently ignored).
3. **Receipt Provenance**: Records the `cargo-deslopfy` version string in `.deslop/receipt.json` alongside `rustc`, `cargo`, and `clippy`.
4. **Skipping Explicitly**: If you must bypass it temporarily, pass `--skip rust_deslopfy` (which transparently marks the receipt `TAINTED`).

### Project Configuration (`deslopfy.toml`)

Customize rules per repository in `deslopfy.toml`:

```toml
[rules]
# Values: "on", "off", or { off = "<reason>" } (core rules require a reason)
some_rule = "on"
another_rule = { off = "Intentional FFI layout required by C ABI" }
```

---

## 2. `mr-boxington` (`mbx`) & `mise` — Shared Cargo Build Cache & Toolchain Management

- **Documentation**: <https://mr-boxington.jdx.dev/setup>
- **Repository**: <https://github.com/jdx/mr-boxington>
- **Role in `deslop`**: Shares compiled Rust artifacts across git worktrees, projects, and CI runs with automatic disk-budgeted `target/` pruning and memory-aware parallel scheduling—with zero background daemon.

### Installation & Setup

```bash
# Standalone Cargo (requires Rust 1.100.1+)
cargo install mbx --locked
mbx setup
mbx doctor
```

If you use `mise` (`2026.9.2+`), you can alternatively enable `mr-boxington` via `mise`:

```bash
mise use --global --tool-option mr_boxington=true rust mr-boxington
```

### How `deslop` Integrates It

1. **`deslop doctor`**:
   - Probes `mbx --version` and runs `mbx doctor` to verify the Cargo integration is active and healthy.
   - **Conflict Guard**: Warns if a non-`mbx` `RUSTC_WRAPPER` (such as `sccache`) is configured alongside an active `mbx` setup, preventing double-wrapping or cache thrashing.
   - Prioritizes `mbx` alongside `kache`/`sccache` when diagnosing multi-worktree Cargo builds.
2. **`mise` Integration (`deslop doctor` & `mise.toml`)**: Probes `mise --version`, checks for project `mise.toml` / `.mise.toml`, and reports whether `mr_boxington = true` is active in project or `~/.config/mise/config.toml`. This repository ships a root `mise.toml` pinning Rust `1.100.1` with ready-to-run tasks (`mise run ci`, `mise run pre-commit`, `mise run build`, `mise run build:release`, `mise run test`, `mise run clippy`, `mise run fmt`, `mise run check`, `mise run doctor`, `mise run deslop:ai-sync`).
3. **Receipt Provenance**: Records the `mbx` version in `.deslop/receipt.json`.

### Useful `mbx` Diagnostics

```bash
mbx doctor           # verify cache and wrapper health
mbx explain --last   # inspect why the last Cargo invocation hit or missed cache
mbx gc --dry-run     # preview disk-budgeted target/ pruning
```

---

## 3. `tokensave` — Semantic Code-Graph CLI & MCP Companion

- **Repository**: <https://github.com/tokensave-dev/tokensave-cli>
- **Documentation**: <https://docs.tokensave.dev>
- **Role in `deslop`**: Indexes your repository into a local `.tokensave/` libSQL semantic code graph (50+ languages, 80+ MCP tools) so AI coding agents can query symbols, call graphs, and references with minimal token overhead while `deslop` enforces deterministic verification guardrails.

### Installation & Setup

```bash
# Install via Cargo, cargo-binstall, or Homebrew
cargo install tokensave
# or: cargo binstall tokensave
# or: brew install aovestdipaperino/tap/tokensave

# Initialize and sync the repository index
tokensave init
tokensave sync
```

### How `deslop` Integrates It

1. **Walker Exclusion (`core-scanner`)**: `.tokensave` is in `DEFAULT_SKIP_DIRS`, so local libSQL graph artifacts are never scanned by D0 static rules.
2. **`deslop doctor`**: Probes `tokensave --version` and checks whether `.tokensave/` is initialized in the workspace.
3. **`deslop mcp status`**: Reports `tokensave` installation and index status alongside MCP client registrations.
4. **`deslop mcp print --with-tokensave`**: Emits combined MCP server configurations containing both `deslop` and `tokensave` (`tokensave serve`) for Claude Code, Codex, Cursor, and Google Antigravity.

```bash
# Print a combined deslop + tokensave MCP config for Antigravity
deslop mcp print --client antigravity --with-tokensave

# Check semantic quality diff between branches
tokensave quality-diff --base main --target HEAD --json --fail-on regression
```

---

## 4. `anti-slop` — AI UI, Copy, Accessibility & Comment Slop Filter

- **Repository**: <https://github.com/miqdadbadjuber/anti-slop>
- **Role in `deslop`**: Complements `deslop`'s deterministic `D0`/`D1`/`D2` code verification with `A1` filtering for generic AI-generated UI designs (nested boxes, placebo controls, fake stats), copywriting, accessibility, mobile responsiveness, and noisy code comments. It is a filter rather than a style guide—pair it with a workspace `DESIGN.md` for visual direction.

### Installation

Choose the route matching your workflow (note: the npm package is `antislop-ai`, not `antislop`):

```bash
# Interactive installer (supports 17+ coding agents, project or global scope)
npx antislop-ai

# Persist mode preference ("during" or "after") and update later
npx antislop-ai --mode during
npx antislop-ai --update

# Google Antigravity plugin
agy plugin install https://github.com/miqdadbadjuber/anti-slop

# Claude Code plugin
/plugin marketplace add https://github.com/miqdadbadjuber/anti-slop
/plugin install antislop@anti-slop

# Codex plugin
codex plugin marketplace add miqdadbadjuber/anti-slop
codex plugin add antislop@anti-slop

# Cursor plugin
agent plugin marketplace add https://github.com/miqdadbadjuber/anti-slop
```

### Modular Skills Included in `anti-slop`

- `antislop`: Core filter (40 rules across 3 tiers, Liveliness Toolkit, mandatory Delivery Gate PASS/FAIL report).
- `antislop-ui`: Layout, color, components, decoration, motion, nested boxes, and placebo controls.
- `antislop-copywriting`: Headlines, CTAs, tone, fake metrics, and anti-AI prose hygiene.
- `antislop-human`: Contrast, keyboard navigation, focus states, and interaction affordances (includes WCAG contrast checker).
- `antislop-layoutmobile`: Responsive reflow, breakpoints, overflow, and tap targets.
- `antislop-code`: Trims generic AI-slop code comments while keeping meaningful ones.
- `antislop-pixel`: Reference measurement from screenshots/links into HTML/CSS or a measured `DESIGN.md`.

### How `deslop` Integrates It

1. **`deslop doctor`**: Checks project and global `anti-slop` installations (`.agents/skills/antislop/SKILL.md`, `.claude/skills/antislop/SKILL.md`, `.cursor/skills/antislop/SKILL.md`, `.codex/skills/antislop/SKILL.md`, `skills/antislop/SKILL.md`, `antislop.md`, `~/.agents/skills/antislop/SKILL.md`, `~/.config/antislop/settings.json`) and notes whether `DESIGN.md` is present for UI visual direction.
2. **Antigravity Guardrails**: `.agents/rules/deslop-guardrails.md` pairs `anti-slop`'s Delivery Gate on UI/copy/comment tasks with `deslop`'s deterministic verification receipt.

---

## 5. `usage-rs` — Declarative CLI, Completions & Usage KDL Spec

- **Documentation**: <https://usage.jdx.dev/rust/>
- **Repository**: <https://github.com/jdx/usage>
- **Role in `deslop`**: Powers `crates/cli-app` with derive-based parsing (`#[derive(Cli, Args, Subcommands)]`), strict unknown-flag rejection (`unknown_flags = "error"`), zero-drift shell completions, and portable Usage KDL specification output.

### Capabilities Unlocked

- **Shell Completions**: `deslop completions <bash|zsh|fish|powershell|elvish>` generates up-to-date completion scripts directly from the compiled CLI schema.
- **Portable Usage Spec**: `deslop spec` prints the Usage KDL specification, compatible with `usage-cli` documentation generators and man-page builders.
- **Strict Validation**: Unknown flags on any subcommand exit `1` with actionable `--help` guidance on stderr.
