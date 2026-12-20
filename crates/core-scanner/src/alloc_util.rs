//! Allocator-parameterized hot-path buffers built on the stabilized Rust 1.100 `std::alloc::Allocator` API.

use std::alloc::{Allocator, Global};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

/// Average bytes-per-line heuristic for pre-sizing line-offset tables without over-allocating.
const AVG_BYTES_PER_LINE: usize = 40;

/// Byte-offset index mapping UTF-8 byte offsets to 1-based line numbers,
/// parameterized over any `std::alloc::Allocator` (defaulting to `Global`).
#[derive(Debug)]
pub struct LineIndex<A: Allocator = Global> {
    starts: Vec<usize, A>,
}

impl LineIndex<Global> {
    /// Builds a `LineIndex` backed by the global allocator.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        Self::new_in(raw, Global)
    }
}

impl<A: Allocator> LineIndex<A> {
    /// Builds a `LineIndex` backed by a caller-supplied `std::alloc::Allocator`.
    #[must_use]
    pub fn new_in(raw: &str, alloc: A) -> Self {
        let est_lines = (raw.len() / AVG_BYTES_PER_LINE).saturating_add(16);
        let mut starts = Vec::with_capacity_in(est_lines, alloc);
        starts.push(0);
        for (idx, _) in raw.match_indices('\n') {
            starts.push(idx + 1);
        }
        Self { starts }
    }

    /// Returns the 1-based line number containing `byte_offset`.
    #[must_use]
    pub fn line_of(&self, byte_offset: usize) -> usize {
        self.starts.partition_point(|&s| s <= byte_offset).max(1)
    }

    /// Returns the number of indexed line starts.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }
}

/// Splits `raw` into line slices stored in a pre-sized `Vec` backed by `alloc`.
#[must_use]
pub fn collect_lines_in<A: Allocator>(raw: &str, alloc: A) -> Vec<&str, A> {
    let est_lines = (raw.len() / AVG_BYTES_PER_LINE).saturating_add(16);
    let mut lines = Vec::with_capacity_in(est_lines, alloc);
    lines.extend(raw.lines());
    lines
}

/// Reads up to `cap` bytes from `path` into a pre-sized `Vec<u8, A>` allocated via `alloc`.
///
/// Returns `None` if the file cannot be opened/read or exceeds `cap` bytes.
#[must_use]
pub fn read_bounded_bytes_in<A: Allocator>(
    path: &Path,
    cap: usize,
    alloc: A,
) -> Option<Vec<u8, A>> {
    let mut handle = fs::File::open(path).ok()?;
    let hinted_len = handle
        .metadata()
        .ok()
        .and_then(|m| usize::try_from(m.len()).ok())
        .map_or(0, |len| len.min(cap));
    let mut buf = Vec::with_capacity_in(hinted_len, alloc);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = match handle.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        if buf.len().saturating_add(n) > cap {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Some(buf)
}

#[cfg(test)]
mod tests {
    use std::alloc::System;

    use super::*;

    #[test]
    fn line_index_supports_global_and_system_allocators() {
        let src = "alpha\nbeta\ngamma\n";
        let global_idx = LineIndex::new(src);
        let sys_idx = LineIndex::new_in(src, System);
        assert_eq!(global_idx.line_count(), sys_idx.line_count());
        assert_eq!(global_idx.line_of(0), 1);
        assert_eq!(sys_idx.line_of(6), 2);
        assert_eq!(sys_idx.line_of(11), 3);
    }

    #[test]
    fn collect_lines_in_preserves_lines() {
        let lines = collect_lines_in("a\nb\nc", System);
        assert_eq!(lines.as_slice(), &["a", "b", "c"]);
    }
}
