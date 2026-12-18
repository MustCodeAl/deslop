//! Production escape-hatch and capability metrics collected during Rust source scanning.

use std::collections::BTreeMap;

use core_contract::types::CodeAssumptions;

use super::checks::has_unsafe_token;
use crate::strip::{StrippedLine, has_macro_call, has_word};

/// Counts lint allowances, `unsafe`, FFI `extern`, inline `asm!`, and static capabilities in non-test lines.
pub(crate) fn count_stripped_assumptions(stripped: &[StrippedLine]) -> CodeAssumptions {
    let mut assumptions = CodeAssumptions::default();
    let mut capabilities = BTreeMap::new();
    for line in stripped {
        if line.in_test {
            continue;
        }
        let trimmed = line.code.trim();
        if trimmed.starts_with("#[allow(") || trimmed.starts_with("#![allow(") {
            assumptions.allow_attributes += 1;
        }
        if has_unsafe_token(trimmed) {
            assumptions.unsafe_blocks += 1;
        }
        if has_word(trimmed, "extern") && trimmed.contains('"') {
            assumptions.ffi_externs += 1;
            bump_cap(&mut capabilities, "ffi_cgo", 1);
        }
        if has_macro_call(trimmed, "asm")
            || has_macro_call(trimmed, "naked_asm")
            || has_macro_call(trimmed, "global_asm")
        {
            assumptions.inline_asm += 1;
        }
        if trimmed.contains("Command::new(") {
            bump_cap(&mut capabilities, "exec", 1);
        }
        if trimmed.contains("TcpStream")
            || trimmed.contains("TcpListener")
            || trimmed.contains("UdpSocket")
            || trimmed.contains("reqwest::")
        {
            bump_cap(&mut capabilities, "network", 1);
        }
    }
    assumptions.capabilities = capabilities;
    assumptions
}

fn bump_cap(map: &mut BTreeMap<String, usize>, key: &str, count: usize) {
    if count > 0 {
        *map.entry(key.to_string()).or_insert(0) += count;
    }
}

/// Sums production assumption and capability counters across parallel file scans.
pub(crate) fn merge_assumptions(mut a: CodeAssumptions, b: CodeAssumptions) -> CodeAssumptions {
    a.allow_attributes = a.allow_attributes.saturating_add(b.allow_attributes);
    a.unsafe_blocks = a.unsafe_blocks.saturating_add(b.unsafe_blocks);
    a.ffi_externs = a.ffi_externs.saturating_add(b.ffi_externs);
    a.inline_asm = a.inline_asm.saturating_add(b.inline_asm);
    for (cap, count) in b.capabilities {
        if count > 0 {
            let entry = a.capabilities.entry(cap).or_insert(0);
            *entry = entry.saturating_add(count);
        }
    }
    a
}
