//! Regression diffing between a base verification receipt and a head receipt (`deslop inspect --diff`).

#[cfg(test)]
mod tests;

use core_contract::types::VerificationReceipt;
use serde_json::json;

/// Signed delta (`head - base`) across all safety, waiver, and gate metrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptDiff {
    /// True if head regressed on any safety, waiver, failed-step, or taint criterion.
    pub regressed: bool,
    /// Base commit SHA, if recorded.
    pub base_git_head: Option<String>,
    /// Head commit SHA, if recorded.
    pub head_git_head: Option<String>,
    /// Base taint flag.
    pub base_tainted: bool,
    /// Head taint flag.
    pub head_tainted: bool,
    /// Change in waived findings.
    pub waived_delta: i64,
    /// Change in expired waivers.
    pub expired_waivers_delta: i64,
    /// Change in lint `allow` attributes.
    pub allow_attributes_delta: i64,
    /// Change in production `unsafe` blocks.
    pub unsafe_blocks_delta: i64,
    /// Change in FFI `extern` boundaries.
    pub ffi_externs_delta: i64,
    /// Change in inline assembly blocks.
    pub inline_asm_delta: i64,
    /// Change in skipped gate steps.
    pub skipped_steps_delta: i64,
    /// Change in degraded gate steps.
    pub degraded_steps_delta: i64,
    /// Change in active audit errors.
    pub errors_delta: i64,
    /// Change in active audit warnings.
    pub warnings_delta: i64,
    /// Change in executed passing tests (`head - base`).
    pub tests_passed_delta: i64,
    /// Change in ignored/skipped tests (`head - base`).
    pub tests_ignored_delta: i64,
    /// Newly introduced runtime capability categories absent in the base receipt (`exec`, `network`, `ffi_cgo`, `dynamic_eval`).
    pub added_capabilities: Vec<String>,
    /// Self-explanatory list of every detected regression.
    pub regression_reasons: Vec<String>,
}

struct MetricDeltas {
    waived_delta: i64,
    expired_waivers_delta: i64,
    allow_attributes_delta: i64,
    unsafe_blocks_delta: i64,
    ffi_externs_delta: i64,
    inline_asm_delta: i64,
    skipped_steps_delta: i64,
    degraded_steps_delta: i64,
    errors_delta: i64,
    warnings_delta: i64,
    tests_passed_delta: i64,
    tests_ignored_delta: i64,
}

/// Compares `base` vs. `head` and explains every regression in plain language.
#[must_use]
pub fn diff_receipts(base: &VerificationReceipt, head: &VerificationReceipt) -> ReceiptDiff {
    let deltas = compute_deltas(base, head);
    let added_capabilities = detect_added_capabilities(base, head);
    let mut regression_reasons = collect_step_and_safety_regressions(base, head, &deltas);
    collect_test_and_audit_regressions(base, head, &deltas, &mut regression_reasons);
    if !added_capabilities.is_empty() {
        regression_reasons.push(format!(
            "Head introduced new runtime capability surface(s) not present in base: {}. Audit supply-chain/privilege impact or refresh the approved baseline receipt after review.",
            added_capabilities.join(", ")
        ));
    }

    ReceiptDiff {
        regressed: !regression_reasons.is_empty(),
        base_git_head: base.git_head.clone(),
        head_git_head: head.git_head.clone(),
        base_tainted: base.tainted,
        head_tainted: head.tainted,
        waived_delta: deltas.waived_delta,
        expired_waivers_delta: deltas.expired_waivers_delta,
        allow_attributes_delta: deltas.allow_attributes_delta,
        unsafe_blocks_delta: deltas.unsafe_blocks_delta,
        ffi_externs_delta: deltas.ffi_externs_delta,
        inline_asm_delta: deltas.inline_asm_delta,
        skipped_steps_delta: deltas.skipped_steps_delta,
        degraded_steps_delta: deltas.degraded_steps_delta,
        errors_delta: deltas.errors_delta,
        warnings_delta: deltas.warnings_delta,
        tests_passed_delta: deltas.tests_passed_delta,
        tests_ignored_delta: deltas.tests_ignored_delta,
        added_capabilities,
        regression_reasons,
    }
}

