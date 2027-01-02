//! One open file: the document, its syntax, the columns of its lines and its problems. All views of the file share
//! it.

use std::{
    cmp::Reverse,
    collections::HashSet,
    ops::{Range, RangeInclusive},
    sync::Arc,
};

use gpui_kit::{AppContext as _, Context, EntityId, EventEmitter, Task};
use verstack_language::{At, Diagnostic, Edited, Severity};
use verstack_syntax::{Highlight, Language, Parser, Syntax};
use verstack_text::{Document, Edit, Patch, Reverted, Selections, Side, Snapshot, StepId, Version};

use crate::{
    columns::Columns,
    commands::Code,
    minimap::{self, Runs},
    problems::{Problems, counted},
};

/// A change of more lines is measured in the background, so that a paste or an undo does not stop the window.
const MEASURE_NOW: usize = 64;
/// New text of at most this many bytes on one line takes the colour of the highlight next to it until the parse
/// ends, so that text typed in a string or a comment does not blink.
const FILL: usize = 256;

pub struct Buffer {
    document: Document,
    language: Option<Language>,
    columns: Columns,
    /// The cells of the widest line that is known.
    widest: u32,
    /// `None` while a parse runs. At most one parse runs at a time.
    parser: Option<Parser>,
    syntax: Option<Syntax>,
    _parse: Task<()>,
    /// A parse took longer than 5 s, and the file has no colours until it opens again.
    parse_stopped: bool,
    /// The views refuse edits: the person may not write the file.
    read_only: bool,
    /// The undo steps that reloaded the file. The person must agree before one of them is undone.
    reloads: HashSet<StepId>,
    /// The view that composes with an input method, and its marked text in the current text. One view composes at
    /// a time.
    marked: Option<(EntityId, Range<usize>)>,
    /// One set for each service that has problems in the file, in the current text.
    problems: Vec<Problems>,
    /// Grows with each new set, so that a view knows when to compute its marks again.
    problems_set: u64,
    minimap: minimap::Store,
}

/// Each transaction emits one [`Edited`]: an edit, an undo, a redo or a reload. A transaction that changes nothing
/// emits nothing.
impl EventEmitter<Edited> for Buffer {}

/// What [`Buffer::change`] does.
pub(crate) enum Change<'a> {
    /// `before` and `after` are the selections of the view around the edits. Undo and redo give them back.
    Edit {
        edits: Vec<Edit>,
        step: StepId,
        before: &'a Selections,
        after: &'a Selections,
    },
    Undo,
    Redo,
}

impl Buffer {
    /// Starts the first parse and the measurement of all lines in the background.
    pub fn new(document: Document, language: Option<Language>, cx: &mut Context<Self>) -> Self {
        let snapshot = document.snapshot();
        let all = 0..snapshot.len();
        let mut buffer = Self {
            document,
            language,
            columns: Columns::default(),
            widest: 0,
            parser: language.map(Parser::new),
            syntax: None,
            _parse: Task::ready(()),
            parse_stopped: false,
            read_only: false,
            reloads: HashSet::new(),
            marked: None,
            problems: Vec::new(),
            problems_set: 0,
            minimap: minimap::Store::default(),
        };
        measure(snapshot, vec![all], cx);
        buffer.parse(cx);
        buffer
    }

    pub fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn is_modified(&self) -> bool {
        self.document.is_modified()
    }

    /// Call it when the file on disk has the text of `snapshot`.
    pub fn mark_saved(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        self.document.mark_saved(snapshot);
        cx.notify();
    }

    /// Puts the text of the file on disk in place of the text of `version`: `edits` make one from the other. It is
    /// one undo step, and the views ask before they undo it. If the document has no undo history and no unsaved
    /// changes, it is no undo step. Gives `false` and changes nothing if the document is no longer at `version`. The
    /// new text is saved.
    pub fn reload(&mut self, version: Version, edits: Vec<Edit>, cx: &mut Context<Self>) -> bool {
        // After undo down to the start, unsaved text can be in a document without undo history.
        let history = self.document.next_undo().is_some() || self.document.is_modified();
        let step = StepId::new();
        let before = self.document.snapshot();
        let Some(patch) = self.document.apply_at(version, edits, step, None) else {
            return false;
        };
        if history {
            self.reloads.insert(step);
        } else {
            self.document.forget_history();
        }
        self.document.mark_saved(&self.document.snapshot());
        self.changed(before, &[patch], true, cx);
        cx.notify();
        true
    }

