// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bytes of a download as ranges, which eD2K parts and `ed3k` pieces are both views of (`Protocol.md` §14.4).

use std::ops::Range;

use rangemap::RangeSet;

/// The bytes of a file that came from somewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByteAvailability {
    file_size: u64,
    ranges: RangeSet<u64>,
}

impl ByteAvailability {
    pub fn new(file_size: u64) -> Self {
        Self { file_size, ranges: RangeSet::new() }
    }

    /// Adds the bytes of `[start, end)` that are in the file.
    pub fn mark_range(&mut self, start: u64, end: u64) {
        let end = end.min(self.file_size);
        if start < end {
            self.ranges.insert(start..end);
        }
    }

    pub fn clear_range(&mut self, start: u64, end: u64) {
        if start < end {
            self.ranges.remove(start..end);
        }
    }

    /// Takes every byte out.
    pub fn take(&mut self) -> Vec<Range<u64>> {
        std::mem::take(&mut self.ranges).into_iter().collect()
    }

    /// Whether every byte of `[start, end)` is there.
    pub fn covers(&self, start: u64, end: u64) -> bool {
        start >= end || self.ranges.gaps(&(start..end)).next().is_none()
    }
}
