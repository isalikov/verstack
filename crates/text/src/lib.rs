//! The text of one file in memory: versions, edits, undo, anchors and selections.
//!
//! - A position is an offset in UTF-8 bytes, always between two characters (`char`).
//! - The only line break is `\n`. A `\r` is an ordinary character: `project` converts the line ends of files.
//! - A [`Document`] stays on one thread. A [`Snapshot`] does not change, and other threads can read it.
//! - An offset outside the text or inside a character is a mistake of the caller, and the function panics.
//!   For offsets from outside, use [`Snapshot::clip`] first.

// The contract, without the code. Remove this line when the last `todo!` is gone.
#![expect(clippy::todo, unused_variables)]

use std::{borrow::Cow, ops::Range, sync::Arc};

/// The number of a state of one document. It grows with each change, also with undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(u64);

/// A text with its versions and its undo history. Many views can show it.
pub struct Document {}

impl Document {
    pub fn new(text: &str) -> Self {
        todo!()
    }

    pub fn version(&self) -> Version {
        todo!()
    }

    /// Costs the same for each size of the text.
    pub fn snapshot(&self) -> Snapshot {
        todo!()
    }

    /// Applies the edits as one transaction and clears redo.
    ///
    /// All ranges are positions in the current version. They can be in any order and can touch, but not overlap.
    /// Insertions at one offset keep the order of the list.
    ///
    /// Transactions with the same `step`, one after another, undo together.
    /// If a step changes nothing in the end, for example a cancelled composition of an input method, it leaves
    /// no step of undo.
    ///
    /// `before` is what the view had selected; undo gives it back.
    pub fn apply(
        &mut self,
        edits: Vec<Edit>,
        step: StepId,
        before: Option<&Selections>,
    ) -> Arc<Patch> {
        todo!()
    }

    /// Stores what the view selected after the last transaction. Redo gives it back.
    /// Call it directly after [`Document::apply`].
    pub fn set_selections_after(&mut self, after: &Selections) {
        todo!()
    }

    /// What [`Document::undo`] would revert.
    pub fn next_undo(&self) -> Option<NextUndo<'_>> {
        todo!()
    }

    /// Reverts the last step. The document keeps at least 100 steps.
    pub fn undo(&mut self) -> Option<Reverted> {
        todo!()
    }

    /// Applies the last reverted step again.
    pub fn redo(&mut self) -> Option<Reverted> {
        todo!()
    }

    /// The changes from `version` to the current one, the oldest first. With them, the receiver moves an old result.
    /// `None`: the version is too old, and the receiver must drop its result.
    pub fn patches_since(&self, version: Version) -> Option<Vec<Arc<Patch>>> {
        todo!()
    }

    /// Call it when the file on disk has the text of `snapshot`. The document can be newer.
    pub fn mark_saved(&mut self, snapshot: &Snapshot) {
        todo!()
    }

    /// Whether the text differs from the saved one. Undo back to the saved text makes it `false`.
    pub fn is_modified(&self) -> bool {
        todo!()
    }
}

/// One step of undo. Use the same value for changes that the user sees as one action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StepId(u64);

impl StepId {
    /// A value that no other step of this process has, in any document.
    #[expect(clippy::new_without_default, reason = "each value is different")]
    pub fn new() -> Self {
        todo!()
    }
}

/// A step that undo can revert.
#[derive(Clone, Copy, Debug)]
pub struct NextUndo<'a> {
    pub step: StepId,
    /// What the view had selected directly after the step, in the current version.
    /// If the carets are not there now, the editor moves them there first and does not undo yet.
    pub selections: Option<&'a Selections>,
}

/// The result of undo or redo.
#[derive(Clone, Debug)]
pub struct Reverted {
    /// In the order in which they were applied.
    pub patches: Vec<Arc<Patch>>,
    pub selections: Option<Selections>,
}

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
    pub fn move_offset(&self, offset: usize, side: Side) -> usize {
        todo!()
    }
}

/// A document at one version. A clone is cheap.
#[derive(Clone)]
pub struct Snapshot {}

/// A place as a line and an offset in this line, both from 0. The offset is in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub line: usize,
    pub column: usize,
}