    /// The step of the reload that the next undo would revert.
    pub(crate) fn reload_to_undo(&self) -> Option<StepId> {
        let step = self.document.next_undo()?.step;
        self.reloads.contains(&step).then_some(step)
    }

    /// The marked text of an input method composition, while one runs.
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.as_ref().map(|(_, marked)| marked.clone())
    }

    /// Ends the composition where it is: its text stays as typed text. A save and each command call it first.
    pub fn commit_composition(&mut self, cx: &mut Context<Self>) {
        self.set_marked(None, cx);
    }

    /// The marked text, if `view` composes.
    pub(crate) fn marked_by(&self, view: EntityId) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .filter(|(composer, _)| *composer == view)
            .map(|(_, marked)| marked.clone())
    }

    pub(crate) fn set_marked(
        &mut self,
        marked: Option<(EntityId, Range<usize>)>,
        cx: &mut Context<Self>,
    ) {
        if self.marked != marked {
            self.marked = marked;
            cx.notify();
        }
    }

    /// While it is `true`, all views refuse edits. A reload still applies.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.read_only != read_only {
            self.read_only = read_only;
            cx.notify();
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Puts the problems of `service` in place of its old ones. Their ranges are in the text of `version`. Empty
    /// items say that the file has no problems. If the document cannot move them from `version`, the file has no
    /// set of `service` until the next one.
    pub fn set_diagnostics(
        &mut self,
        service: &str,
        version: Version,
        items: Arc<[Diagnostic]>,
        cx: &mut Context<Self>,
    ) {
        self.problems.retain(|set| &*set.service != service);
        let patches = (version <= self.document.version())
            .then(|| self.document.patches_since(version))
            .flatten();
        if let Some(patches) = patches {
            let patches = patches.iter().map(|patch| patch.as_ref());
            self.problems
                .push(Problems::new(service.into(), items, patches));
        }
        self.problems_set += 1;
        cx.notify();
    }

    /// Takes away the set of `service`: the service has no answer for the file any more.
    pub fn clear_diagnostics(&mut self, service: &str, cx: &mut Context<Self>) {
        let count = self.problems.len();
        self.problems.retain(|set| &*set.service != service);
        if self.problems.len() != count {
            self.problems_set += 1;
            cx.notify();
        }
    }

    /// `service` gave a set for the file, maybe an empty one.
    pub fn has_diagnostics(&self, service: &str) -> bool {
        self.problems.iter().any(|set| &*set.service == service)
    }

    /// The counted problems of a kind in all sets.
    pub fn problem_count(&self, severity: Severity) -> usize {
        self.problems.iter().map(|set| set.count(severity)).sum()
    }

    /// The counted problems of `service`, or of all services, in the order of the text, with their ranges in the
    /// current text.
    pub fn listed_problems(&self, service: Option<&str>) -> Vec<(Range<usize>, Diagnostic)> {
        let mut found: Vec<_> = self
            .problems
            .iter()
            .filter(|set| service.is_none_or(|service| &*set.service == service))
            .flat_map(|set| set.touching(0..usize::MAX))
            .filter(|(_, item)| counted(item))
            .map(|(range, item)| (range, item.clone()))
            .collect();
        found.sort_by_key(|(range, _)| range.start);
        found
    }

    /// The counted problems at the character at `offset`, the highest kind first, with their ranges in the current
    /// text. A problem of zero width is at the character after it, as its wave.
    pub fn problems_at(&self, offset: usize) -> Vec<(Range<usize>, Diagnostic)> {
        let mut found: Vec<_> = self
            .problems
            .iter()
            .flat_map(|set| set.touching(offset..offset))
            .filter(|(range, item)| {
                counted(item)
                    && (range.contains(&offset) || range.is_empty() && range.start == offset)
            })
            .map(|(range, item)| (range, item.clone()))
            .collect();
        found.sort_by_key(|(range, item)| (Reverse(item.severity), range.start));
        found
    }

    /// The offset in the current text of a place that a problem names. A line after the end of the text gives the
    /// end of the text.
    pub fn offset_of(&self, at: &At) -> usize {
        let patches = match at {
            At::Open { version, .. } => self.document.patches_since(*version),
            At::Disk { .. } => None,
        };
        offset_in(&self.document.snapshot(), patches.as_deref(), at)
    }

    /// The counted problems that start in `starts`, in the order of the text.
    pub(crate) fn problems_starting(&self, starts: RangeInclusive<usize>) -> Vec<Diagnostic> {
        let mut found: Vec<_> = self
            .problems
            .iter()
            .flat_map(|set| set.touching(*starts.start()..*starts.end()))
            .filter(|(range, item)| counted(item) && starts.contains(&range.start))
            .collect();
        found.sort_by_key(|(range, _)| range.start);
        found.into_iter().map(|(_, item)| item.clone()).collect()
    }

    pub(crate) fn problems(&self) -> &[Problems] {
        &self.problems
    }

    /// Grows with each new or cleared set.
    pub fn problems_set(&self) -> u64 {
        self.problems_set
    }

    /// Whether a parse took longer than 5 s. Then the file has no colours and no tree until it opens again:
    /// section 6 of `docs/specs/languages-3.md`.
    pub fn parse_stopped(&self) -> bool {
        self.parse_stopped
    }

    /// The newest syntax. It can be for an older version.
    pub(crate) fn syntax(&self) -> Option<&Syntax> {
        self.syntax.as_ref()
    }

    /// What the commands know about the code of the current text.
    pub(crate) fn code(&self) -> Code<'_> {
        Code::new(
            self.language,
            self.syntax.as_ref(),
            &self.document.snapshot(),
        )
    }

    /// The highlights in `range` of the current text, sorted. Until a parse ends, the highlights of the last syntax
    /// move through the changes since its version.
    pub(crate) fn highlights(&self, range: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
        let Some(syntax) = &self.syntax else {
            return Vec::new();
        };
        let Some(patches) = self.document.patches_since(syntax.version()) else {
            return Vec::new();
        };
        moved_highlights(syntax, &patches, &self.document.snapshot(), range)
    }

    pub(crate) fn columns(&self) -> &Columns {
        &self.columns
    }

    /// The minimap of `view` shows `lines`: the runs of all views, the newest text first. If no runs of the current
    /// text and syntax cover `lines`, a job in the background makes them, and the views get a notification.
    pub(crate) fn minimap_runs(
        &mut self,
        view: EntityId,
        lines: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Arc<Runs>> {
        let key = (
            self.document.version(),
            self.syntax.as_ref().map(Syntax::version),
        );
        let line_count = self.document.snapshot().line_count();
        if self.minimap.want(view, lines, key, line_count) {
            self.next_runs(cx);
        }
        self.minimap.newest()
    }

    /// A view closed.
    pub(crate) fn drop_minimap(&mut self, view: EntityId) {
        self.minimap.drop_view(view);
    }

    fn runs_source(&self) -> minimap::Source {
        let syntax = self.syntax.clone();
        let patches =
            (syntax.as_ref()).and_then(|syntax| self.document.patches_since(syntax.version()));
        minimap::Source {
            snapshot: self.document.snapshot(),
            syntax,
            patches,
        }
    }

    fn next_runs(&mut self, cx: &mut Context<Self>) {
        let source = self.runs_source();
        let Some(lines) = (self.minimap).next(source.key(), source.snapshot.line_count()) else {
            return;
        };
        let job = cx.spawn(async move |this, cx| {
            let runs = cx.background_spawn(async move { source.runs(lines) }).await;
            this.update(cx, |this, cx| {
                this.minimap.done(runs);
                cx.notify();
                this.next_runs(cx);
            })
            .ok();
        });
        self.minimap.start(job);
    }

    pub(crate) fn widest(&self) -> u32 {
        self.widest
    }

    /// The only way to change the text. Notifies all views: each takes the patches since the version that it knows
    /// from [`Document::patches_since`]. Returns the patches, and after undo and redo the selections that the step
    /// stored.
    pub(crate) fn change(&mut self, change: Change, cx: &mut Context<Self>) -> Option<Reverted> {
        let previous = self.document.snapshot();
        let reverted = match change {
            Change::Edit {
                edits,
                step,
                before,
                after,
            } => {
                let patch = self.document.apply(edits, step, Some(before));
                self.document.set_selections_after(after);
                Reverted {
                    patches: vec![patch],
                    selections: None,
                }
            }
            Change::Undo => self.document.undo()?,
            Change::Redo => self.document.redo()?,
        };
        self.changed(previous, &reverted.patches, false, cx);
        Some(reverted)
    }

    /// `before` is the text before all `patches`.
    fn changed(
        &mut self,
        before: Snapshot,
        patches: &[Arc<Patch>],
        reload: bool,
        cx: &mut Context<Self>,
    ) {
        let patches: Vec<_> = patches
            .iter()
            .filter(|patch| !patch.hunks.is_empty())
            .collect();
        if patches.is_empty() {
            return;
        }
        // `Document` makes one patch for each transaction, also for undo and redo. For more, the texts between them
        // would be necessary.
        debug_assert_eq!(patches.len(), 1, "one transaction gives one patch");
        if let [patch] = patches.as_slice() {
            cx.emit(Edited {
                before,
                patch: Arc::clone(patch),
                after: self.document.snapshot(),
                reload,
            });
        }
        // The marked text moves with the text, like a selection: text inserted at its edges stays outside.
        if let Some((composer, marked)) = self.marked.take() {
            let moved = patches.iter().fold(marked, |range, patch| {
                patch.move_offset(range.start, Side::After)
                    ..patch.move_offset(range.end, Side::Before)
            });
            self.marked = (moved.start < moved.end).then_some((composer, moved));
        }
        for set in &mut self.problems {
            set.move_through(patches.iter().map(|patch| patch.as_ref()));
        }
        let snapshot = self.document.snapshot();
        for (i, patch) in patches.iter().enumerate() {
            let last = i + 1 == patches.len();
            self.columns.update(patch, last.then_some(&snapshot));
        }
        // Only the changed lines are measured again, so the widest line can be wider than any line now. The new
        // text of an earlier patch moves through the later ones to the current text.
        let changed: Vec<Range<usize>> = patches
            .iter()
            .enumerate()
            .flat_map(|(i, patch)| {
                let later = &patches[i + 1..];
                patch.hunks.iter().map(move |hunk| {
                    later.iter().fold(hunk.new.clone(), |range, patch| {
                        patch.move_offset(range.start, Side::Before)
                            ..patch.move_offset(range.end, Side::After)
                    })
                })
            })
            .collect();
        // Many hunks: even the lookup of their lines is left to the background.
        let now = changed.len() <= MEASURE_NOW
            && changed
                .iter()
                .map(|range| lines(&snapshot, range).len())
                .sum::<usize>()
                <= MEASURE_NOW;
        if now {
            let widest = changed
                .iter()
                .flat_map(|range| lines(&snapshot, range))
                .map(|line| self.columns.line_width(&snapshot, line));
            self.widest = self.widest.max(widest.max().unwrap_or(0));
        } else {
            measure(snapshot, changed, cx);
        }
        self.parse(cx);
        cx.notify();
    }

    /// Starts a parse if none runs and the syntax is older than the document. When it ends, starts the next one.
    fn parse(&mut self, cx: &mut Context<Self>) {
        let version = self.document.version();
        if self
            .syntax
            .as_ref()
            .is_some_and(|syntax| syntax.version() == version)
        {
            return;
        }
        let Some(mut parser) = self.parser.take() else {
            return;
        };
        let snapshot = self.document.snapshot();
        let patches = self
            .syntax
            .as_ref()
            .and_then(|syntax| self.document.patches_since(syntax.version()))
            .unwrap_or_default();
        self._parse = cx.spawn(async move |this, cx| {
            let (parser, syntax) = cx
                .background_spawn(async move {
                    let syntax = parser.parse(&snapshot, &patches);
                    (parser, syntax)
                })
                .await;
            this.update(cx, |this, cx| {
                cx.notify();
                let Some(syntax) = syntax else {
                    this.syntax = None;
                    this.parse_stopped = true;
                    return;
                };
                this.parser = Some(parser);
                this.syntax = Some(syntax);
                this.parse(cx);
            })
            .ok();
        });
    }
}

