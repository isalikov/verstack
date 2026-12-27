//! Moves the last tree through the patches, so that tree-sitter parses only the changed parts again.

use std::{ops::Range, sync::Arc};

use tree_sitter::{InputEdit, Point as TreePoint, Tree};
use verstack_text::{Hunk, Patch, Point, Snapshot};

/// The text at `offset`, for tree-sitter. Rope pieces end between characters, so tree-sitter asks only for
/// offsets between characters; the slice of bytes is for safety if it does not.
pub(crate) fn read(snapshot: &Snapshot, offset: usize) -> &[u8] {
    if offset >= snapshot.len() {
        return &[];
    }
    let start = snapshot.clip(offset);
    &snapshot.chunk_at(start).as_bytes()[offset - start..]
}

/// The tree of `old`, edited to fit the text of `new`. `None` if the patches do not lead from `old` to `new`.
pub(crate) fn edited_tree(
    tree: &Tree,
    old: &Snapshot,
    new: &Snapshot,
    patches: &[Arc<Patch>],
) -> Option<Tree> {
    let mut version = old.version();
    for patch in patches {
        if patch.before != version {
            return None;
        }
        version = patch.after;
    }
    if version != new.version() {
        return None;
    }
    // The texts between the patches are gone, and tree-sitter needs a line and a column at each edit. Thus one
    // list of hunks from `old` to `new` takes the place of the patches: then each position is in one of the two.
    let hunks = patches
        .iter()
        .fold(Vec::new(), |hunks, patch| compose(&hunks, &patch.hunks));
    if !fits(&hunks, old, new) {
        return None;
    }
    let mut tree = tree.clone();
    // In this order, the tree before each edit has the text of `new` up to the edit and of `old` after it.
    for hunk in &hunks {
        let start = tree_point(new.point(hunk.new.start));
        tree.edit(&InputEdit {
            start_byte: hunk.new.start,
            old_end_byte: hunk.new.start + hunk.old.len(),
            new_end_byte: hunk.new.end,
            start_position: start,
            old_end_position: advance(start, old.point(hunk.old.start), old.point(hunk.old.end)),
            new_end_position: tree_point(new.point(hunk.new.end)),
        });
    }
    Some(tree)
}

/// Joins two patches that follow one another: `a` from version 1 to 2 and `b` from 2 to 3. The result goes from
/// 1 to 3.
fn compose(a: &[Hunk], b: &[Hunk]) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let mut region: Option<Region> = None;
    let (mut ai, mut bi) = (0, 0);
    let (mut a_shift, mut b_shift) = (0, 0);
    while ai < a.len() || bi < b.len() {
        let from_a = bi == b.len() || ai < a.len() && a[ai].new.start <= b[bi].old.start;
        let (middle, a_grow, b_grow) = if from_a {
            ai += 1;
            (a[ai - 1].new.clone(), growth(&a[ai - 1]), 0)
        } else {
            bi += 1;
            (b[bi - 1].old.clone(), 0, growth(&b[bi - 1]))
        };
        match &mut region {
            Some(r) if middle.start <= r.middle.end => {
                r.middle.end = r.middle.end.max(middle.end);
                r.a_grow += a_grow;
                r.b_grow += b_grow;
            }
            _ => {
                if let Some(r) = region.take() {
                    a_shift += r.a_grow;
                    b_shift += r.b_grow;
                    hunks.push(r.hunk());
                }
                region = Some(Region {
                    middle,
                    a_shift,
                    b_shift,
                    a_grow,
                    b_grow,
                });
            }
        }
    }
    hunks.extend(region.map(Region::hunk));
    hunks
}

/// Ranges of version 2 that overlap or touch and that one of the two patches changed.
struct Region {
    middle: Range<usize>,
    /// How much longer the text before the region became in `a` and in `b`.
    a_shift: isize,
    b_shift: isize,
    /// How much longer the region became in `a` and in `b`.
    a_grow: isize,
    b_grow: isize,
}

impl Region {
    fn hunk(self) -> Hunk {
        let at = |offset: usize, shift: isize| offset.checked_add_signed(shift).unwrap_or(0);
        Hunk {
            old: at(self.middle.start, -self.a_shift)
                ..at(self.middle.end, -self.a_shift - self.a_grow),
            new: at(self.middle.start, self.b_shift)
                ..at(self.middle.end, self.b_shift + self.b_grow),
        }
    }
}

fn growth(hunk: &Hunk) -> isize {
    hunk.new.len() as isize - hunk.old.len() as isize
}

/// Whether the hunks are sorted, connect the two lengths and are between characters. Patches of another document
/// can have the same versions, and a wrong position would make a wrong tree without an error.
fn fits(hunks: &[Hunk], old: &Snapshot, new: &Snapshot) -> bool {
    let between = |snapshot: &Snapshot, range: &Range<usize>| {
        range.start <= range.end
            && range.end <= snapshot.len()
            && snapshot.clip(range.start) == range.start
            && snapshot.clip(range.end) == range.end
    };
    let mut shift = 0;
    let mut previous_end = 0;
    for hunk in hunks {
        if hunk.old.start < previous_end
            || hunk.new.start.checked_add_signed(-shift) != Some(hunk.old.start)
            || !between(old, &hunk.old)
            || !between(new, &hunk.new)
        {
            return false;
        }
        shift += growth(hunk);
        previous_end = hunk.old.end;
    }
    old.len().checked_add_signed(shift) == Some(new.len())
}

/// Where a text that goes from `from` to `to` ends if it starts at `start`.
fn advance(start: TreePoint, from: Point, to: Point) -> TreePoint {
    if from.line == to.line {
        TreePoint {
            row: start.row,
            column: start.column + to.column - from.column,
        }
    } else {
        TreePoint {
            row: start.row + to.line - from.line,
            column: to.column,
        }
    }
}

fn tree_point(point: Point) -> TreePoint {
    TreePoint {
        row: point.line,
        column: point.column,
    }
}
