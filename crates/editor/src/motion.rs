//! Caret movement by keys: section 1 of `docs/specs/editor.md`. No window: the functions read a snapshot.

use std::{ops::Range, sync::Arc};

use verstack_text::{Patch, Selection, Selections, Snapshot, Version};

use crate::columns::{Columns, cluster_start};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motion {
    Left,
    Right,
    Up,
    Down,
    PreviousWord,
    NextWord,
    LineStart,
    LineEnd,
    TextStart,
    TextEnd,
    /// Lines up or down, for the page keys. Stops at the first or the last line.
    Lines(isize),
}

/// Moves each caret. With `select`, the other end of each selection stays.
pub(crate) fn move_carets(
    snapshot: &Snapshot,
    columns: &Columns,
    selections: &Selections,
    motion: Motion,
    select: bool,
) -> Selections {
    let list = selections
        .all()
        .iter()
        .map(|&selection| {
            let (caret, goal) = target(snapshot, columns, selection, motion, select);
            Selection {
                tail: if select { selection.tail } else { caret },
                caret,
                goal,
            }
        })
        .collect();
    Selections::new(list, primary_index(selections))
}

/// The index of the primary selection in [`Selections::all`].
pub(crate) fn primary_index(selections: &Selections) -> usize {
    let primary = selections.primary();
    selections
        .all()
        .iter()
        .position(|selection| selection == primary)
        .expect("the primary is in the list")
}

/// Where the caret goes, and its remembered column.
fn target(
    snapshot: &Snapshot,
    columns: &Columns,
    selection: Selection,
    motion: Motion,
    select: bool,
) -> (usize, Option<u32>) {
    let caret = selection.caret;
    let collapse = !select && selection.tail != caret;
    let vertical = |lines: isize, stop: bool| {
        let line = snapshot.point(caret).line as isize + lines;
        let last = snapshot.line_count() as isize - 1;
        if stop && !(0..=last).contains(&line) {
            return (caret, selection.goal);
        }
        let goal = selection
            .goal
            .unwrap_or_else(|| columns.column(snapshot, caret));
        let line = line.clamp(0, last) as usize;
        (columns.offset(snapshot, line, goal), Some(goal))
    };
    match motion {
        Motion::Left if collapse => (selection.tail.min(caret), None),
        Motion::Right if collapse => (selection.tail.max(caret), None),
        Motion::Left => (snapshot.previous_caret(caret), None),
        Motion::Right => (snapshot.next_caret(caret), None),
        Motion::Up => vertical(-1, true),
        Motion::Down => vertical(1, true),
        Motion::Lines(lines) => vertical(lines, false),
        Motion::PreviousWord => (snapshot.previous_word(caret), None),
        Motion::NextWord => (snapshot.next_word(caret), None),
        Motion::LineStart => (line_start(snapshot, caret), None),
        Motion::LineEnd => (line_end(snapshot, caret), None),
        Motion::TextStart => (0, None),
        Motion::TextEnd => (snapshot.len(), None),
    }
}

/// Smart Home: from the text to the first character that is not whitespace, from there or from the indent to
/// column 0, from column 0 back to that character.
pub(crate) fn line_start(snapshot: &Snapshot, caret: usize) -> usize {
    let line = snapshot.line_range(snapshot.point(caret).line);
    let text_start = indent_end(snapshot, &line);
    if caret == line.start || caret > text_start {
        text_start
    } else {
        line.start
    }
}

/// The first press stops before the whitespace at the end of the line, the next goes to the end.
pub(crate) fn line_end(snapshot: &Snapshot, caret: usize) -> usize {
    let line = snapshot.line_range(snapshot.point(caret).line);
    let text_end = trailing_start(snapshot, &line);
    if caret < text_end { text_end } else { line.end }
}

pub(crate) fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// The end of the spaces and tabs at the start of `line`.
fn indent_end(snapshot: &Snapshot, line: &Range<usize>) -> usize {
    leading_end(snapshot, line, is_blank)
}

/// The end of the characters at the start of `range` for which `f` is true. Reads in parts and stops at the first
/// other character, so that a long line costs as much as a short one.
pub(crate) fn leading_end(snapshot: &Snapshot, range: &Range<usize>, f: fn(char) -> bool) -> usize {
    let mut offset = range.start;
    for chunk in snapshot.chunks(range.clone()) {
        let kept = chunk.len() - chunk.trim_start_matches(f).len();
        offset += kept;
        if kept < chunk.len() {
            break;
        }
    }
    offset
}

/// The start of the spaces and tabs at the end of `line`. Reads back from the end in parts, so that a long line
/// costs as much as a short one.
pub(crate) fn trailing_start(snapshot: &Snapshot, line: &Range<usize>) -> usize {
    const PART: usize = 1024;
    let mut end = line.end;
    while end > line.start {
        let start = snapshot.clip(end.saturating_sub(PART).max(line.start));
        let text = snapshot.text(start..end);
        let kept = text.trim_end_matches(is_blank).len();
        if kept > 0 {
            return start + kept;
        }
        end = start;
    }
    line.start
}

/// Moves selections through the changes that another view made. `patches` is `None` if the log of patches no
/// longer goes back so far. An end inside a cluster goes to the start of the cluster.
pub(crate) fn follow_changes(
    selections: &Selections,
    patches: Option<&[Arc<Patch>]>,
    snapshot: &Snapshot,
) -> Selections {
    let mut moved = selections.clone();
    match patches {
        Some(patches) => patches.iter().for_each(|patch| moved.move_through(patch)),
        None => {
            let list = moved
                .all()
                .iter()
                .map(|selection| Selection {
                    tail: snapshot.clip(selection.tail),
                    caret: snapshot.clip(selection.caret),
                    goal: None,
                })
                .collect();
            moved = Selections::new(list, primary_index(selections));
        }
    }
    let list = moved
        .all()
        .iter()
        .map(|selection| Selection {
            tail: cluster_start(snapshot, selection.tail),
            caret: cluster_start(snapshot, selection.caret),
            goal: selection.goal,
        })
        .collect();
    Selections::new(list, primary_index(&moved))
}

/// The chain of Extend Selection in one version of the text. Shrink Selection goes back through it. After any
/// change of the text, also by another view or by undo, the chain is empty.
#[derive(Default)]
pub(crate) struct ExtendChain {
    version: Option<Version>,
    /// The selections before each press.
    before: Vec<Selections>,
    /// What the chain selected last.
    last: Option<Selections>,
}

impl ExtendChain {
    /// Remembers that Extend Selection changed `from` to `to` in `version`. If `from` is not what the chain
    /// selected last, a new chain starts.
    pub fn push(&mut self, version: Version, from: Selections, to: Selections) {
        if !self.ends_with(version, &from) {
            self.before.clear();
        }
        self.version = Some(version);
        self.before.push(from);
        self.last = Some(to);
    }

    /// The selections before the last press, if `current` is what the chain selected last in `version`.
    pub fn pop(&mut self, version: Version, current: &Selections) -> Option<Selections> {
        if !self.ends_with(version, current) {
            return None;
        }
        let previous = self.before.pop()?;
        self.last = Some(previous.clone());
        Some(previous)
    }

    fn ends_with(&self, version: Version, current: &Selections) -> bool {
        self.version == Some(version) && self.last.as_ref() == Some(current)
    }
}