/// The highlights of an old `syntax` in `range` of `snapshot`. `patches` made `snapshot` from the text of
/// `syntax`. Only the parts of `range` that the patches did not change read old highlights, so the cost does not
/// depend on the size of a change.
pub(crate) fn moved_highlights(
    syntax: &Syntax,
    patches: &[Arc<Patch>],
    snapshot: &Snapshot,
    range: Range<usize>,
) -> Vec<(Range<usize>, Highlight)> {
    moved(|old| syntax.highlights(old), patches, snapshot, range)
}

/// As [`moved_highlights`], with the old highlights from `highlights`.
pub(crate) fn moved(
    highlights: impl Fn(Range<usize>) -> Vec<(Range<usize>, Highlight)>,
    patches: &[Arc<Patch>],
    snapshot: &Snapshot,
    range: Range<usize>,
) -> Vec<(Range<usize>, Highlight)> {
    let mut spans = Vec::new();
    let mut position = range.start;
    for (part, old) in unchanged(range.clone(), patches) {
        let first = spans.len();
        let to_now = |offset: usize| offset - old + part.start;
        spans.extend(
            highlights(old..old + part.len())
                .into_iter()
                .map(|(span, kind)| (to_now(span.start)..to_now(span.end), kind)),
        );
        fill(&mut spans, first, position..part.start, snapshot);
        position = part.end;
    }
    let first = spans.len();
    fill(&mut spans, first, position..range.end, snapshot);
    spans
}

