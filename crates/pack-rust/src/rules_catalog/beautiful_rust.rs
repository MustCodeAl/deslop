//! BeautifulRust (`rust-best-practices`, `rust-review`, `rust-port`) D0 rules and probes.

use core_contract::types::{Lang, Layer, RuleProbe, RuleSpec, Severity};

/// Compile-time concatenation helper shared by `RUST_RULES` and `RUST_PROBES`.
pub(super) const fn concat_arrays<T: Copy, const A: usize, const B: usize, const N: usize>(
    a: &[T; A],
    b: &[T; B],
) -> [T; N] {
    let mut out = [a[0]; N];
    let mut i = 0;
    while i < A {
        out[i] = a[i];
        i += 1;
    }
    let mut j = 0;
    while j < B {
        out[A + j] = b[j];
        j += 1;
    }
    out
}

/// The 8 BeautifulRust static D0 rules appended to `RUST_RULES`.
pub(super) const BEAUTIFUL_RUST_RULES: [RuleSpec; 8] = [
    RuleSpec {
        id: "RUST_STATIC_MUT",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Error,
        summary: "Production code declares `static mut`, creating global unsynchronized mutable state.",
        why: "`static mut` invites data races and aliasing undefined behavior and is heavily restricted in Rust 2024.",
        fix: "Replace `static mut` with an immutable `static` holding an `Atomic*`, `OnceLock`/`LazyLock`, or `Mutex`/`RwLock`.",
    },
    RuleSpec {
        id: "RUST_UNSAFE_FN_NO_SAFETY_DOC",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Error,
        summary: "Public `unsafe fn` does not document caller preconditions in a `# Safety` rustdoc section.",
        why: "Callers cannot uphold safety invariants that are undocumented or hidden inside private `//` comments.",
        fix: "Add a `/// # Safety` rustdoc section listing every invariant callers must uphold before calling the function.",
    },
    RuleSpec {
        id: "RUST_PUBLIC_GET_PREFIX",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public library getter method uses a Java/Python-style `get_` prefix (`pub fn get_<field>(&self)`).",
        why: "Rust API Guidelines (C-GETTER) name field accessors after the field (`name(&self)`) rather than `get_name(&self)`.",
        fix: "Drop the `get_` prefix (e.g. rename `get_timeout(&self)` to `timeout(&self)`) unless wrapping `get_ref`/`get_mut`.",
    },
    RuleSpec {
        id: "RUST_PUBLIC_WEAK_ERROR",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public library API returns `anyhow::Result`, `Result<_, anyhow::Error>`, or `Result<_, ()>`.",
        why: "Library callers cannot match on opaque `anyhow::Error` or unit `()` errors to recover or surface diagnostics.",
        fix: "Return a concrete domain error enum implementing `Display` + `std::error::Error` (or `Option<T>` when failure has no details).",
    },
    RuleSpec {
        id: "RUST_RC_IN_PUBLIC_API",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public library function exposes `Rc<T>` or `RefCell<T>` in its signature.",
        why: "`Rc` and `RefCell` are `!Send` and `!Sync`, preventing callers from using your library across threads or async tasks.",
        fix: "Accept `&T`/`&mut T`/owned `T` or use thread-safe `Arc`/`Mutex` internally instead of leaking `Rc`/`RefCell` publicly.",
    },
    RuleSpec {
        id: "RUST_BOX_DYN_ANY",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public function signature exposes `dyn Any`, erasing static types across the API boundary.",
        why: "Passing `Box<dyn Any>` or `&dyn Any` replaces compile-time exhaustiveness with runtime downcast failures (common in dynamic-language ports).",
        fix: "Replace `dyn Any` with a typed `enum`, generic `<T: Trait>`, or domain-specific trait object.",
    },
    RuleSpec {
        id: "RUST_CHECK_THEN_UNWRAP",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Checks `.is_some()` or `.is_ok()` in an `if` condition and then calls `.unwrap()`/`.expect()` on the same value.",
        why: "Check-then-unwrap duplicates the check, obscures ownership flow, and turns future edits into runtime panics.",
        fix: "Use pattern matching (`if let Some(v) = x { ... }` or `let Ok(v) = x else { ... };`) to extract the value safely.",
    },
    RuleSpec {
        id: "RUST_LOSSY_MAP_ERR",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Calls `.map_err(|_| ...)` and discards the underlying error value.",
        why: "Dropping the original error strips file paths, OS error codes, and root causes from diagnostics and error chains.",
        fix: "Capture the source error (`.map_err(|source| MyError::Io { path, source })`) or preserve it in your error variant.",
    },
];

