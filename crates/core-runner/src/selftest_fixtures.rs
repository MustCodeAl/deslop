//! Built-in core planted broken+clean fixture catalog for `deslop selftest`.

use std::collections::BTreeMap;

use core_contract::types::{
    AuditSummary, CodeAssumptions, Lang, Status, TestCounts, VerificationReceipt,
};
use core_receipt::diff::diff_receipts;

/// Outcome for a single planted broken+clean verification probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelftestOutcome {
    /// Broken variant was caught by its exact expected check AND clean variant passed.
    Caught,
    /// Broken variant failed to trigger the expected check.
    Missed,
    /// Broken variant was caught, but the clean counterpart falsely triggered the check.
    FalsePositive,
}

impl SelftestOutcome {
    /// Stable lowercase label for JSON and human output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Caught => "caught",
            Self::Missed => "missed",
            Self::FalsePositive => "false-positive",
        }
    }
}

/// Single row in a `deslop selftest` report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelftestRow {
    /// Stable test identifier.
    pub id: &'static str,
    /// Target language or subsystem.
    pub lang: &'static str,
    /// Expected rule ID or check name that must reject the broken fixture.
    pub expected_check: &'static str,
    /// Probe outcome.
    pub outcome: SelftestOutcome,
    /// Concise explanation of what happened.
    pub detail: String,
}

pub(crate) struct PlantedFixture {
    pub(crate) id: &'static str,
    pub(crate) lang: Lang,
    pub(crate) expected_rule: &'static str,
    pub(crate) bad_files: &'static [(&'static str, &'static str)],
    pub(crate) good_files: &'static [(&'static str, &'static str)],
}

const DEMO_CARGO: &str = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";

