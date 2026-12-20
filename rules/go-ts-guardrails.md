---
trigger: glob
globs: "**/*.go, **/*.ts, **/*.tsx, **/*.js, **/*.jsx"
description: Enforce deslop Go and TypeScript error handling, typing, and fast static verification.
---

# Go & TypeScript Guardrails (`deslop`)

- In Go, handle returned errors explicitly, avoid empty `catch`/discarded errors, and verify architecture boundaries with `deslop check --lang go --strict`.
- In TypeScript/JavaScript, avoid `any`, debug `console.log` noise, and silent catch blocks; verify with `deslop check --lang ts --strict`.
- After cross-language API or schema edits, run `deslop check --lang wire --strict`.
