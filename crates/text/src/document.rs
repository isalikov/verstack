use std::{
    collections::VecDeque,
    mem,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use ropey::Rope;

use crate::{
    Edit, Hunk, Patch, Selections, Snapshot,
    change::{Change, Replace},
    reader::{self, Reader},
};

/// Undo always keeps the newest step. It drops the oldest steps while all steps hold more than `MAX_BYTES`, or
/// while it has more than `MIN_STEPS` steps and also more than `MAX_STEPS` steps or more than `MORE_BYTES`.
const MIN_STEPS: usize = 100;
const MAX_STEPS: usize = 1_000;
const MORE_BYTES: usize = 16 << 20;
const MAX_BYTES: usize = 256 << 20;
/// The log for [`Document::patches_since`] keeps the newest patch, and older ones while they are not more than
/// this many and do not have more hunks together.
const MAX_PATCHES: usize = 1_000;
const MAX_HUNKS: usize = 100_000;
/// A transaction with `MANY_EDITS` edits or more, and with one edit or more for each `EDIT_BYTES` bytes of text,
/// builds a new rope in one pass. Fewer edits go into the rope one by one. At one edit for each 512 bytes of a
/// text of 7.6 MB, both ways take about 3 ms.
const MANY_EDITS: usize = 32;
const EDIT_BYTES: usize = 512;

/// The number of a state of one document. It grows with each change, also with undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(u64);

/// A text with its versions and its undo history. Many views can show it.
pub struct Document {
    rope: Rope,
    version: Version,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    undo_bytes: usize,
    /// The step of the last transaction while it is on top of `undo` and can take more transactions.
    open: Option<StepId>,
    /// The step of the last call of `apply`, also if it changed nothing. Only this step can store its selections.
    last: Option<StepId>,
    /// The state of the text when `undo` is empty.
    base_state: u64,
    next_state: u64,
    /// The state of the text on disk. `None` if it is not known.
    saved: Option<u64>,
    log: VecDeque<Logged>,
    log_hunks: usize,
    /// The version before the first patch in `log`, and the state at it.
    log_start: Version,
    log_start_state: u64,
}

/// One step of undo.
struct Step {
    id: StepId,
    /// The text after the step. Two steps never have the same state, and a step gets a new state when it takes
    /// one more transaction.
    state: u64,
    change: Change,
    before: Option<Selections>,
    after: Option<Selections>,
}

impl Step {
    fn bytes(&self) -> usize {
        let selections =
            |s: &Option<Selections>| s.as_ref().map_or(0, |s| mem::size_of_val(s.all()));
        self.change.bytes()
            + selections(&self.before)
            + selections(&self.after)
            + mem::size_of::<Step>()
    }
}

struct Logged {
    patch: Arc<Patch>,
    /// The state after the patch.
    state: u64,
}

impl Document {
    pub fn new(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
            version: Version(0),
            undo: VecDeque::new(),
            redo: Vec::new(),
            undo_bytes: 0,
            open: None,
            last: None,
            base_state: 0,
            next_state: 1,
            saved: Some(0),
            log: VecDeque::new(),
            log_hunks: 0,
            log_start: Version(0),
            log_start_state: 0,
        }
    }

    pub fn version(&self) -> Version {
        self.version
    }

    /// Costs the same for each size of the text.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            rope: self.rope.clone(),
            version: self.version,
        }
    }

    /// Applies the edits as one transaction and clears redo.
    ///
    /// All ranges are positions in the current version. They can be in any order and can touch, but not overlap.
    /// Insertions at one offset keep the order of the list. If the edits change no range, nothing happens and the
    /// patch is empty.
    ///
    /// Transactions with the same `step`, one after another, undo together. A transaction that changes nothing
    /// is not between them.
    /// If a step changes nothing in the end, for example a cancelled composition of an input method, it leaves
    /// no step of undo. It still clears redo.
    ///
    /// `before` is what the view had selected; undo gives it back. Only the first transaction of a step keeps it.
    pub fn apply(
        &mut self,
        edits: Vec<Edit>,
        step: StepId,
        before: Option<&Selections>,
    ) -> Arc<Patch> {
        let replaces = self.replaces(edits);
        self.last = Some(step);
        if replaces.is_empty() {
            return Arc::new(Patch {
                before: self.version,
                after: self.version,
                hunks: Vec::new(),
            });
        }
        let patch = self.edit(
            replaces
                .iter()
                .map(|r| (r.start, r.deleted.len(), r.inserted.as_str())),
        );
        let change = Change::new(replaces);
        self.redo.clear();
        let state = self.new_state();
        match self.undo.back_mut() {
            Some(top) if self.open == Some(step) && top.id == step => {
                self.undo_bytes -= top.bytes();
                top.change = top.change.then(&change);
                top.state = state;
                // The view sets them again after this transaction.
                top.after = None;
                self.undo_bytes += top.bytes();
            }
            _ => {
                let new = Step {
                    id: step,
                    state,
                    change,
                    before: before.cloned(),
                    after: None,
                };
                self.undo_bytes += new.bytes();
                self.undo.push_back(new);
            }
        }
        self.open = Some(step);
        if let Some(top) = self.undo.back()
            && top.change.is_identity(&self.rope)
        {
            self.undo_bytes -= top.bytes();
            self.undo.pop_back();
            self.open = None;
        }
        self.trim_undo();
        self.log(patch.clone());
        patch
    }

    /// The same as [`Document::apply`] if the document still has `version`. Else it does nothing and gives
    /// `None`. Use it for edits that were made from an older snapshot, for example in the background.
    pub fn apply_at(
        &mut self,
        version: Version,
        edits: Vec<Edit>,
        step: StepId,
        before: Option<&Selections>,
    ) -> Option<Arc<Patch>> {
        (version == self.version).then(|| self.apply(edits, step, before))
    }

    /// Stores what the view selected after the last transaction. Redo gives it back.
    /// Call it directly after [`Document::apply`].
    pub fn set_selections_after(&mut self, after: &Selections) {
        if let Some(top) = self.undo.back_mut()
            && self.open == Some(top.id)
            && self.last == self.open
        {
            self.undo_bytes -= top.bytes();
            top.after = Some(after.clone());
            self.undo_bytes += top.bytes();
        }
    }

    /// What [`Document::undo`] would revert.
    pub fn next_undo(&self) -> Option<NextUndo<'_>> {
        self.undo.back().map(|step| NextUndo {
            step: step.id,
            selections: step.after.as_ref(),
        })
    }

    /// Reverts the last step. The document keeps at least 100 steps if they hold not more than 256 MB, and always
    /// the newest step.
    pub fn undo(&mut self) -> Option<Reverted> {
        let step = self.undo.pop_back()?;
        self.undo_bytes -= step.bytes();
        self.open = None;
        let patch = self.edit(step.change.backward());
        let selections = step.before.clone();
        self.redo.push(step);
        self.log(patch.clone());
        Some(Reverted {
            patches: vec![patch],
            selections,
        })
    }

    /// Applies the last reverted step again.
    pub fn redo(&mut self) -> Option<Reverted> {
        let step = self.redo.pop()?;
        self.open = None;
        let patch = self.edit(step.change.forward());
        let selections = step.after.clone();
        self.undo_bytes += step.bytes();
        self.undo.push_back(step);
        self.log(patch.clone());
        Some(Reverted {
            patches: vec![patch],
            selections,
        })
    }

    /// The changes from `version` to the current one, the oldest first. With them, the receiver moves an old result.
    /// `None`: the version is too old, and the receiver must drop its result.
    pub fn patches_since(&self, version: Version) -> Option<Vec<Arc<Patch>>> {
        assert!(
            version <= self.version,
            "{version:?} is newer than the document, {:?}",
            self.version
        );
        let skip = version.0.checked_sub(self.log_start.0)?;
        Some(
            self.log
                .iter()
                .skip(skip as usize)
                .map(|logged| logged.patch.clone())
                .collect(),
        )
    }

    /// Forgets undo and redo: the current text becomes the oldest state. A reload of a file that has no history
    /// must leave no undo step, so the caller applies it and then calls this.
    pub fn forget_history(&mut self) {
        self.base_state = self.state();
        self.undo.clear();
        self.redo.clear();
        self.undo_bytes = 0;
        self.open = None;
    }

    /// Call it when the file on disk has the text of `snapshot`. The document can be newer.
    pub fn mark_saved(&mut self, snapshot: &Snapshot) {
        self.saved = self.state_at(snapshot.version);
    }

    /// Whether the text can differ from the saved one. It is never `false` when the text differs. Undo back to
    /// the saved text makes it `false`.
    ///
    /// It compares places in the history, not texts, so it can be `true` when the text is equal. For example: a
    /// composition joins a typing step after a save, and the person cancels it.
    pub fn is_modified(&self) -> bool {
        self.saved != Some(self.state())
    }

    /// Checks the edits, sorts them and joins the ones that touch. Leaves out edits that change no range.
    fn replaces(&self, mut edits: Vec<Edit>) -> Vec<Replace> {
        let len = self.rope.len();
        for edit in &edits {
            let range = &edit.range;
            assert!(
                range.start <= range.end && range.end <= len,
                "edit {range:?} is not in a text of {len} bytes"
            );
        }
        // The sort is stable, so insertions at one offset keep their order, and they go before a range that starts
        // there.
        edits.sort_by_key(|edit| (edit.range.start, edit.range.end));
        let mut reader = Reader::new(&self.rope);
        let mut replaces: Vec<Replace> = Vec::with_capacity(edits.len());
        for Edit { range, text } in edits {
            assert!(
                reader.is_char_boundary(range.start) && reader.is_char_boundary(range.end),
                "edit {range:?} cuts a character"
            );
            if range.is_empty() && text.is_empty() {
                continue;
            }
            if let Some(last) = replaces.last_mut() {
                let end = last.start + last.deleted.len();
                assert!(
                    end <= range.start,
                    "edits {:?} and {range:?} overlap",
                    last.start..end
                );
                if end == range.start {
                    reader.read(range, |piece| last.deleted.push_str(piece));
                    last.inserted.push_str(&text);
                    continue;
                }
            }
            let mut deleted = String::with_capacity(range.len());
            let start = range.start;
            reader.read(range, |piece| deleted.push_str(piece));
            replaces.push(Replace {
                start,
                deleted,
                inserted: text,
            });
        }
        replaces
    }

    /// Changes the text and makes the next version. Each edit is (start, length of the old text, new text), sorted,
    /// with positions in the text before all of them.
    fn edit<'a>(
        &mut self,
        edits: impl Iterator<Item = (usize, usize, &'a str)> + Clone,
    ) -> Arc<Patch> {
        let mut hunks = Vec::new();
        let (mut added, mut removed) = (0, 0);
        for (start, len, text) in edits.clone() {
            let at = start + added - removed;
            hunks.push(Hunk {
                old: start..start + len,
                new: at..at + text.len(),
            });
            added += text.len();
            removed += len;
        }
        if hunks.len() >= MANY_EDITS && hunks.len() * EDIT_BYTES >= self.rope.len() {
            self.rope = reader::rebuild(&self.rope, edits);
        } else {
            for (hunk, (_, len, text)) in hunks.iter().zip(edits) {
                let at = hunk.new.start;
                if len > 0 {
                    self.rope.remove(at..at + len);
                }
                if !text.is_empty() {
                    self.rope.insert(at, text);
                }
            }
        }
        let before = self.version;
        self.version = Version(before.0 + 1);
        Arc::new(Patch {
            before,
            after: self.version,
            hunks,
        })
    }

    fn new_state(&mut self) -> u64 {
        self.next_state += 1;
        self.next_state - 1
    }

    /// The state of the current text.
    fn state(&self) -> u64 {
        self.undo.back().map_or(self.base_state, |step| step.state)
    }

    fn state_at(&self, version: Version) -> Option<u64> {
        if version == self.version {
            return Some(self.state());
        }
        match version.0.checked_sub(self.log_start.0)? {
            0 => Some(self.log_start_state),
            n => self.log.get(n as usize - 1).map(|logged| logged.state),
        }
    }

    fn trim_undo(&mut self) {
        while self.undo.len() > 1
            && (self.undo_bytes > MAX_BYTES
                || (self.undo.len() > MIN_STEPS
                    && (self.undo.len() > MAX_STEPS || self.undo_bytes > MORE_BYTES)))
        {
            let oldest = self.undo.pop_front().expect("more than one step");
            self.undo_bytes -= oldest.bytes();
            self.base_state = oldest.state;
        }
    }

    fn log(&mut self, patch: Arc<Patch>) {
        self.log_hunks += patch.hunks.len();
        self.log.push_back(Logged {
            patch,
            state: self.state(),
        });
        while self.log.len() > 1 && (self.log.len() > MAX_PATCHES || self.log_hunks > MAX_HUNKS) {
            let oldest = self.log.pop_front().expect("more than one");
            self.log_hunks -= oldest.patch.hunks.len();
            self.log_start = oldest.patch.after;
            self.log_start_state = oldest.state;
        }
    }
}

/// One step of undo. Use the same value for changes that the user sees as one action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StepId(u64);

impl StepId {
    /// A value that no other step of this process has, in any document.
    #[expect(clippy::new_without_default, reason = "each value is different")]
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        StepId(NEXT.fetch_add(1, Ordering::Relaxed))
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