pub(crate) const PLANTED_FIXTURES: &[PlantedFixture] = &[
    PlantedFixture {
        id: "core-hardcoded-secret",
        lang: Lang::Agnostic,
        expected_rule: "CORE_HARDCODED_SECRET",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/config.rs", "__DYNAMIC_SECRET__"),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/config.rs",
                "fn token() -> Option<String> { std::env::var(\"API_TOKEN\").ok() }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-large-file",
        lang: Lang::Agnostic,
        expected_rule: "CORE_LARGE_FILE",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("deslop.toml", "max_prod_file_lines = 4\n"),
            (
                "src/lib.rs",
                "pub fn f1() {}\npub fn f2() {}\npub fn f3() {}\npub fn f4() {}\npub fn f5() {}\npub fn f6() {}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("deslop.toml", "max_prod_file_lines = 4\n"),
            ("src/lib.rs", "pub fn f1() {}\npub fn f2() {}\n"),
        ],
    },
    PlantedFixture {
        id: "core-trivial-waiver",
        lang: Lang::Agnostic,
        expected_rule: "CORE_TRIVIAL_WAIVER",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/main.rs",
                "// deslop:allow RUST_PROD_UNWRAP reason=\"fix\"\nfn main() {}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/main.rs",
                "// deslop:allow RUST_CLONE_DENSITY reason=\"Immutable config strings shared across CLI help builders\"\nfn main() {}\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-non-atomic-secret-write",
        lang: Lang::Agnostic,
        expected_rule: "CORE_NON_ATOMIC_SECRET_WRITE",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "__DYNAMIC_SECRET_WRITE__"),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "pub fn save() { let _ = std::fs::write(\"notes.txt\", b\"x\"); }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-cryptic-error-copy",
        lang: Lang::Agnostic,
        expected_rule: "CORE_CRYPTIC_ERROR_COPY",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "pub fn load() -> Result<(), String> { Err(\"error\".into()) }\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "pub fn load() -> Result<(), String> { Err(\"Failed reading config file '/etc/app.toml': permission denied.\".into()) }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-boundary-dag",
        lang: Lang::Agnostic,
        expected_rule: "CORE_BOUNDARY_DAG",
        bad_files: &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
            ),
            ("deslop.toml", "layer_order = [\"core\", \"pack\"]\n"),
            (
                "crates/core-a/Cargo.toml",
                "[package]\nname = \"core-a\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\npack-b = { path = \"../pack-b\" }\n",
            ),
            ("crates/core-a/src/lib.rs", "pub fn a() -> i32 { 1 }\n"),
            (
                "crates/pack-b/Cargo.toml",
                "[package]\nname = \"pack-b\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            ),
            ("crates/pack-b/src/lib.rs", "pub fn b() -> i32 { 2 }\n"),
        ],
        good_files: &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
            ),
            ("deslop.toml", "layer_order = [\"core\", \"pack\"]\n"),
            (
                "crates/core-a/Cargo.toml",
                "[package]\nname = \"core-a\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            ),
            ("crates/core-a/src/lib.rs", "pub fn a() -> i32 { 1 }\n"),
            (
                "crates/pack-b/Cargo.toml",
                "[package]\nname = \"pack-b\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ncore-a = { path = \"../core-a\" }\n",
            ),
            ("crates/pack-b/src/lib.rs", "pub fn b() -> i32 { 2 }\n"),
        ],
    },
    PlantedFixture {
        id: "core-expired-waiver",
        lang: Lang::Agnostic,
        expected_rule: "CORE_EXPIRED_WAIVER",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".deslop/waivers.json",
                "{\n  \"schema_version\": 1,\n  \"waivers\": [\n    {\n      \"rule\": \"RUST_PROD_UNWRAP\",\n      \"reason\": \"Temporary CLI arg migration exception waiting removal\",\n      \"file\": \"src/lib.rs\",\n      \"added_at\": \"2020-01-01T00:00:00Z\",\n      \"expires_on\": \"2020-01-02\"\n    }\n  ]\n}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".deslop/waivers.json",
                "{\"schema_version\": 1, \"waivers\": []}\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-stale-waiver",
        lang: Lang::Agnostic,
        expected_rule: "CORE_STALE_WAIVER",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".deslop/waivers.json",
                "{\n  \"schema_version\": 1,\n  \"waivers\": [\n    {\n      \"rule\": \"RUST_PROD_UNWRAP\",\n      \"reason\": \"Legacy parser migration completed and unwrap removed\",\n      \"file\": \"src/lib.rs\",\n      \"added_at\": \"2026-01-01T00:00:00Z\",\n      \"expires_on\": null\n    }\n  ]\n}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".deslop/waivers.json",
                "{\"schema_version\": 1, \"waivers\": []}\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-gha-template-injection",
        lang: Lang::Agnostic,
        expected_rule: "CORE_GHA_TEMPLATE_INJECTION",
        bad_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo \"${{ github.event.pull_request.title }}\"\n",
        )],
        good_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - env:\n          PR_TITLE: ${{ github.event.pull_request.title }}\n        run: printf '%s\\n' \"$PR_TITLE\"\n",
        )],
    },
    PlantedFixture {
        id: "core-gha-unsafe-trigger-or-perms",
        lang: Lang::Agnostic,
        expected_rule: "CORE_GHA_UNSAFE_TRIGGER_OR_PERMS",
        bad_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\npermissions: write-all\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n",
        )],
        good_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\npermissions:\n  contents: read\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n",
        )],
    },
    PlantedFixture {
        id: "core-gha-tar-macos-metadata",
        lang: Lang::Agnostic,
        expected_rule: "CORE_GHA_TAR_MACOS_METADATA",
        bad_files: &[(
            ".github/workflows/release.yml",
            "on: push\njobs:\n  pkg:\n    runs-on: macos-latest\n    steps:\n      - run: cd dist && tar czf app.tar.gz app\n",
        )],
        good_files: &[(
            ".github/workflows/release.yml",
            "on: push\njobs:\n  pkg:\n    runs-on: macos-latest\n    steps:\n      - run: cd dist && COPYFILE_DISABLE=1 tar czf app.tar.gz app\n",
        )],
    },
];

