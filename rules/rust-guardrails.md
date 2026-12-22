---
trigger: glob
globs: "**/*.rs, **/Cargo.toml"
description: Enforce deslop Rust soundness, workspace layering, crate-context lookup, and zero-slop conventions.
---

# Rust Guardrails (`deslop`)

- Read `.deslop/crate-context.md` (or run `deslop ai crate-context --write`) before adding dependencies or editing crate boundaries so you match the repo's exact edition, MSRV, enabled features, and `crate_order`.
- Avoid `unwrap()`, `expect()`, `panic!()`, `todo!()`, and ad-hoc `#[allow(...)]` in production Rust code; propagate typed errors instead.
- Keep production Rust source files cohesive (`<= 500` lines) and respect lower-triangular crate dependencies (`deslop dsm`).
- Prefer `mbx` (`mr-boxington`) in multi-worktree/swarm Rust sessions to avoid Cargo target lock contention.