/// The parts of `range` that `patches` did not change, in order: each as its range now and its start in the text
/// before the first patch. Together they are never longer than `range`.
pub(crate) fn unchanged(range: Range<usize>, patches: &[Arc<Patch>]) -> Vec<(Range<usize>, usize)> {
    let mut parts = vec![(range.clone(), range.start)];
    for patch in patches.iter().rev() {
        let mut older = Vec::with_capacity(parts.len());
        for (now, at) in parts {
            // `at..end` is the part in the text after `patch`. Its pieces between the new texts of hunks go back.
            let end = at + now.len();
            let mut start = at;
            let mut i = patch.hunks.partition_point(|hunk| hunk.new.end <= at);
            loop {
                let hunk = patch.hunks.get(i).filter(|hunk| hunk.new.start < end);
                let stop = hunk.map_or(end, |hunk| hunk.new.start.max(start));
                if start < stop {
                    let from = now.start + (start - at);
                    older.push((from..from + (stop - start), back(patch, start)));
                }
                let Some(hunk) = hunk else {
                    break;
                };
                start = hunk.new.end.max(start);
                i += 1;
            }
        }
        parts = older;
    }
    parts
}

/// The offset before `patch` of an offset after it that is not inside new text. At the end of new text, the end of
/// the text that it replaced.
fn back(patch: &Patch, offset: usize) -> usize {
    match patch.hunks.partition_point(|hunk| hunk.new.end <= offset) {
        0 => offset,
        i => {
            let hunk = &patch.hunks[i - 1];
            hunk.old.end + (offset - hunk.new.end)
        }
    }
}

