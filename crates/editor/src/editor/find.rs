//! Find and Replace in one view, and the occurrences of ⌃G: section 1 of `docs/specs/editing.md`. The bar is in `app`:
//! it calls the functions here and draws [`FindState`]. The searches run on a background thread. A result applies only
//! if it is for the latest request, and each change of the text makes a new request.

use std::{
    collections::VecDeque,
    mem,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui_kit::{App, AppContext as _, Context, EventEmitter, Task};
use verstack_text::{
    Anchors, Edit, Matches, Query, Replacement, Search, SearchError, Selection, Selections, Side,
    Snapshot, Version,
};

use super::{Editor, caret, range, same_ends};
use crate::{
    commands::{EditKind, Shifts, Transaction},
    motion::primary_index,
};

/// A list keeps at most this many matches (decision 7).
const LIMIT: usize = 100_000;
/// Replace All of more matches changes nothing.
const REPLACE_LIMIT: usize = 1_000_000;
/// A selection of more bytes does not go into the find field.
const SEED_LIMIT: usize = 1_000;
/// ⌘⌃G selects at most this many occurrences: the carets of one view.
const OCCURRENCES: usize = 1_000;
/// The matches after the last kept one that a view asks for in one range of text. A range is a part of the text that
/// a frame shapes, and as much text again after it. Thus on a usual screen the limit stops only a pattern with
/// matches of one character or less.
const BEYOND_LIMIT: usize = 10_000;
/// The bytes at the start of each row of the minimap that it asks the matches for. They are more than its columns in
/// most text, so that a mark at the edge shows that the row has more matches.
const MINIMAP_BYTES: usize = 400;

/// What goes into the find field when the bar opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seed {
    /// The text of the primary selection.
    Text(String),
    /// The primary selection has a line break: the field keeps its text, and In Selection turns on.
    InSelection,
    /// No selection, or one of more than 1,000 bytes: the field keeps its text.
    Keep,
}

/// What the find bar shows. The bar reads it again each time the view changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindState {
    /// `3/12`, `12 results`, `0 results`, `Bad pattern`, `12 replaced`; empty for an empty field.
    pub counter: String,
    /// The find field has the colour of an error: no match, or a bad pattern.
    pub error: bool,
    /// Why the pattern is wrong, in the words of the regex library.
    pub pattern_error: Option<String>,
    /// Why the replace text is wrong. Replace then does nothing.
    pub replace_error: Option<String>,
    pub read_only: bool,
}

/// ⎋ in the text while the bar is open: the owner closes the bar.
pub struct CloseFind;

/// A message for the person, for example after ⌘⌃G.
pub struct Notice(pub String);

impl EventEmitter<CloseFind> for Editor {}
impl EventEmitter<Notice> for Editor {}

/// The search of the find bar of a view.
pub(super) struct Session {
    query: Query,
    /// `None` for an empty find field.
    search: Option<Result<Search, SearchError>>,
    replace: String,
    /// In Selection.
    scope: Option<Range<usize>>,
    origin: usize,
    /// The text that `scope`, `origin` and the latest request belong to.
    version: Version,
    found: Option<Found>,
    /// `found` is the result of the latest request.
    current: bool,
    /// The search of the latest request has not started: the view starts it when it draws or acts.
    stale: bool,
    /// Select the first match from the origin when the result of the latest request comes.
    select: bool,
    /// The latest request. A result of an older one is dropped.
    request: u64,
    search_job: Option<Job>,
    /// The press that waits for work in the background.
    running: Option<(Press, Job)>,
    presses: VecDeque<Press>,
    beyond: Option<Beyond>,
    beyond_job: Option<(Vec<Range<usize>>, Job)>,
    /// The count of the last Replace All, until the search text or the text of the file changes.
    replaced: Option<usize>,
}

struct Found {
    matches: Anchors<()>,
    /// The scope has more matches than the list keeps.
    more: bool,
}

/// Matches after the last kept one, around the text that the view shows.
struct Beyond {
    request: u64,
    /// The searched ranges, sorted.
    ranges: Vec<Range<usize>>,
    /// Sorted, without repeats.
    matches: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Next,
    Previous,
    Replace,
    ReplaceAll,
}

/// Work on a background thread for one result. Dropping it stops the work.
pub(super) struct Job {
    stop: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The occurrences that ⌃G added, while the selections stay as ⌃G left them.
pub(super) struct Chain {
    query: Query,
    /// The selection that started the chain, then each one that ⌃G added.
    added: Vec<Range<usize>>,
    after: Selections,
}

/// The matches for the minimap: [`Editor::find_lists`].
pub(crate) struct FindLists<'a> {
    pub kept: &'a [(Range<usize>, ())],
    /// The matches after the last kept one that the background found for the shown text.
    pub beyond: &'a [Range<usize>],
    /// The primary selection, if it is exactly a match.
    pub current: Option<Range<usize>>,
}

/// What a frame draws for Find in its visible lines.
pub(crate) struct Marks {
    pub matches: Vec<Range<usize>>,
    /// The primary selection, if it is exactly a match.
    pub current: Option<Range<usize>>,
    pub scope: Option<Range<usize>>,
}

