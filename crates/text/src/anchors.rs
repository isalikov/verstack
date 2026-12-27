use std::ops::Range;

use crate::{Document, Side, Version};

/// Ranges with data that stay with their text: errors, highlighting, bookmarks.
///
/// The owner keeps the list and moves it when it needs the positions. The document does not know about it.
#[derive(Clone, Debug)]
pub struct Anchors<T> {
    version: Version,
    ranges: Vec<(Range<usize>, T)>,
}

impl<T> Anchors<T> {
    /// `ranges` are positions in `version`, in any order.
    pub fn new(version: Version, mut ranges: Vec<(Range<usize>, T)>) -> Self {
        ranges.sort_by_key(|(range, _)| range.start);
        Self { version, ranges }
    }

    /// Moves all ranges to the current version. Text that appears at the edge of a range stays outside it.
    /// If all text of a range is replaced, it becomes empty at the start of the new text.
    /// `false`: the list is too old, drop it.
    #[must_use]
    pub fn advance(&mut self, document: &Document) -> bool {
        let Some(patches) = document.patches_since(self.version) else {
            return false;
        };
        for patch in &patches {
            for (range, _) in &mut self.ranges {
                let start = patch.move_offset(range.start, Side::After);
                let end = patch.move_offset(range.end, Side::Before);
                *range = start.min(end)..end;
            }
        }
        // An empty range can come before the ranges that started before it.
        if !self.ranges.is_sorted_by_key(|(range, _)| range.start) {
            self.ranges.sort_by_key(|(range, _)| range.start);
        }
        self.version = document.version();
        true
    }

    pub fn version(&self) -> Version {
        self.version
    }

    /// Sorted by the start.
    pub fn ranges(&self) -> &[(Range<usize>, T)] {
        &self.ranges
    }
}