/// Gives the new text in `gap` the colour of the highlight that touches it on the left, or else on the right.
/// `spans[..first]` are before the gap, the others after it.
fn fill(
    spans: &mut [(Range<usize>, Highlight)],
    first: usize,
    gap: Range<usize>,
    snapshot: &Snapshot,
) {
    if gap.start >= gap.end || gap.len() > FILL || snapshot.text(gap.clone()).contains('\n') {
        return;
    }
    match first.checked_sub(1).map(|i| &mut spans[i].0) {
        Some(left) if left.end == gap.start => left.end = gap.end,
        _ => {
            if let Some((right, _)) = spans.get_mut(first)
                && right.start == gap.end
            {
                right.start = gap.start;
            }
        }
    }
}

/// The lines that have a part of `range`.
fn lines(snapshot: &Snapshot, range: &Range<usize>) -> Range<usize> {
    snapshot.point(range.start).line..snapshot.point(range.end).line + 1
}

/// Measures the lines of `ranges` of `snapshot` in the background, then widens [`Buffer::widest`]. Each measurement
/// adds to the others, so a new one does not stop an old one.
fn measure(snapshot: Snapshot, ranges: Vec<Range<usize>>, cx: &mut Context<Buffer>) {
    cx.spawn(async move |this, cx| {
        let widest = cx
            .background_spawn(async move {
                let columns = Columns::default();
                ranges
                    .iter()
                    .flat_map(|range| lines(&snapshot, range))
                    .map(|line| columns.line_width(&snapshot, line))
                    .max()
                    .unwrap_or(0)
            })
            .await;
        this.update(cx, |this, cx| {
            this.widest = this.widest.max(widest);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

/// The offset of `at` in `snapshot`, also off the UI thread. `patches`: the patches after the version of an
/// `At::Open`; without them the offset is only clipped. A line after the end of the text gives the end of the text.
pub fn offset_in(snapshot: &Snapshot, patches: Option<&[Arc<Patch>]>, at: &At) -> usize {
    match at {
        At::Open { range, .. } => match patches {
            Some(patches) => patches.iter().fold(range.start, |offset, patch| {
                patch.move_offset(offset, Side::After)
            }),
            None => snapshot.clip(range.start.min(snapshot.len())),
        },
        At::Disk { range } if range.start.line >= snapshot.line_count() => snapshot.len(),
        At::Disk { range } => {
            let line = snapshot.line_range(range.start.line);
            snapshot.clip((line.start + range.start.column).min(line.end))
        }
    }
}