/// A match that the list of a result does not have.
enum Ask {
    /// The first match after an offset, else the first one of the scope.
    Next(usize),
    /// The last match before an offset, else the last one of the scope.
    Previous(usize),
}

impl Session {
    fn new(
        query: Query,
        replace: String,
        origin: usize,
        scope: Option<Range<usize>>,
        version: Version,
    ) -> Self {
        Self {
            search: compile(&query),
            query,
            replace,
            scope,
            origin,
            version,
            found: None,
            current: false,
            stale: true,
            select: false,
            request: 0,
            search_job: None,
            running: None,
            presses: VecDeque::new(),
            beyond: None,
            beyond_job: None,
            replaced: None,
        }
    }

    /// A new request. The work for older ones stops, and a waiting press waits again.
    fn renew(&mut self) {
        self.request += 1;
        self.search_job = None;
        self.beyond = None;
        self.beyond_job = None;
        if let Some((press, _)) = self.running.take() {
            self.presses.push_front(press);
        }
        self.current = false;
        self.stale = true;
    }

    /// The scope in `snapshot`: the In Selection range or the whole text.
    fn scope_in(&self, snapshot: &Snapshot) -> Range<usize> {
        let scope = self.scope.clone().unwrap_or(0..snapshot.len());
        let clip = |offset: usize| snapshot.clip(offset.min(snapshot.len()));
        clip(scope.start)..clip(scope.end)
    }

    fn ranges(&self) -> &[(Range<usize>, ())] {
        self.found
            .as_ref()
            .map_or(&[], |found| found.matches.ranges())
    }

    /// Whether `selected` is a match of the result: in the list or after it.
    fn is_match(&self, selected: &Range<usize>) -> bool {
        exact(self.ranges(), selected).is_some()
            || self.beyond.as_ref().is_some_and(|beyond| {
                beyond.request == self.request
                    && (beyond.matches)
                        .binary_search_by(|found| {
                            (found.start, found.end).cmp(&(selected.start, selected.end))
                        })
                        .is_ok()
            })
    }
}

/// `None` for an empty text.
fn compile(query: &Query) -> Option<Result<Search, SearchError>> {
    (!query.text.is_empty()).then(|| Search::new(query))
}

/// The ranges of a sorted list of matches that touch `part`. An empty match at either edge of the part counts.
fn in_part<'a, T>(
    list: &'a [T],
    range: fn(&T) -> &Range<usize>,
    part: &Range<usize>,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let first = list.partition_point(|item| range(item).end < part.start);
    let end = part.end;
    list[first..]
        .iter()
        .map(range)
        .take_while(move |found| found.start <= end)
        .cloned()
}

/// Whether one of `ranges`, sorted ranges that do not overlap, contains `part`.
fn covers(ranges: &[Range<usize>], part: &Range<usize>) -> bool {
    let i = ranges.partition_point(|range| range.end < part.end);
    ranges
        .get(i)
        .is_some_and(|range| range.start <= part.start && part.end <= range.end)
}

/// The index of `selected` in the sorted list, if it is exactly a match.
fn exact(ranges: &[(Range<usize>, ())], selected: &Range<usize>) -> Option<usize> {
    ranges
        .binary_search_by(|(range, _)| {
            (range.start, range.end).cmp(&(selected.start, selected.end))
        })
        .ok()
}

/// The last match of the scope. An empty match at the end of the scope is after all others.
fn last_match(
    search: &Search,
    text: &str,
    scope: Range<usize>,
    stop: &AtomicBool,
) -> Option<Range<usize>> {
    search
        .find_from(text, scope.clone(), scope.end, stop)
        .or_else(|| search.find_previous(text, scope.clone(), scope.end, stop))
}

/// Starts `work` on a background thread. `done` gets its result on the UI thread, unless the work stopped.
fn job<R: Send + 'static>(
    cx: &mut Context<Editor>,
    work: impl FnOnce(&AtomicBool) -> Option<R> + Send + 'static,
    done: impl FnOnce(&mut Editor, R, &mut Context<Editor>) + 'static,
) -> Job {
    let stop = Arc::new(AtomicBool::new(false));
    let task = cx.spawn({
        let stop = stop.clone();
        async move |this, cx| {
            let result = cx.background_spawn(async move { work(&stop) }).await;
            if let Some(result) = result {
                this.update(cx, |this, cx| done(this, result, cx)).ok();
            }
        }
    });
    Job { stop, _task: task }
}

/// The selections after `edits`, as [`Selections::move_through`] moves them in other views.
fn follow_edits(selections: &Selections, edits: &[Edit]) -> Selections {
    let shifts = Shifts::new(edits);
    let list = selections
        .all()
        .iter()
        .map(|selection| {
            if selection.tail == selection.caret {
                return caret(shifts.offset(selection.caret, Side::Before));
            }
            let selected = range(selection);
            let start = shifts.offset(selected.start, Side::After);
            let end = shifts.offset(selected.end, Side::Before);
            if start >= end {
                caret(end)
            } else if selection.caret < selection.tail {
                Selection {
                    tail: end,
                    caret: start,
                    goal: None,
                }
            } else {
                Selection {
                    tail: start,
                    caret: end,
                    goal: None,
                }
            }
        })
        .collect();
    Selections::new(list, primary_index(selections))
}

