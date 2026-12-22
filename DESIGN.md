# deslop UI Design Direction (`DESIGN.md`)

This document defines the visual direction for `deslop`'s human-facing interfaces (including the Antigravity Plugin Workbench in `ai/ui/deslop-dashboard.html`), paired with `anti-slop` (`miqdadbadjuber/anti-slop`) to eliminate generic AI UI patterns.

## 1. Visual Thesis
- **Archetype**: Precision diagnostic console (Swiss technical specification / terminal-adjacent engineering workbench).
- **Anti-Slop Constraints**:
  - Zero ambient glow blobs, mesh gradients, or purple/cyan AI clichés.
  - Flat hairline borders (`1px solid`) instead of floating shadows on every card (elevation shadows reserved strictly for modals and transient toasts).
  - Controlled two-step corner radius scale (`6px` structural panels/controls, `3px` inline tags/badges) — no uniform `999px` pill soup.
  - Every control performs real work (no placebo buttons, no decorative vanity charts).

## 2. Color Tokens
- **Dark Surface (Default)**: Canvas `#111214`, Panel `#17191c`, Recessed `#0d0e10`, Hairline `rgba(255,255,255,0.10)`.
- **Light Surface**: Canvas `#f5f5f2`, Panel `#ffffff`, Recessed `#ecece8`, Hairline `rgba(17,18,20,0.12)`.
- **Single Brand Accent**: Oxide Vermilion `#e05a2b` (dark) / `#c8471c` (light) — used sparingly on primary actions, active nav indicators, and focus states.
- **Semantic Status Ink**: Pass `#22c55e` / `#15803d`, Warn `#eab308` / `#b45309`, Error `#f43f5e` / `#be123c` — reserved strictly for verification state.

## 3. Typography & Rhythm
- **UI Sans**: System grotesque (`-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`), `13px–14px` body, `<= 72ch` prose width.
- **Technical Mono**: `ui-monospace, SFMono-Regular, Menlo, Consolas, monospace` with `font-variant-numeric: tabular-nums` for scores, timings, line numbers, rule IDs, and CLI output.
- **Motion**: Instant (`0ms`) for high-frequency tab/filter switching; `140ms ease-out` for subtle state transitions; tactile `:active` feedback; zero looping animations; honors `prefers-reduced-motion`.

## 4. Accessibility & Responsive Flow
- Visible `:focus-visible` outlines on every interactive control.
- Keyboard shortcuts: `1`–`6` switch workbench views, `/` focuses filter, `Esc` closes modals.
- Collapses cleanly from desktop sidebar layout (`>= 860px`) to a single-column IDE side-panel / mobile layout (`360px+`).
