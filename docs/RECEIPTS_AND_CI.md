# Verification Receipts, CI Pipelines & Terminal Styling

`deslop` is built around **honest verification**: a green check mark must never hide skipped linters, missing tools, uncommitted files, or silent test deletions.

## 1. How Verification Receipts Work

Running `deslop gate --receipt .deslop/receipt.json` writes an atomic JSON receipt capturing:
- Exact UTC timestamp, git `HEAD` commit SHA, and whether the working tree is dirty.
- Every executed step's status (`pass`, `fail`, `degraded`), duration, and summary.
- Static audit counts (`files_scanned`, `errors`, `warnings`, `waived_count`, `score`).
- Test counts (`passed`, `ignored`) to catch silent test deletion or `#[ignore]` creep.
- Toolchain provenance (`rustc`, `cargo`, `clippy`, `cargo-deslopfy`, `mbx`, etc.).
- Runtime capability surfaces (`exec`, `network`, `ffi_cgo`, `dynamic_eval`).

### What Marks a Receipt `TAINTED`

A receipt is automatically marked `tainted: true` whenever **any** of the following hold:
1. One or more optional tools were missing (`DEGRADED` step).
2. Any step was bypassed with `--skip`.
3. The git working tree has uncommitted changes (`git_dirty: true`).
4. Any active or expired waiver exists in `.deslop/waivers.json`.
5. Unverified `unsafe` blocks exist without formal/miri verification.

Pass `--require-untainted` in pre-push hooks or CI to fail (`exit 2`) whenever a receipt is tainted:

```bash
deslop gate --phase post-build --strict --require-untainted --receipt .deslop/receipt.json
```

## 2. Blocking PR Regressions with `deslop inspect --diff`

Compare a base-branch receipt against a PR head receipt:

```bash
deslop inspect --diff base-receipt.json head-receipt.json
```

`inspect --diff` exits `2` (`REGRESSION DETECTED`) if `head` introduces:
- Any failing gate step or a `CLEAN` → `TAINTED` transition.
- Fewer passing tests or more ignored/skipped tests.
- Additional waivers, expired waivers, `#[allow]` suppressions, `unsafe`/FFI/inline assembly, or new static findings.

## 3. Proving the Harness Works (`deslop selftest`)

Run `deslop selftest` locally or in CI to plant known broken and clean fixtures in a scratch directory and verify that every `CORE_*` and language-pack rule catches its planted defect while staying silent on clean code:

```bash
deslop selftest
deslop selftest --json
```

## 4. GitHub Actions Recipes

### Fast Static PR Annotations + SARIF Code Scanning

```yaml
name: deslop-verify
on: [pull_request, push]

jobs:
  verify:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      security-events: write
    steps:
      - uses: actions/checkout@v4
      - name: Install Rust 1.100.1+
        uses: dtolnay/rust-toolchain@stable
      - name: Run D0 static checks (GitHub annotations)
        run: deslop check --strict --format github
      - name: Upload SARIF 2.1.0 report
        if: always()
        run: deslop check --format sarif > deslop.sarif
      - uses: github/codeql-action/upload-sarif@v3
        with:
          sarif_file: deslop.sarif
      - name: Verify AI harness sync
        run: deslop ai sync --check
      - name: Run full verification gate
        run: deslop gate --phase pre-pr --strict --require-untainted --receipt .deslop/receipt.json
```

## 5. Terminal-Native Coloring & Styling

`deslop` formats human-readable terminal output (`check`, `gate`, `doctor`, `inspect`, `mcp status`, `mcp install`) using **standard ANSI 16-color SGR codes** (red, green, yellow, cyan, bold, dim) with **zero hardcoded RGB/hex colors**, so it automatically adapts to your terminal's own light or dark color scheme.

Standard environment conventions are honored automatically:
- **TTY detection**: Colors are enabled on interactive terminals and automatically stripped when piped or redirected.
- **`NO_COLOR=1`** or **`CLICOLOR=0`** or **`TERM=dumb`**: Disables all ANSI styling.
- **`CLICOLOR_FORCE=1`** or **`FORCE_COLOR=1`**: Forces ANSI styling even when piped (for example, `CLICOLOR_FORCE=1 deslop doctor | less -R`).
- **`--json` / `--sarif` / `--github`**: Always emit clean, unstyled machine-readable output.