/// The word at an offset, also when the offset is right after the word.
fn word_at(snapshot: &Snapshot, offset: usize) -> Option<Range<usize>> {
    let is_word = |range: &Range<usize>| {
        snapshot
            .text(range.clone())
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    };
    let run = snapshot.run_at(offset);
    if is_word(&run) {
        return Some(run);
    }
    let line_start = snapshot.line_range(snapshot.point(offset).line).start;
    (offset > line_start)
        .then(|| snapshot.run_at(snapshot.previous_caret(offset)))
        .filter(is_word)
}

/// The new text for one match. The search reads only the match and one character on each side, for `^`, `$` and the
/// word checks, so that one Replace does not copy the whole text.
fn replacement_text(
    snapshot: &Snapshot,
    replacement: &Replacement,
    selected: Range<usize>,
) -> String {
    let len = snapshot.len();
    let start = snapshot.clip(selected.start.saturating_sub(4));
    let end = snapshot.clip((selected.end + 4).min(len));
    let around = snapshot.text(start..end);
    replacement.text(&around, selected.start - start..selected.end - start)
}

impl Editor {
    /// What goes into the find field when the bar opens (section 1.3).
    pub fn find_seed(&mut self, cx: &mut Context<Self>) -> Seed {
        self.sync(cx);
        let selected = range(self.selections.primary());
        let snapshot = self.snapshot(cx);
        if selected.is_empty() {
            Seed::Keep
        } else if snapshot.point(selected.start).line != snapshot.point(selected.end).line {
            Seed::InSelection
        } else if selected.len() > SEED_LIMIT {
            Seed::Keep
        } else {
            Seed::Text(snapshot.text(selected).into_owned())
        }
    }

    /// Opens the session of the find bar, or starts it again. The origin is the start of the primary selection. With
    /// `in_selection`, the scope is the primary selection if it has a line break, else the scope that the session has.
    pub fn open_find(
        &mut self,
        query: Query,
        in_selection: bool,
        replace: String,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let selected = range(self.selections.primary());
        let snapshot = self.snapshot(cx);
        let lines = snapshot.point(selected.start).line != snapshot.point(selected.end).line;
        let old = self.find.as_ref().and_then(|session| session.scope.clone());
        let scope = in_selection.then(|| old.filter(|_| !lines).unwrap_or(selected.clone()));
        self.find = Some(Session::new(
            query,
            replace,
            selected.start,
            scope,
            self.version,
        ));
        self.request_search(true, cx);
    }

    /// A new text or new toggles of the find field.
    pub fn set_find_query(&mut self, query: Query, cx: &mut Context<Self>) {
        self.sync(cx);
        let Some(session) = &mut self.find else {
            return;
        };
        if session.query == query {
            return;
        }
        session.search = compile(&query);
        session.query = query;
        session.replaced = None;
        self.request_search(true, cx);
    }

    /// In Selection: the scope is the primary selection of now.
    pub fn set_in_selection(&mut self, on: bool, cx: &mut Context<Self>) {
        self.sync(cx);
        let selected = range(self.selections.primary());
        let Some(session) = &mut self.find else {
            return;
        };
        session.scope = on.then_some(selected);
        self.request_search(true, cx);
    }

    /// The text of the replace field.
    pub fn set_replacement(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(session) = &mut self.find {
            session.replace = text;
            cx.notify();
        }
    }