pub(crate) fn run_receipt_regression_probe() -> SelftestRow {
    let base = sample_receipt(ReceiptTaintState::Clean, 0, TestCounts::default());
    let tainted_head = sample_receipt(ReceiptTaintState::Tainted, 1, TestCounts::default());
    let regressed_diff = diff_receipts(&base, &tainted_head);
    let clean_diff = diff_receipts(&base, &base);
    probe_diff_pair(
        "receipt-taint-regression",
        &regressed_diff,
        &clean_diff,
        "Tainted/unsafe head rejected; identical clean head passed.",
        "diff_receipts failed to block tainted/unsafe regression.",
    )
}

pub(crate) fn run_test_shrink_probe() -> SelftestRow {
    let base = sample_receipt(
        ReceiptTaintState::Clean,
        0,
        TestCounts {
            passed: 20,
            ignored: 0,
        },
    );
    let shrunk = sample_receipt(
        ReceiptTaintState::Clean,
        0,
        TestCounts {
            passed: 15,
            ignored: 1,
        },
    );
    let regressed_diff = diff_receipts(&base, &shrunk);
    let clean_diff = diff_receipts(&base, &base);
    probe_diff_pair(
        "receipt-test-shrink-regression",
        &regressed_diff,
        &clean_diff,
        "Shrunk passing test count and added #[ignore] rejected; stable counts passed.",
        "diff_receipts failed to block deleted/ignored tests.",
    )
}

pub(crate) fn run_capability_creep_probe() -> SelftestRow {
    let base = sample_receipt(ReceiptTaintState::Clean, 0, TestCounts::default());
    let mut head = sample_receipt(ReceiptTaintState::Clean, 0, TestCounts::default());
    head.assumptions
        .capabilities
        .insert("network".to_string(), 1);
    let regressed_diff = diff_receipts(&base, &head);
    let clean_diff = diff_receipts(&base, &base);
    probe_diff_pair(
        "receipt-capability-creep-regression",
        &regressed_diff,
        &clean_diff,
        "Newly introduced runtime capability surface ('network') rejected; identical baseline passed.",
        "diff_receipts failed to block newly introduced runtime capabilities.",
    )
}

pub(crate) fn probe_diff_pair(
    id: &'static str,
    bad: &core_receipt::diff::ReceiptDiff,
    good: &core_receipt::diff::ReceiptDiff,
    ok_msg: &str,
    miss_msg: &str,
) -> SelftestRow {
    let (outcome, detail) = if !bad.regressed {
        (SelftestOutcome::Missed, miss_msg.to_string())
    } else if good.regressed {
        (
            SelftestOutcome::FalsePositive,
            "diff_receipts falsely flagged identical clean receipts.".to_string(),
        )
    } else {
        (SelftestOutcome::Caught, ok_msg.to_string())
    };
    SelftestRow {
        id,
        lang: "receipt",
        expected_check: "diff_receipts",
        outcome,
        detail,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReceiptTaintState {
    Clean,
    Tainted,
}

pub(crate) fn sample_receipt(
    state: ReceiptTaintState,
    unsafe_blocks: usize,
    tests: TestCounts,
) -> VerificationReceipt {
    let tainted = state == ReceiptTaintState::Tainted;
    VerificationReceipt {
        schema_version: 1,
        generated_at: "2026-12-10T00:00:00Z".to_string(),
        git_head: Some("0000000".to_string()),
        git_dirty: false,
        toolchain_versions: BTreeMap::new(),
        lockfile_hashes: BTreeMap::new(),
        status: Status::Pass,
        tainted,
        taint_reasons: if tainted {
            vec!["Optional check skipped".to_string()]
        } else {
            Vec::new()
        },
        verified_steps: vec!["static_audit".to_string()],
        failed_steps: Vec::new(),
        degraded_steps: Vec::new(),
        skipped_steps: Vec::new(),
        assumptions: CodeAssumptions {
            unsafe_blocks,
            ..CodeAssumptions::default()
        },
        audit: AuditSummary::default(),
        tests,
    }
}
