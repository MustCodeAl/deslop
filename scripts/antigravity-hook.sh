#!/usr/bin/env sh
set -eu
MODE="${1:-stop}"
INPUT="$(cat 2>/dev/null || true)"
TARGET_CWD="$(printf '%s' "$INPUT" | sed -n 's/.*"cwd"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
if [ -n "$TARGET_CWD" ] && [ -d "$TARGET_CWD" ]; then
  cd "$TARGET_CWD"
fi
if ! command -v deslop >/dev/null 2>&1; then
  printf '{}\n'
  exit 0
fi
case "$MODE" in
  session-start|SessionStart)
    if [ -f ".deslop/crate-context.md" ]; then
      printf '{"injectSteps":[{"userMessage":"deslop workspace context is ready at .deslop/crate-context.md. Prefer deslop_check/deslop_dsm MCP tools and keep parallel subagents read-only for receipts."}]}\n'
    else
      printf '{}\n'
    fi
    ;;
  post-edit|PostToolUse)
    deslop check --changed >/dev/null 2>&1 || true
    printf '{}\n'
    ;;
  stop|Stop)
    if deslop check --changed --strict >/dev/null 2>&1; then
      printf '{}\n'
    else
      printf '{"decision":"continue","reason":"deslop check --changed --strict reported findings. Run deslop check --changed --strict (or deslop_check) and fix errors before finishing."}\n'
    fi
    ;;
  *)
    printf '{}\n'
    ;;
esac
