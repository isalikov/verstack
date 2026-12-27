use std::ops::Range;

use crate::Version;

/// A replacement of one range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

/// What one transaction changed. It moves positions from the version before to the version after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub before: Version,
    pub after: Version,
    /// Sorted. They do not overlap.
    pub hunks: Vec<Hunk>,
}

/// One replaced range: where it was before the transaction, and where the new text is after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// Where a position goes when text appears exactly at it, or when the text around it is replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// It stays before the new text.
    Before,
    /// It goes after the new text.
    After,
}

impl Patch {
    /// An offset in a replaced range, also at one of its two ends, goes to the start of the new text with
    /// [`Side::Before`] and to its end with [`Side::After`]. Other offsets keep their text.
    pub fn move_offset(&self, offset: usize, side: Side) -> usize {
        let i = self.hunks.partition_point(|hunk| hunk.old.end < offset);
        match self.hunks.get(i) {
            Some(hunk) if hunk.old.start <= offset => match side {
                Side::Before => hunk.new.start,
                Side::After => hunk.new.end,
            },
            _ => match i.checked_sub(1) {
                Some(previous) => {
                    let hunk = &self.hunks[previous];
                    hunk.new.end + (offset - hunk.old.end)
                }
                None => offset,
            },
        }
    }
}