fn detect_added_capabilities(
    base: &VerificationReceipt,
    head: &VerificationReceipt,
) -> Vec<String> {
    head.assumptions
        .capabilities
        .iter()
        .filter(|(cap, head_count)| {
            **head_count > 0
                && base
                    .assumptions
                    .capabilities
                    .get(*cap)
                    .copied()
                    .unwrap_or(0)
                    == 0
        })
        .map(|(cap, _)| cap.clone())
        .collect()
}

fn compute_deltas(base: &VerificationReceipt, head: &VerificationReceipt) -> MetricDeltas {
    MetricDeltas {
        waived_delta: delta_usize(head.assumptions.waived_count, base.assumptions.waived_count),
        expired_waivers_delta: delta_usize(
            head.assumptions.expired_waivers,
            base.assumptions.expired_waivers,
        ),
        allow_attributes_delta: delta_usize(
            head.assumptions.allow_attributes,
            base.assumptions.allow_attributes,
        ),
        unsafe_blocks_delta: delta_usize(
            head.assumptions.unsafe_blocks,
            base.assumptions.unsafe_blocks,
        ),
        ffi_externs_delta: delta_usize(head.assumptions.ffi_externs, base.assumptions.ffi_externs),
        inline_asm_delta: delta_usize(head.assumptions.inline_asm, base.assumptions.inline_asm),
        skipped_steps_delta: delta_usize(head.skipped_steps.len(), base.skipped_steps.len()),
        degraded_steps_delta: delta_usize(head.degraded_steps.len(), base.degraded_steps.len()),
        errors_delta: delta_usize(head.audit.errors, base.audit.errors),
        warnings_delta: delta_usize(head.audit.warnings, base.audit.warnings),
        tests_passed_delta: delta_usize(head.tests.passed, base.tests.passed),
        tests_ignored_delta: delta_usize(head.tests.ignored, base.tests.ignored),
    }
}

fn collect_step_and_safety_regressions(
    base: &VerificationReceipt,
    head: &VerificationReceipt,
    deltas: &MetricDeltas,
) -> Vec<String> {
    let mut regression_reasons = Vec::new();
    if !head.failed_steps.is_empty() {
        regression_reasons.push(format!(
            "Head receipt has failing gate step(s): {}. Fix these failures before merging.",
            head.failed_steps.join(", ")
        ));
    }
    if !base.tainted && head.tainted {
        regression_reasons.push(format!(
            "Verification became TAINTED (base was clean, head is tainted: {}).",
            head.taint_reasons.join("; ")
        ));
    }
    if deltas.waived_delta > 0 {
        regression_reasons.push(format!(
            "Active rule waivers increased by +{}. Fix the code instead of hiding violations behind new waivers.",
            deltas.waived_delta
        ));
    }
    if deltas.expired_waivers_delta > 0 {
        regression_reasons.push(format!(
            "Expired waivers increased by +{}. Resolve or remove expired waivers.",
            deltas.expired_waivers_delta
        ));
    }
    if deltas.allow_attributes_delta > 0 {
        regression_reasons.push(format!(
            "Lint #[allow] suppressions increased by +{}. Fix the underlying lint or replace #[allow] with a narrowly scoped `#[expect(..., reason = \"...\")]`.",
            deltas.allow_attributes_delta
        ));
    }
    if deltas.unsafe_blocks_delta > 0 {
        regression_reasons.push(format!(
            "Production `unsafe` blocks increased by +{}. Audit adjacent `// SAFETY:` invariants or remove the `unsafe` block before merging.",
            deltas.unsafe_blocks_delta
        ));
    }
    if deltas.ffi_externs_delta > 0 {
        regression_reasons.push(format!(
            "Production `extern` foreign-function (FFI) boundaries increased by +{}. Audit adjacent `// SAFETY:` invariants or minimize FFI exposure before merging.",
            deltas.ffi_externs_delta
        ));
    }
    if deltas.inline_asm_delta > 0 {
        regression_reasons.push(format!(
            "Inline assembly blocks increased by +{}. Audit adjacent `// SAFETY:` invariants or replace with safe portable code before merging.",
            deltas.inline_asm_delta
        ));
    }
    regression_reasons
}