    /// Ends the session: the highlights and the scope go, and the selection stays.
    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find = None;
        cx.notify();
    }

    pub fn is_find_open(&self) -> bool {
        self.find.is_some()
    }

    /// Next (⏎ and ↓ in the field, ⌘G). With the bar closed, `query` is the last search of the window: it selects
    /// without highlights.
    pub fn find_next(&mut self, query: Option<Query>, cx: &mut Context<Self>) {
        self.find_step(true, query, cx);
    }

    pub fn find_previous(&mut self, query: Option<Query>, cx: &mut Context<Self>) {
        self.find_step(false, query, cx);
    }

    /// Replace: the primary selection, if it is a match, then the next match; else only the next match.
    pub fn replace(&mut self, cx: &mut Context<Self>) {
        self.press(Press::Replace, cx);
    }

    /// Replace All: all matches of the scope, from one search of one version, as one undo step.
    pub fn replace_all(&mut self, cx: &mut Context<Self>) {
        self.press(Press::ReplaceAll, cx);
    }

    pub fn find_state(&self, cx: &App) -> FindState {
        let read_only = self.buffer.read(cx).is_read_only();
        let Some(session) = &self.find else {
            return FindState {
                read_only,
                ..FindState::default()
            };
        };
        let primary = range(self.selections.primary());
        let mut state = FindState {
            read_only,
            ..FindState::default()
        };
        match &session.search {
            None => {}
            Some(Err(error)) => {
                state.counter = "Bad pattern".into();
                state.error = true;
                state.pattern_error = Some(error.to_string());
            }
            Some(Ok(search)) => {
                state.replace_error = search
                    .replacement(&session.replace)
                    .err()
                    .map(|error| error.to_string());
                if let Some(count) = session.replaced {
                    state.counter = format!("{count} replaced");
                } else if let Some(found) = &session.found {
                    let ranges = found.matches.ranges();
                    let plus = if found.more { "+" } else { "" };
                    state.counter = match exact(ranges, &primary) {
                        _ if ranges.is_empty() => {
                            state.error = true;
                            "0 results".into()
                        }
                        Some(i) => format!("{}/{}{plus}", i + 1, ranges.len()),
                        None if ranges.len() == 1 => "1 result".into(),
                        None => format!("{}{plus} results", ranges.len()),
                    };
                }
            }
        }
        state
    }

    /// The matches, the current match and the scope to draw in `shown`, the sorted ranges of text that the frame
    /// shapes. Also the parts of `shown` after the last kept match that the view must ask the background for.
    pub(crate) fn find_marks(&self, shown: &[Range<usize>]) -> Option<(Marks, Vec<Range<usize>>)> {
        let primary = range(self.selections.primary());
        let session = self.find.as_ref()?;
        let ranges = session.ranges();
        let more = session.found.as_ref().is_some_and(|found| found.more);
        let last_end = ranges.last().map(|(last, _)| last.end);
        let beyond = session
            .beyond
            .as_ref()
            .filter(|beyond| beyond.request == session.request);
        let mut matches = Vec::new();
        let mut ask = Vec::new();
        for part in shown {
            // An empty match at either edge of the part counts.
            matches.extend(in_part(ranges, |(range, _)| range, part));
            let Some(last_end) = last_end.filter(|&end| more && session.current && end < part.end)
            else {
                continue;
            };
            let after = last_end.max(part.start)..part.end;
            match beyond {
                Some(beyond) if covers(&beyond.ranges, &after) => matches.extend(
                    in_part(&beyond.matches, |range| range, part)
                        .filter(|range| range.start >= last_end),
                ),
                _ => ask.push(after),
            }
        }
        let current = Some(primary).filter(|primary| session.is_match(primary));
        let marks = Marks {
            matches,
            current,
            scope: session.scope.clone(),
        };
        Some((marks, ask))
    }

    /// The matches for the rows of the minimap, without copies: two sorted lists, the kept matches and the matches
    /// after them, and the current match. Also the parts of `lines`, the ranges of the rows, that the view must ask
    /// the background for. A row asks only for its first bytes: the minimap shows the first columns, and a mark at
    /// the edge stands for the rest.
    pub(crate) fn find_lists(
        &self,
        lines: impl Iterator<Item = Range<usize>>,
    ) -> Option<(FindLists<'_>, Vec<Range<usize>>)> {
        let primary = range(self.selections.primary());
        let session = self.find.as_ref()?;
        let kept = session.ranges();
        let beyond = (session.beyond.as_ref())
            .filter(|beyond| beyond.request == session.request)
            .filter(|_| session.current);
        let last_end = kept.last().map_or(0, |(last, _)| last.end);
        let more = session.found.as_ref().is_some_and(|found| found.more) && session.current;
        let mut ask: Vec<Range<usize>> = Vec::new();
        for line in lines.filter(|_| more) {
            let part = last_end.max(line.start)..line.end.min(line.start + MINIMAP_BYTES);
            if part.start >= part.end || beyond.is_some_and(|beyond| covers(&beyond.ranges, &part))
            {
                continue;
            }
            match ask.last_mut() {
                // Short lines next to each other make one part.
                Some(last) if part.start <= last.end + 1 => last.end = part.end,
                _ => ask.push(part),
            }
        }
        let lists = FindLists {
            kept,
            beyond: beyond.map_or(&[], |beyond| {
                let first = (beyond.matches).partition_point(|found| found.start < last_end);
                &beyond.matches[first..]
            }),
            current: Some(primary).filter(|primary| session.is_match(primary)),
        };
        Some((lists, ask))
    }

    /// After a frame: starts a search that waited for the view to show, and asks for the matches after the last kept
    /// one that the frame needs.
    pub(crate) fn find_frame(
        &mut self,
        ask: Vec<Range<usize>>,
        snapshot: &Snapshot,
        cx: &mut Context<Self>,
    ) {
        self.search_now(cx);
        if !ask.is_empty() {
            self.ask_beyond(ask, snapshot, cx);
        }
    }

    /// Moves the session through the changes since the text it knows. Its old matches move with their text until the
    /// result of the new request comes.
    pub(super) fn follow_find(&mut self, cx: &App) {
        let document = self.buffer.read(cx).document();
        let Some(session) = &mut self.find else {
            return;
        };
        if session.version == document.version() {
            return;
        }
        match document.patches_since(session.version) {
            Some(patches) => {
                for patch in &patches {
                    session.origin = patch.move_offset(session.origin, Side::Before);
                    if let Some(scope) = &mut session.scope {
                        *scope = patch.move_offset(scope.start, Side::Before)
                            ..patch.move_offset(scope.end, Side::After);
                    }
                }
            }
            None => {
                let snapshot = document.snapshot();
                let clip = |offset: usize| snapshot.clip(offset.min(snapshot.len()));
                session.origin = clip(session.origin);
                session.scope = session
                    .scope
                    .take()
                    .map(|scope| clip(scope.start)..clip(scope.end));
            }
        }
        if let Some(found) = &mut session.found
            && !found.matches.advance(document)
        {
            session.found = None;
        }
        session.version = document.version();
        session.replaced = None;
        session.renew();
        session.select = false;
    }

    /// ⎋ in the text: with one selection and the bar open, it asks to close the bar and keeps the selection.
    pub(super) fn escape_find(&mut self, cx: &mut Context<Self>) -> bool {
        if self.find.is_some() && self.selections.all().len() == 1 {
            cx.emit(CloseFind);
            return true;
        }
        false
    }

    /// A click moves the origin.
    pub(super) fn click_find(&mut self) {
        let start = range(self.selections.primary()).start;
        if let Some(session) = &mut self.find {
            session.origin = start;
        }
    }

    /// A new request; its result selects the first match from the origin if `select`.
    fn request_search(&mut self, select: bool, cx: &mut Context<Self>) {
        let Some(session) = &mut self.find else {
            return;
        };
        session.renew();
        session.select = select;
        self.search_now(cx);
        cx.notify();
    }

    /// Starts the search of the latest request if it has not started.
    fn search_now(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.snapshot(cx);
        let Some(session) = &mut self.find else {
            return;
        };
        if !mem::take(&mut session.stale) {
            return;
        }
        let Some(Ok(search)) = &session.search else {
            // Nothing to search: no matches, and the presses do nothing.
            session.found = None;
            session.current = true;
            session.presses.clear();
            return;
        };
        let search = search.clone();
        let scope = session.scope_in(&snapshot);
        let origin = snapshot.clip(session.origin.min(snapshot.len()));
        let (request, version) = (session.request, snapshot.version());
        session.search_job = Some(job(
            cx,
            move |stop| {
                let text = snapshot.text(0..snapshot.len());
                let matches = search.find_all(&text, scope.clone(), LIMIT, stop)?;
                let past = matches.more
                    && matches
                        .ranges
                        .last()
                        .is_some_and(|last| last.start < origin);
                let first = past
                    .then(|| search.find_from(&text, scope, origin, stop))
                    .flatten();
                Some((matches, first))
            },
            move |this, (matches, first), cx| this.found(request, version, matches, first, cx),
        ));
    }

    fn found(
        &mut self,
        request: u64,
        version: Version,
        matches: Matches,
        first: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let Some(session) = &mut self.find else {
            return;
        };
        if session.request != request || self.version != version {
            return;
        }
        session.search_job = None;
        let ranges = matches
            .ranges
            .into_iter()
            .map(|range| (range, ()))
            .collect();
        session.found = Some(Found {
            matches: Anchors::new(version, ranges),
            more: matches.more,
        });
        session.current = true;
        if mem::take(&mut session.select) {
            let ranges = session.ranges();
            let at = ranges.partition_point(|(range, _)| range.start < session.origin);
            let target = ranges
                .get(at)
                .map(|(range, _)| range.clone())
                .or(first)
                .or_else(|| ranges.first().map(|(range, _)| range.clone()));
            if let Some(target) = target {
                self.show_match(target, cx);
            }
        }
        self.drain(cx);
        cx.notify();
    }

    /// Selects one match, caret at its end; the next frame scrolls it to the middle if it is not visible.
    fn show_match(&mut self, target: Range<usize>, cx: &mut Context<Self>) {
        let selection = Selection {
            tail: target.start,
            caret: target.end,
            goal: None,
        };
        self.select(Selections::new(vec![selection], 0), cx);
        self.center = true;
    }

    fn find_step(&mut self, next: bool, query: Option<Query>, cx: &mut Context<Self>) {
        self.sync(cx);
        self.commit_composition(cx);
        if self.find.is_some() {
            let press = if next { Press::Next } else { Press::Previous };
            self.press(press, cx);
        } else if let Some(Ok(search)) = query.as_ref().and_then(compile) {
            self.step_closed(next, search, cx);
        }
    }

    fn press(&mut self, press: Press, cx: &mut Context<Self>) {
        self.sync(cx);
        let Some(session) = &mut self.find else {
            return;
        };
        session.presses.push_back(press);
        self.drain(cx);
    }

    /// Runs the presses in their order, each on a result for the current text.
    fn drain(&mut self, cx: &mut Context<Self>) {
        loop {
            let Some(session) = &mut self.find else {
                return;
            };
            if session.running.is_some() {
                return;
            }
            if !session.current {
                self.search_now(cx);
                return;
            }
            let Some(press) = session.presses.pop_front() else {
                return;
            };
            match press {
                Press::Next | Press::Previous => self.step(press == Press::Next, cx),
                Press::Replace => self.replace_one(cx),
                Press::ReplaceAll => self.replace_every(cx),
            }
        }
    }

    /// Next or Previous on the current result, or on the background past its list.
    fn step(&mut self, next: bool, cx: &mut Context<Self>) {
        let snapshot = self.snapshot(cx);
        let primary = range(self.selections.primary());
        let Some(session) = &mut self.find else {
            return;
        };
        let Some(Ok(search)) = &session.search else {
            return;
        };
        let more = session.found.as_ref().is_some_and(|found| found.more);
        let ranges = session.ranges();
        let (Some((first, _)), Some((last, _))) = (ranges.first(), ranges.last()) else {
            return;
        };
        let exact = exact(ranges, &primary);
        let target = if next {
            let at =
                exact.map_or_else(
                    || {
                        let at = ranges.partition_point(|(range, _)| range.start < primary.end);
                        // An empty match at the caret itself does not count.
                        at + usize::from(ranges.get(at).is_some_and(|(range, _)| {
                            range.is_empty() && range.start == primary.end
                        }))
                    },
                    |i| i + 1,
                );
            match ranges.get(at) {
                Some((range, _)) => Ok(range.clone()),
                None if more => Err(Ask::Next(exact.map_or(primary.end, |i| ranges[i].0.end))),
                None => Ok(first.clone()),
            }
        } else {
            let at = exact.unwrap_or_else(|| {
                ranges.partition_point(|(range, _)| range.start < primary.start)
            });
            if more && exact.is_none() && primary.start > last.start {
                Err(Ask::Previous(primary.start))
            } else if at > 0 {
                Ok(ranges[at - 1].0.clone())
            } else if more {
                Err(Ask::Previous(snapshot.len()))
            } else {
                Ok(last.clone())
            }
        };
        let ask = match target {
            Ok(target) => {
                session.origin = target.start;
                self.show_match(target, cx);
                return;
            }
            Err(ask) => ask,
        };
        let (search, scope, first) = (search.clone(), session.scope_in(&snapshot), first.clone());
        let (request, version) = (session.request, snapshot.version());
        let press = if next { Press::Next } else { Press::Previous };
        let work = job(
            cx,
            move |stop| {
                let text = snapshot.text(0..snapshot.len());
                Some(match ask {
                    Ask::Next(offset) => {
                        search.find_next(&text, scope, offset, stop).or(Some(first))
                    }
                    Ask::Previous(offset) if offset < scope.end => search
                        .find_previous(&text, scope.clone(), offset, stop)
                        .or_else(|| last_match(&search, &text, scope, stop)),
                    Ask::Previous(_) => last_match(&search, &text, scope, stop),
                })
            },
            move |this, target, cx| this.stepped(request, version, target, cx),
        );
        session.running = Some((press, work));
    }

    fn stepped(
        &mut self,
        request: u64,
        version: Version,
        target: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let Some(session) = &mut self.find else {
            return;
        };
        if session.request != request || self.version != version {
            return;
        }
        session.running = None;
        if let Some(target) = target {
            session.origin = target.start;
            self.show_match(target, cx);
        }
        self.drain(cx);
    }

    /// Next and Previous with the bar closed: the last search of the window, without highlights.
    fn step_closed(&mut self, next: bool, search: Search, cx: &mut Context<Self>) {
        let snapshot = self.snapshot(cx);
        let primary = range(self.selections.primary());
        let (version, selections) = (self.version, self.selections.clone());
        self.pick = Some(job(
            cx,
            move |stop| {
                let text = snapshot.text(0..snapshot.len());
                let scope = 0..text.len();
                Some(if next {
                    search
                        .find_next(&text, scope.clone(), primary.end, stop)
                        .or_else(|| search.find_from(&text, scope, 0, stop))
                } else {
                    search
                        .find_previous(&text, scope.clone(), primary.start, stop)
                        .or_else(|| last_match(&search, &text, scope, stop))
                })
            },
            move |this, target, cx| {
                this.sync(cx);
                if this.version == version
                    && same_ends(&this.selections, &selections)
                    && let Some(target) = target
                {
                    this.show_match(target, cx);
                }
            },
        ));
    }

    fn replace_one(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.snapshot(cx);
        let primary = range(self.selections.primary());
        let Some(session) = &self.find else {
            return;
        };
        let Some(Ok(search)) = &session.search else {
            return;
        };
        if !session.is_match(&primary) {
            self.step(true, cx);
            return;
        }
        let Ok(replacement) = search.replacement(&session.replace) else {
            return;
        };
        let text = replacement_text(&snapshot, &replacement, primary.clone());
        let end = primary.start + text.len();
        let transaction = Transaction {
            edits: vec![Edit {
                range: primary,
                text,
            }],
            after: Selections::new(vec![caret(end)], 0),
        };
        if !self.transact(EditKind::Alone, transaction, cx) {
            return;
        }
        // The next search starts after the new text, so that a new text that also matches is not replaced again.
        if let Some(session) = &mut self.find {
            session.origin = end;
        }
        self.request_search(true, cx);
    }

    fn replace_every(&mut self, cx: &mut Context<Self>) {
        if self.buffer.read(cx).is_read_only() {
            return;
        }
        let snapshot = self.snapshot(cx);
        let Some(session) = &mut self.find else {
            return;
        };
        let Some(Ok(search)) = &session.search else {
            return;
        };
        let Ok(replacement) = search.replacement(&session.replace) else {
            return;
        };
        let (search, scope) = (search.clone(), session.scope_in(&snapshot));
        let (request, version) = (session.request, snapshot.version());
        let work = job(
            cx,
            move |stop| {
                let text = snapshot.text(0..snapshot.len());
                let matches = search.find_all(&text, scope, REPLACE_LIMIT, stop)?;
                Some((!matches.more).then(|| {
                    matches
                        .ranges
                        .into_iter()
                        .map(|range| Edit {
                            text: replacement.text(&text, range.clone()),
                            range,
                        })
                        .collect::<Vec<_>>()
                }))
            },
            move |this, edits, cx| this.replaced(request, version, edits, cx),
        );
        session.running = Some((Press::ReplaceAll, work));
    }

    fn replaced(
        &mut self,
        request: u64,
        version: Version,
        edits: Option<Vec<Edit>>,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let Some(session) = &mut self.find else {
            return;
        };
        if session.request != request || self.version != version {
            return;
        }
        session.running = None;
        match edits {
            None => cx.emit(Notice(
                "More than 1,000,000 matches. Replace them in parts.".into(),
            )),
            Some(edits) if !edits.is_empty() => {
                let count = edits.len();
                let after = follow_edits(&self.selections, &edits);
                // Replace All does not scroll.
                let autoscroll = self.autoscroll;
                if self.transact(EditKind::Alone, Transaction { edits, after }, cx) {
                    self.autoscroll = autoscroll;
                    if let Some(session) = &mut self.find {
                        session.replaced = Some(count);
                    }
                }
            }
            Some(_) => {}
        }
        self.drain(cx);
        cx.notify();
    }

    /// Asks the background for the matches after the last kept one in `parts`, sorted ranges of shown text, and in as
    /// much text again after each part. The search starts at each part, so that the limit keeps the matches on the
    /// screen.
    fn ask_beyond(
        &mut self,
        parts: Vec<Range<usize>>,
        snapshot: &Snapshot,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = &mut self.find else {
            return;
        };
        let Some(Ok(search)) = &session.search else {
            return;
        };
        if let Some((asked, _)) = &session.beyond_job
            && parts.iter().all(|part| covers(asked, part))
        {
            return;
        }
        let mut asked: Vec<Range<usize>> = Vec::new();
        for part in &parts {
            let wide = part.start..(part.end + part.len()).min(snapshot.len());
            match asked.last_mut() {
                Some(last) if wide.start <= last.end => last.end = last.end.max(wide.end),
                _ => asked.push(wide),
            }
        }
        let (search, scope) = (search.clone(), session.scope_in(snapshot));
        let (request, version, snapshot) = (session.request, snapshot.version(), snapshot.clone());
        let (ranges, kept) = (asked.clone(), asked.clone());
        let work = job(
            cx,
            move |stop| {
                let text = snapshot.text(0..snapshot.len());
                let mut matches: Vec<Range<usize>> = Vec::new();
                for range in &ranges {
                    let first = matches.len();
                    // A match of the range before can go into this range.
                    let mut next = match matches.last() {
                        Some(last) if last.end >= range.start => {
                            search.find_next(&text, last.end..scope.end, last.end, stop)
                        }
                        _ => search.find_from(&text, scope.clone(), range.start, stop),
                    };
                    while let Some(found) = next.filter(|found| found.start <= range.end) {
                        if matches.len() - first == BEYOND_LIMIT {
                            break;
                        }
                        // A search that starts at the end of a match finds the same next match as the whole
                        // search.
                        next = search.find_next(&text, found.end..scope.end, found.end, stop);
                        matches.push(found);
                    }
                }
                (!stop.load(Ordering::Relaxed)).then_some(matches)
            },
            move |this, matches, cx| {
                this.sync(cx);
                let Some(session) = &mut this.find else {
                    return;
                };
                if session.request == request && this.version == version {
                    session.beyond_job = None;
                    session.beyond = Some(Beyond {
                        request,
                        ranges: asked,
                        matches,
                    });
                    cx.notify();
                }
            },
        );
        session.beyond_job = Some((kept, work));
    }

    /// The search for ⌃G and ⌘⌃G: the one of the bar if it has a search text, else `query` in the whole text.
    fn occurrence_search(
        &self,
        query: &Query,
        snapshot: &Snapshot,
    ) -> Option<(Search, Range<usize>)> {
        match self
            .find
            .as_ref()
            .and_then(|session| Some((session, session.search.as_ref()?)))
        {
            Some((session, Ok(search))) => Some((search.clone(), session.scope_in(snapshot))),
            Some((_, Err(_))) => None,
            None => Some((Search::new(query).ok()?, 0..snapshot.len())),
        }
    }

    /// Whether the selections are as the last ⌃G left them.
    fn chained(&self) -> bool {
        self.chain
            .as_ref()
            .is_some_and(|chain| same_ends(&chain.after, &self.selections))
    }

    /// ⌃G: the word at the caret first, then the next occurrence after the one that ⌃G added last.
    pub(super) fn add_next_occurrence(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.snapshot(cx);
        let primary = range(self.selections.primary());
        if !self.chained() {
            let words = primary.is_empty();
            let start = if words {
                let Some(word) = word_at(&snapshot, primary.start) else {
                    return;
                };
                word
            } else {
                primary
            };
            let query = Query {
                text: snapshot.text(start.clone()).into_owned(),
                regex: false,
                match_case: true,
                words,
            };
            if words {
                let mut list = self.selections.all().to_vec();
                let index = primary_index(&self.selections);
                list[index] = Selection {
                    tail: start.start,
                    caret: start.end,
                    goal: None,
                };
                self.select(Selections::new(list, index), cx);
            }
            self.chain = Some(Chain {
                query,
                added: vec![start],
                after: self.selections.clone(),
            });
            if words {
                return;
            }
        }
        let Some(chain) = &self.chain else {
            return;
        };
        let from = chain.added.last().map_or(0, |last| last.end);
        let Some((search, scope)) = self.occurrence_search(&chain.query, &snapshot) else {
            return;
        };
        let (version, selections) = (self.version, self.selections.clone());
        self.pick = Some(job(
            cx,
            move |stop| {
                let text = snapshot.text(0..snapshot.len());
                Some(
                    search
                        .find_next(&text, scope.clone(), from, stop)
                        .or_else(|| search.find_from(&text, scope.clone(), scope.start, stop)),
                )
            },
            move |this, found, cx| this.occurrence_found(version, selections, found, cx),
        ));
    }

    fn occurrence_found(
        &mut self,
        version: Version,
        selections: Selections,
        found: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        if self.version != version || !same_ends(&self.selections, &selections) {
            return;
        }
        let Some(found) = found else {
            return;
        };
        let all = self.selections.all();
        // An occurrence that is already selected adds nothing.
        if all.len() >= OCCURRENCES
            || all.iter().any(|selection| {
                let selected = range(selection);
                selected.start < found.end && found.start < selected.end || selected == found
            })
        {
            return;
        }
        let mut list = all.to_vec();
        list.push(Selection {
            tail: found.start,
            caret: found.end,
            goal: None,
        });
        let primary = list.len() - 1;
        self.select(Selections::new(list, primary), cx);
        self.center = true;
        if let Some(chain) = &mut self.chain {
            chain.added.push(found);
            chain.after = self.selections.clone();
        }
    }

    /// ⌃⇧G: removes the selection that ⌃G added last; the one before it becomes primary.
    pub(super) fn unselect_occurrence(&mut self, cx: &mut Context<Self>) {
        if self.selections.all().len() < 2 || !self.chained() {
            return;
        }
        let Some(chain) = self.chain.as_mut().filter(|chain| chain.added.len() > 1) else {
            return;
        };
        let removed = chain.added.pop().expect("two selections");
        let previous = chain.added.last().expect("one selection").clone();
        let mut list = self.selections.all().to_vec();
        list.retain(|selection| range(selection) != removed);
        let primary = list
            .iter()
            .position(|selection| range(selection) == previous)
            .unwrap_or(list.len() - 1);
        self.select(Selections::new(list, primary), cx);
        self.center = true;
        if let Some(chain) = &mut self.chain {
            chain.after = self.selections.clone();
        }
    }

    /// ⌘⌃G: all occurrences at once. The primary selection stays where it was.
    pub(super) fn select_all_occurrences(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.snapshot(cx);
        let primary = range(self.selections.primary());
        let (query, keep) = match self.chain.as_ref().filter(|_| self.chained()) {
            Some(chain) => (chain.query.clone(), primary),
            None => {
                let words = primary.is_empty();
                let keep = if words {
                    let Some(word) = word_at(&snapshot, primary.start) else {
                        return;
                    };
                    word
                } else {
                    primary
                };
                let query = Query {
                    text: snapshot.text(keep.clone()).into_owned(),
                    regex: false,
                    match_case: true,
                    words,
                };
                (query, keep)
            }
        };
        let Some((search, scope)) = self.occurrence_search(&query, &snapshot) else {
            return;
        };
        let (version, selections) = (self.version, self.selections.clone());
        self.pick = Some(job(
            cx,
            move |stop| {
                let text = snapshot.text(0..snapshot.len());
                search.find_all(&text, scope, OCCURRENCES, stop)
            },
            move |this, matches, cx| {
                this.sync(cx);
                if this.version != version || !same_ends(&this.selections, &selections) {
                    return;
                }
                if matches.more {
                    cx.emit(Notice("More than 1,000 occurrences.".into()));
                    return;
                }
                let ranges = matches.ranges;
                if ranges.is_empty() {
                    return;
                }
                let primary = ranges
                    .iter()
                    .position(|range| *range == keep)
                    .or_else(|| ranges.iter().position(|range| range.end >= keep.end))
                    .unwrap_or(ranges.len() - 1);
                let list = ranges
                    .iter()
                    .map(|range| Selection {
                        tail: range.start,
                        caret: range.end,
                        goal: None,
                    })
                    .collect();
                this.select(Selections::new(list, primary), cx);
                this.chain = None;
            },
        ));
    }
}