/// Able-to-fail probes covering all 8 BeautifulRust D0 rules.
pub(super) const BEAUTIFUL_RUST_PROBES: [RuleProbe; 8] = [
    RuleProbe {
        rule_id: "RUST_STATIC_MUT",
        bad_files: &[("src/lib.rs", "static mut COUNT: usize = 0;\n")],
        good_files: &[(
            "src/lib.rs",
            "use std::sync::atomic::AtomicUsize;\nstatic COUNT: AtomicUsize = AtomicUsize::new(0);\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_UNSAFE_FN_NO_SAFETY_DOC",
        bad_files: &[(
            "src/lib.rs",
            "// SAFETY: internal comment only, no rustdoc section\npub unsafe fn deref_raw(p: *const u8) -> u8 { unsafe { *p } }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "/// Reads the byte behind `p`.\n///\n/// # Safety\n/// Caller must guarantee `p` is valid, aligned, and initialized.\npub unsafe fn deref_raw(p: *const u8) -> u8 {\n    // SAFETY: Caller upholds the documented `# Safety` preconditions.\n    unsafe { *p }\n}\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_PUBLIC_GET_PREFIX",
        bad_files: &[
            (
                "src/lib.rs",
                "pub struct Config { port: u16 }\nimpl Config { pub fn get_port(&self) -> u16 { self.port } }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "pub struct Config { port: u16 }\nimpl Config { pub fn port(&self) -> u16 { self.port } }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_PUBLIC_WEAK_ERROR",
        bad_files: &[
            (
                "src/lib.rs",
                "pub fn parse_port(raw: &str) -> Result<u16, ()> { raw.parse().map_err(|_e| ()) }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "pub struct BadPort(pub std::num::ParseIntError);\npub fn parse_port(raw: &str) -> Result<u16, BadPort> { raw.parse().map_err(BadPort) }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_RC_IN_PUBLIC_API",
        bad_files: &[
            (
                "src/lib.rs",
                "use std::rc::Rc;\npub fn share(v: Rc<String>) -> usize { v.len() }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            ("src/lib.rs", "pub fn share(v: &str) -> usize { v.len() }\n"),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_BOX_DYN_ANY",
        bad_files: &[(
            "src/lib.rs",
            "use std::any::Any;\npub fn store(item: Box<dyn Any>) { let _ = item; }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "pub enum Payload { Text(String), Count(u64) }\npub fn store(item: Payload) { let _ = item; }\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_CHECK_THEN_UNWRAP",
        bad_files: &[(
            "src/main.rs",
            "fn show(name: Option<&str>) -> usize {\n    if name.is_some() { name.unwrap().len() } else { 0 }\n}\n",
        )],
        good_files: &[(
            "src/main.rs",
            "fn show(name: Option<&str>) -> usize {\n    if let Some(n) = name { n.len() } else { 0 }\n}\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_LOSSY_MAP_ERR",
        bad_files: &[(
            "src/main.rs",
            "fn parse_u16(s: &str) -> Result<u16, &'static str> { s.parse().map_err(|_| \"invalid port\") }\n",
        )],
        good_files: &[(
            "src/main.rs",
            "fn parse_u16(s: &str) -> Result<u16, String> { s.parse().map_err(|err| format!(\"invalid port '{s}': {err}\")) }\n",
        )],
    },
];
