//! Edits of the text at each caret, and how they join into undo steps: sections 3 and 5 of
//! `docs/specs/editor.md`. No window: the functions read a snapshot.

use std::ops::Range;

use unicode_properties::{GeneralCategoryGroup, UnicodeEmoji, UnicodeGeneralCategory};
use verstack_text::{Edit, Selection, Selections, Snapshot, StepId};

use crate::motion::primary_index;

/// Edits for one transaction and the selections after them.
#[derive(Debug)]
pub(crate) struct Transaction {
    pub edits: Vec<Edit>,
    pub after: Selections,
}

/// Replaces each selection with `text`. The caret goes after the new text.
pub(crate) fn insert(selections: &Selections, text: &str) -> Transaction {
    replace(selections, |selection| (range(selection), text))
}

/// Deletes each selection, or the cluster before each caret. In a letter with combining marks, only the last mark.
/// Also tells whether a caret joins two lines: such a Backspace is an undo step of its own.
pub(crate) fn backspace(snapshot: &Snapshot, selections: &Selections) -> (Transaction, bool) {
    let mut joins = false;
    let transaction = replace(selections, |selection| {
        if selection.tail != selection.caret {
            return (range(selection), "");
        }
        let caret = selection.caret;
        let start = snapshot.previous_caret(caret);
        let cluster = snapshot.text(start..caret);
        joins |= cluster.ends_with('\n');
        match cluster.char_indices().next_back() {
            Some((last, _)) if deletes_last_mark(&cluster) => (start + last..caret, ""),
            _ => (start..caret, ""),
        }
    });
    (transaction, joins)
}

/// Deletes each selection, or the cluster after each caret.
pub(crate) fn delete(snapshot: &Snapshot, selections: &Selections) -> Transaction {
    replace(selections, |selection| {
        if selection.tail != selection.caret {
            return (range(selection), "");
        }
        (selection.caret..snapshot.next_caret(selection.caret), "")
    })
}

/// Whether Backspace deletes only the last character of `cluster`: a letter with combining marks, and not an emoji
/// sequence.
fn deletes_last_mark(cluster: &str) -> bool {
    let mut chars = cluster.chars();
    let (Some(first), Some(last)) = (chars.next(), chars.next_back()) else {
        return false;
    };
    !first.is_emoji_char()
        && !cluster.contains(['\u{200d}', '\u{fe0f}', '\u{20e3}'])
        && last.general_category_group() == GeneralCategoryGroup::Mark
}

fn range(selection: &Selection) -> Range<usize> {
    selection.tail.min(selection.caret)..selection.tail.max(selection.caret)
}

/// Replaces a range at each selection. Each caret goes to the end of its new text. If two ranges overlap, the
/// later one starts where the earlier one ends.
fn replace<'a>(
    selections: &Selections,
    mut edit: impl FnMut(&Selection) -> (Range<usize>, &'a str),
) -> Transaction {
    let mut edits: Vec<Edit> = Vec::with_capacity(selections.all().len());
    let mut carets = Vec::with_capacity(edits.capacity());
    let mut shift: isize = 0;
    for selection in selections.all() {
        let (mut range, text) = edit(selection);
        if let Some(previous) = edits.last() {
            range.start = range.start.max(previous.range.end);
            range.end = range.end.max(range.start);
        }
        let caret = (range.start as isize + shift) as usize + text.len();
        shift += text.len() as isize - range.len() as isize;
        carets.push(Selection {
            tail: caret,
            caret,
            goal: None,
        });
        edits.push(Edit {
            range,
            text: text.to_owned(),
        });
    }
    Transaction {
        edits,
        after: Selections::new(carets, primary_index(selections)),
    }
}

/// What a command does to the text. Commands of one kind in a row make one undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    Typing,
    Enter,
    Deletion,
    /// A step of its own, for example a Backspace that joins two lines.
    Alone,
}

/// The undo step of the commands of one view.
#[derive(Default)]
pub(crate) struct Grouping(Option<(StepId, EditKind)>);

impl Grouping {
    /// The step for the next command. It continues the current step if the kind is the same.
    pub fn step(&mut self, kind: EditKind) -> StepId {
        match self.0 {
            Some((step, current)) if current == kind && kind != EditKind::Alone => step,
            _ => {
                let step = StepId::new();
                self.0 = (kind != EditKind::Alone).then_some((step, kind));
                step
            }
        }
    }

    /// The next command starts a new step: after a caret move, an edit of another view, undo and redo.
    pub fn end(&mut self) {
        self.0 = None;
    }
}