impl Snapshot {
    pub fn version(&self) -> Version {
        todo!()
    }

    /// The length in bytes.
    #[expect(clippy::len_without_is_empty, reason = "nobody asks")]
    pub fn len(&self) -> usize {
        todo!()
    }

    /// The number of `\n` plus one. An empty text has one line.
    pub fn line_count(&self) -> usize {
        todo!()
    }

    /// The range of a line without its line break.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        todo!()
    }

    pub fn point(&self, offset: usize) -> Point {
        todo!()
    }

    /// Borrows if the text is in one piece.
    pub fn text(&self, range: Range<usize>) -> Cow<'_, str> {
        todo!()
    }

    /// The text of a range in pieces, without a copy.
    pub fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        todo!();
        #[expect(unreachable_code, reason = "gives the type a name")]
        std::iter::empty()
    }

    /// The piece of text that starts at `offset`. It is empty only at the end. This is what a parser reads.
    pub fn chunk_at(&self, offset: usize) -> &str {
        todo!()
    }

    /// The nearest correct offset at or before `offset`: not after the end, and not inside a character.
    pub fn clip(&self, offset: usize) -> usize {
        todo!()
    }

    /// The offset in UTF-16 units. Only for programs and systems that count this way.
    pub fn utf16_offset(&self, offset: usize) -> usize {
        todo!()
    }

    /// The reverse of [`Snapshot::utf16_offset`]. Clips a wrong offset.
    pub fn offset_of_utf16(&self, utf16_offset: usize) -> usize {
        todo!()
    }

    /// The next place for a caret: after one grapheme cluster, for example a whole emoji.
    /// A line break is always a cluster of its own, also after a `\r`.
    pub fn next_caret(&self, offset: usize) -> usize {
        todo!()
    }

    pub fn previous_caret(&self, offset: usize) -> usize {
        todo!()
    }

    /// Where Next Word goes. The rules are in `docs/specs/editor.md`, "Words".
    pub fn next_word(&self, offset: usize) -> usize {
        todo!()
    }

    pub fn previous_word(&self, offset: usize) -> usize {
        todo!()
    }

    /// The run of characters of one kind that has the character after `offset`: a word, other visible characters,
    /// or whitespace. At the end of a line, the run before it. Never goes over a line break.
    pub fn run_at(&self, offset: usize) -> Range<usize> {
        todo!()
    }

    /// Edits that make `text` from this snapshot and leave equal lines alone, so that carets stay in place.
    /// Can take long for a large text: call it from a background thread.
    pub fn edits_to(&self, text: &str) -> Vec<Edit> {
        todo!()
    }
}

/// One caret with its selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Where the selection started. Equal to `caret` if nothing is selected.
    pub tail: usize,
    pub caret: usize,
}

/// All carets of one view. There is always at least one. They are sorted and do not overlap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selections {}

impl Selections {
    /// Sorts the list and joins selections that overlap and carets that meet. `primary` is an index in `list`.
    pub fn new(list: Vec<Selection>, primary: usize) -> Self {
        todo!()
    }

    pub fn all(&self) -> &[Selection] {
        todo!()
    }

    /// The caret that the view keeps on the screen.
    pub fn primary(&self) -> &Selection {
        todo!()
    }

    /// Moves the carets through a change that another view made. Text that appears at a caret or at the edge of
    /// a selection stays outside it, and a caret stays before it. If the selected text is replaced, only a caret
    /// at the start of the new text stays.
    pub fn move_through(&mut self, patch: &Patch) {
        todo!()
    }
}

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
    pub fn new(version: Version, ranges: Vec<(Range<usize>, T)>) -> Self {
        todo!()
    }

    /// Moves all ranges to the current version. Text that appears at the edge of a range stays outside it.
    /// `false`: the list is too old, drop it.
    #[must_use]
    pub fn advance(&mut self, document: &Document) -> bool {
        todo!()
    }

    pub fn version(&self) -> Version {
        self.version
    }

    /// Sorted by the start.
    pub fn ranges(&self) -> &[(Range<usize>, T)] {
        &self.ranges
    }
}