fn collect_test_and_audit_regressions(
    base: &VerificationReceipt,
    head: &VerificationReceipt,
    deltas: &MetricDeltas,
    regression_reasons: &mut Vec<String>,
) {
    if deltas.skipped_steps_delta > 0 {
        regression_reasons.push(format!(
            "Skipped gate steps increased by +{}. Re-run `deslop gate` without `--skip`.",
            deltas.skipped_steps_delta
        ));
    }
    if deltas.degraded_steps_delta > 0 {
        regression_reasons.push(format!(
            "Degraded gate steps increased by +{}. Run `deslop doctor` to install the missing tool(s) and re-run `deslop gate`.",
            deltas.degraded_steps_delta
        ));
    }
    if deltas.errors_delta > 0 {
        regression_reasons.push(format!(
            "Static audit errors increased by +{}. Run `deslop check` to inspect and fix each finding.",
            deltas.errors_delta
        ));
    }
    if deltas.warnings_delta > 0 {
        regression_reasons.push(format!(
            "Static audit warnings increased by +{}. Run `deslop check` to inspect and fix each warning.",
            deltas.warnings_delta
        ));
    }
    if head.tests.passed < base.tests.passed {
        let dropped = base.tests.passed.saturating_sub(head.tests.passed);
        regression_reasons.push(format!(
            "Passing test count shrank by -{dropped} ({} -> {}). Restore deleted tests or explain intentional removals.",
            base.tests.passed, head.tests.passed
        ));
    }
    if deltas.tests_ignored_delta > 0 {
        regression_reasons.push(format!(
            "Ignored/skipped test count increased by +{}. Fix ignored tests instead of silencing them.",
            deltas.tests_ignored_delta
        ));
    }
}

/// Serializes `ReceiptDiff` to JSON.
#[must_use]
pub fn diff_to_json(diff: &ReceiptDiff) -> String {
    let obj = json!({
        "regressed": diff.regressed,
        "base_git_head": diff.base_git_head,
        "head_git_head": diff.head_git_head,
        "base_tainted": diff.base_tainted,
        "head_tainted": diff.head_tainted,
        "waived_delta": diff.waived_delta,
        "expired_waivers_delta": diff.expired_waivers_delta,
        "allow_attributes_delta": diff.allow_attributes_delta,
        "unsafe_blocks_delta": diff.unsafe_blocks_delta,
        "ffi_externs_delta": diff.ffi_externs_delta,
        "inline_asm_delta": diff.inline_asm_delta,
        "skipped_steps_delta": diff.skipped_steps_delta,
        "degraded_steps_delta": diff.degraded_steps_delta,
        "errors_delta": diff.errors_delta,
        "warnings_delta": diff.warnings_delta,
        "tests_passed_delta": diff.tests_passed_delta,
        "tests_ignored_delta": diff.tests_ignored_delta,
        "added_capabilities": diff.added_capabilities,
        "regression_reasons": diff.regression_reasons,
    });
    format!("{obj:#}\n")
}

fn delta_usize(head: usize, base: usize) -> i64 {
    let h = i64::try_from(head).unwrap_or(i64::MAX);
    let b = i64::try_from(base).unwrap_or(i64::MAX);
    h.saturating_sub(b)
}
