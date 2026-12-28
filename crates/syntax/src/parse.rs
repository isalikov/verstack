//! Moves the last tree through the patches, so that tree-sitter parses only the changed parts again. Finds a large
//! new error, below which the lines keep older colours.

use std::{ops::Range, sync::Arc};

use tree_sitter::{InputEdit, Node, Point as TreePoint, Tree};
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
#[cfg(test)]
pub(crate) fn edited_tree(
    tree: &Tree,
    old: &Snapshot,
    new: &Snapshot,
    patches: &[Arc<Patch>],
) -> Option<Tree> {
    hunks(old, new, patches).map(|hunks| edited(tree, old, new, &hunks))
}

/// The changes from `old` to `new` in one list. `None` if the patches do not lead from `old` to `new`.
pub(crate) fn hunks(old: &Snapshot, new: &Snapshot, patches: &[Arc<Patch>]) -> Option<Vec<Hunk>> {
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
    fits(&hunks, old, new).then_some(hunks)
}

/// A tree of `old`, edited to fit the text of `new`, which `hunks` make from `old`.
pub(crate) fn edited(tree: &Tree, old: &Snapshot, new: &Snapshot, hunks: &[Hunk]) -> Tree {
    let mut tree = tree.clone();
    // In this order, the tree before each edit has the text of `new` up to the edit and of `old` after it.
    for hunk in hunks {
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
    tree
}

/// An error changes more lines than this outside the lines of an edit, and they keep their older colours.
const LARGE_ERROR: usize = 20;

/// With more changes than this since the older tree, for example after Replace All, the older colours end.
const MAX_CHANGES: usize = 1_000;

/// Whether `tree` has an error at the lines that `hunks` changed, and its nodes differ from those of `good`, the last
/// tree without such an error, more than [`LARGE_ERROR`] lines above or below these lines. If the last version kept
/// older colours (`going`), an error at another place is sufficient: in YAML the lines below an item in a mapping
/// change their meaning without an error of their own. Only two lines are compared: a comparison of the whole trees
/// takes 40 ms in a JSON of 6 MB. `changes` go from the text of `good` to `new`. The rule is in
/// `docs/specs/languages.md`, section 7.
pub(crate) fn large_error(
    good: &Tree,
    tree: &Tree,
    new: &Snapshot,
    hunks: &[Hunk],
    changes: &[Hunk],
    going: bool,
) -> bool {
    let (Some(first), Some(last)) = (hunks.first(), hunks.last()) else {
        return false;
    };
    if changes.len() > MAX_CHANGES {
        return false;
    }
    let (top, bottom) = (
        new.point(first.new.start).line,
        new.point(last.new.end).line,
    );
    let lines = new.line_range(top).start..new.line_range(bottom).end;
    // An error that ends at the line break before the lines also counts.
    let near = lines.start.saturating_sub(1)..lines.end + 1;
    if !(going && tree.root_node().has_error()) && errors(tree, &near).is_empty() {
        return false;
    }
    let far = [
        top.checked_sub(LARGE_ERROR + 1),
        Some(bottom + LARGE_ERROR + 1),
    ];
    far.into_iter()
        .flatten()
        .filter(|&line| line < new.line_count())
        .any(|line| {
            let offset = new.line_range(line).start;
            path(good, offset) != path(tree, offset)
        })
}

/// The whole lines of the text of `new` that `hunks` changed, sorted and joined. A deletion changes its line too.
pub(crate) fn lines(new: &Snapshot, hunks: &[Hunk]) -> Vec<Range<usize>> {
    let mut lines: Vec<Range<usize>> = Vec::new();
    for hunk in hunks {
        let start = new.line_range(new.point(hunk.new.start).line).start;
        let end = new.line_range(new.point(hunk.new.end).line).end;
        match lines.last_mut() {
            // The next line starts after the line break of the last one. The hunks are sorted, so `end` grows.
            Some(last) if start <= last.end + 1 => last.end = end,
            _ => lines.push(start..end),
        }
    }
    lines
}

/// The kinds of the named nodes from the root down to the token at `offset`.
fn path(tree: &Tree, offset: usize) -> Vec<u16> {
    let mut cursor = tree.walk();
    let mut kinds = vec![cursor.node().kind_id()];
    while cursor.goto_first_child_for_byte(offset).is_some() {
        if cursor.node().is_named() {
            kinds.push(cursor.node().kind_id());
        }
    }
    kinds
}

/// The error and missing nodes that meet `lines`, without those inside other error nodes. A walk with a cursor:
/// after an error the tree can be 5,000 levels deep. The root can be an error that ends before the end of the text.
fn errors<'t>(tree: &'t Tree, lines: &Range<usize>) -> Vec<Node<'t>> {
    let meets = |node: Node| node.start_byte() <= lines.end && node.end_byte() >= lines.start;
    let mut found = Vec::new();
    let mut cursor = tree.walk();
    'down: loop {
        let node = cursor.node();
        if meets(node) {
            if node.is_error() || node.is_missing() {
                found.push(node);
            } else if node.has_error() && cursor.goto_first_child_for_byte(lines.start).is_some() {
                continue;
            }
        }
        // To the next node that can meet the lines. The siblings after one that starts after them start after them too.
        loop {
            if cursor.goto_next_sibling() && cursor.node().start_byte() <= lines.end {
                continue 'down;
            }
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}

/// Joins two patches that follow one another: `a` from version 1 to 2 and `b` from 2 to 3. The result goes from
/// 1 to 3.
pub(crate) fn compose(a: &[Hunk], b: &[Hunk]) -> Vec<Hunk> {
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
