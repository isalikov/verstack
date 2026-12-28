//! The Find tool window (⌘3) and Find Usages (⌥F7): section 5 of `docs/specs/navigation.md`. The window runs the
//! search and waits for a server that loads. It keeps the results in the current text of their files: a result in an
//! open document moves with its edits.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, IconName, Sizable as _, Theme, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_language::{Answer, At, Edited, Place, State as ServerState, Unavailable};
use verstack_project::Change;
use verstack_text::{Patch, Point, Side, Snapshot};

use crate::documents::{Documents, OpenFile};
use crate::group_list::{self, INDENT};
use crate::history::offset;
use crate::icons;
use crate::navigate::{self, FileOf, Target, Text};
use crate::services::{Rust, Services};
use crate::tab::{OpenPlace, Tab};
use crate::workspace::{FocusEditor, Workspace};

gpui_kit::actions!(
    find_window,
    [
        SelectPrevious,
        SelectNext,
        Expand,
        Collapse,
        JumpToSource,
        Rerun
    ]
);

/// The key context of the list, for the keys in `keymap.rs`.
pub const KEY_CONTEXT: &str = "Find";

/// After this time without rows, the window shows and says that the search runs (5.2).
const SLOW: Duration = Duration::from_millis(300);
const CHANGED: &str = "The code changed. Rerun ⌘R.";
const LOADING: &str = "rust-analyzer is still loading: the list can be incomplete. Rerun ⌘R.";
const WAITING: &str = "Waiting for rust-analyzer…";

/// What the window asks of the workspace.
pub enum Event {
    /// Show the window. It gets the focus if `focus` still has it.
    Show { focus: Option<FocusHandle> },
    /// A search after ⌥F7 ended without rows: the tab shows the text as a hint.
    Note { tab: WeakEntity<Tab>, text: String },
    /// Close the document if no tab shows it: only the search opened it.
    Forget(Entity<OpenFile>),
}

/// The ranges of the results of one file, in its current text.
#[derive(Clone)]
enum Spans {
    /// Offsets in the text of an open document, at the version of `snapshot`.
    Open {
        buffer: EntityId,
        snapshot: Snapshot,
        ranges: Vec<Range<usize>>,
    },
    /// Lines and columns in the file. `text`: the last text of a document that closed. Without it, the rows keep the
    /// text that was read from disk.
    Disk {
        text: Option<Snapshot>,
        ranges: Vec<Range<Point>>,
    },
}

impl Spans {
    /// Moves the ranges through edits of the open document of `buffer`, from the text `before` to `after`. A range
    /// whose text an edit removed becomes empty at the place of the removal, and its flag in `removed` is set.
    fn edit(
        &mut self,
        buffer: EntityId,
        before: &Snapshot,
        patches: &[Arc<Patch>],
        after: &Snapshot,
        removed: &mut [bool],
    ) {
        if !self.is_open_in(buffer) {
            self.close();
            if let Spans::Disk { ranges, .. } = self {
                let ranges = (ranges.iter())
                    .map(|range| offset(before, range.start)..offset(before, range.end))
                    .collect();
                *self = Spans::Open {
                    buffer,
                    snapshot: before.clone(),
                    ranges,
                };
            }
        }
        let Spans::Open {
            snapshot, ranges, ..
        } = self
        else {
            return;
        };
        for (range, removed) in ranges.iter_mut().zip(removed) {
            for patch in patches {
                let start = patch.move_offset(range.start, Side::After);
                let end = patch.move_offset(range.end, Side::Before);
                if start >= end && range.start < range.end {
                    *removed = true;
                }
                *range = start.min(end)..end;
            }
        }
        *snapshot = after.clone();
    }

    fn is_open_in(&self, buffer: EntityId) -> bool {
        matches!(self, Spans::Open { buffer: open, .. } if *open == buffer)
    }

    /// The document closed: the ranges become lines and columns in its last text.
    fn close(&mut self) {
        if let Spans::Open {
            snapshot, ranges, ..
        } = self
        {
            let ranges = (ranges.iter())
                .map(|range| snapshot.point(range.start)..snapshot.point(range.end))
                .collect();
            *self = Spans::Disk {
                text: Some(snapshot.clone()),
                ranges,
            };
        }
    }

    /// The start of the first range in `snapshot`, the text of the open document of `buffer`.
    fn start(&mut self, buffer: EntityId, snapshot: &Snapshot) -> usize {
        if !self.is_open_in(buffer) {
            self.close();
        }
        match self {
            Spans::Open { ranges, .. } => snapshot.clip(ranges[0].start),
            Spans::Disk { ranges, .. } => offset(snapshot, ranges[0].start),
        }
    }

    /// Where range `ix` opens: a line and a column, which do not depend on a version of a document.
    fn at(&self, ix: usize) -> At {
        let range = match self {
            Spans::Open {
                snapshot, ranges, ..
            } => snapshot.point(ranges[ix].start)..snapshot.point(ranges[ix].end),
            Spans::Disk { ranges, .. } => ranges[ix].clone(),
        };
        At::Disk { range }
    }

    /// The line from 0 and the text of range `ix`, from the text of the ranges. `None`: only the rows know it.
    fn line(&self, ix: usize) -> Option<(usize, String, Range<usize>)> {
        match self {
            Spans::Open {
                snapshot, ranges, ..
            } => Some(navigate::line_at(snapshot, ranges[ix].clone())),
            Spans::Disk {
                text: Some(text),
                ranges,
            } => {
                let range = offset(text, ranges[ix].start)..offset(text, ranges[ix].end);
                Some(navigate::line_at(text, range))
            }
            Spans::Disk { text: None, .. } => None,
        }
    }
}

/// The results in one file.
struct Group {
    path: PathBuf,
    name: SharedString,
    folder: SharedString,
    expanded: bool,
    spans: Spans,
    /// An edit removed the text of the result: its row is struck through.
    removed: Vec<bool>,
    /// The number and the text of each row, as `navigate::rows` read them.
    rows: Vec<(SharedString, SharedString, Range<usize>)>,
    /// The digits of the longest line number, for the width of the column.
    digits: usize,
}

impl Group {
    fn len(&self) -> usize {
        self.removed.len()
    }

    /// The line number, the text and the range of the usage in it, for row `ix` in the current text. A removed
    /// result keeps its old text at its new line.
    fn row(&self, ix: usize) -> (SharedString, SharedString, Range<usize>) {
        let (_, old, name) = &self.rows[ix];
        match self.spans.line(ix) {
            Some((line, _, _)) if self.removed[ix] => {
                ((line + 1).to_string().into(), old.clone(), name.clone())
            }
            Some((line, text, name)) => ((line + 1).to_string().into(), text.into(), name),
            None => self.rows[ix].clone(),
        }
    }
}

/// One group for each file, in the order of the rows. Off the UI thread.
fn groups_of(targets: Vec<Target>, files: &HashMap<PathBuf, FileOf>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for target in targets {
        let Some(file) = files.get(&target.place.path) else {
            continue;
        };
        if groups
            .last()
            .is_none_or(|group| group.path != target.place.path)
        {
            let spans = match &file.text {
                Text::Open {
                    buffer, snapshot, ..
                } => Spans::Open {
                    buffer: *buffer,
                    snapshot: snapshot.clone(),
                    ranges: Vec::new(),
                },
                Text::Disk => Spans::Disk {
                    text: None,
                    ranges: Vec::new(),
                },
            };
            let name = target.place.path.file_name().unwrap_or_default();
            groups.push(Group {
                path: target.place.path.clone(),
                name: name.to_string_lossy().into_owned().into(),
                folder: file.folder.clone(),
                expanded: true,
                spans,
                removed: Vec::new(),
                rows: Vec::new(),
                digits: 0,
            });
        }
        let Some(group) = groups.last_mut() else {
            continue;
        };
        match (&mut group.spans, target.place.at) {
            (Spans::Open { ranges, .. }, At::Open { range, .. }) => ranges.push(range),
            (Spans::Disk { ranges, .. }, At::Disk { range }) => ranges.push(range),
            // A place in a document that closed since the answer: nothing tells where it is now.
            _ => continue,
        }
        group.removed.push(false);
        group.digits = group.digits.max(target.number.len());
        group.rows.push((target.number, target.text, target.name));
    }
    groups.retain(|group| group.len() > 0);
    groups
}

/// A visible line of the list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Group(usize),
    /// A group and a result in it.
    Usage(usize, usize),
}

/// What the list says besides its rows.
enum Status {
    /// `incomplete`: the server still loaded, and the list can miss results.
    Done { incomplete: bool },
    /// A rerun ended without new rows, for this reason. Without rows the window shows the text.
    Note(String),
}

/// What a search asks. Rerun asks again at its place, which moves with the edits.
#[derive(Clone)]
struct Search {
    name: String,
    path: PathBuf,
    at: Spans,
    /// The tab that asked, for a hint if the search ends without rows.
    tab: WeakEntity<Tab>,
}

/// A search that runs. Only rows replace the list: without them the list stays (5.2).
struct Running {
    search: Search,
    id: u64,
    rerun: bool,
    /// What had the focus at ⌥F7. The first show of the search gives the focus to the window if this still has it.
    /// An edit before that is the person at work, and the search does not take the focus.
    focus: Option<FocusHandle>,
    /// After [`SLOW`] the header says that the search runs.
    slow: bool,
    /// The server loads: the search runs again when it is ready.
    waiting: bool,
    /// The search ran again after an empty answer of a server that was ready, or that became ready.
    retried: bool,
    /// The code changed before the answer: the search asks again after [`SLOW`] without an edit.
    outdated: bool,
    /// The asked document, if the search opened it without a tab. It closes when the search ends.
    opened: Option<Entity<OpenFile>>,
    _task: Task<()>,
    _slow: Task<()>,
    _ready: Option<Subscription>,
    _again: Task<()>,
}

pub struct FindWindow {
    focus_handle: FocusHandle,
    documents: Entity<Documents>,
    workspace: WeakEntity<Workspace>,
    /// The search of the list.
    search: Option<Search>,
    status: Status,
    running: Option<Running>,
    /// The id of the last search that started.
    started: u64,
    groups: Vec<Group>,
    by_path: HashMap<PathBuf, usize>,
    lines: Vec<Line>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    /// An edit changed a file of the results.
    edited: bool,
    /// The generation of the documents at the last check for closed documents.
    generation: u64,
}

impl EventEmitter<Event> for FindWindow {}
impl EventEmitter<OpenPlace> for FindWindow {}

impl FindWindow {
    pub fn new(
        documents: Entity<Documents>,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            documents,
            workspace,
            search: None,
            status: Status::Done { incomplete: false },
            running: None,
            started: 0,
            groups: Vec::new(),
            by_path: HashMap::new(),
            lines: Vec::new(),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            edited: false,
            generation: 0,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    /// Next and Previous Occurrence are grey without results.
    pub fn has_results(&self) -> bool {
        !self.groups.is_empty()
    }

    /// ⌥F7: a new search for `name` at `offset` of the open `file`. A search that runs stops. `focus`: what has the
    /// focus now.
    pub fn find_usages(
        &mut self,
        tab: WeakEntity<Tab>,
        file: &Entity<OpenFile>,
        offset: usize,
        name: String,
        focus: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        let file = file.read(cx);
        let search = Search {
            name,
            path: file.real().to_path_buf(),
            at: Spans::Open {
                buffer: file.buffer().entity_id(),
                snapshot: file.buffer().read(cx).snapshot(),
                ranges: std::iter::once(offset..offset).collect(),
            },
            tab,
        };
        self.start(search, false, focus, cx);
    }

    /// ⌘R: the search of the list runs again at its place. The rows stay until the answer, and the focus stays.
    fn rerun(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = self.search.clone() {
            self.start(search, true, None, cx);
        }
    }

    fn start(
        &mut self,
        search: Search,
        rerun: bool,
        focus: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        // A document that the old search opened stays open for the new search at the same place.
        let opened = (self.running.as_mut())
            .filter(|running| running.search.path == search.path)
            .and_then(|running| running.opened.take());
        self.end_running(cx);
        self.started += 1;
        let id = self.started;
        let slow = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if let Some(running) = &mut this.running
                    && running.id == id
                {
                    running.slow = true;
                    let focus = running.focus.take();
                    cx.emit(Event::Show { focus });
                    cx.notify();
                }
            })
            .ok();
        });
        self.running = Some(Running {
            search,
            id,
            rerun,
            focus,
            slow: false,
            waiting: false,
            retried: false,
            outdated: false,
            opened,
            _task: Task::ready(()),
            _slow: slow,
            _ready: None,
            _again: Task::ready(()),
        });
        self.run(cx);
    }

    /// The running search ends, whatever the reason. The document that it opened closes if no tab shows it.
    fn end_running(&mut self, cx: &mut Context<Self>) -> Option<Running> {
        let mut running = self.running.take()?;
        if let Some(file) = running.opened.take() {
            cx.emit(Event::Forget(file));
        }
        cx.notify();
        Some(running)
    }

    /// Asks the question of the running search at its place. If its document is closed, it opens without a tab.
    fn run(&mut self, cx: &mut Context<Self>) {
        self.sync(cx);
        let Some(running) = &mut self.running else {
            return;
        };
        running.waiting = false;
        running._ready = None;
        let (id, path) = (running.id, running.search.path.clone());
        if let Some(file) = self.documents.read(cx).find(&path, cx) {
            return self.ask(&file, cx);
        }
        let read =
            (self.documents).update(cx, |documents, cx| documents.open(path.clone(), false, cx));
        // The open runs to its end also if the search ends before: then the document closes at once.
        cx.spawn(async move |this, cx| {
            let file = read.await.ok();
            this.update(cx, |this, cx| this.opened(id, &path, file, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// The open of the asked document for search `id` ended.
    fn opened(
        &mut self,
        id: u64,
        path: &Path,
        file: Option<Entity<OpenFile>>,
        cx: &mut Context<Self>,
    ) {
        let running = (self.running.as_mut()).filter(|running| running.id == id);
        match (running, file) {
            (Some(running), Some(file)) => {
                running.opened = Some(file.clone());
                self.ask(&file, cx);
            }
            (Some(_), None) => self.fail(format!("Cannot open {}.", path.display()), cx),
            (None, Some(file)) => cx.emit(Event::Forget(file)),
            (None, None) => {}
        }
    }

    /// Asks the question of the running search in the open `file`.
    fn ask(&mut self, file: &Entity<OpenFile>, cx: &mut Context<Self>) {
        let Some(service) = file.read(cx).service() else {
            let text = self.not_running(cx);
            return self.fail(text, cx);
        };
        let file = file.read(cx);
        let snapshot = file.buffer().read(cx).snapshot();
        let Some(running) = &mut self.running else {
            return;
        };
        let offset = (running.search.at).start(file.buffer().entity_id(), &snapshot);
        let ask = service.usages(file.real(), &snapshot, offset, false);
        running._task = cx.spawn(async move |this, cx| {
            let answer = ask.await;
            this.update(cx, |this, cx| this.answer(answer, cx)).ok();
        });
    }

    fn answer(
        &mut self,
        answer: Result<Answer<Option<Vec<Place>>>, Unavailable>,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = &self.running else {
            return;
        };
        let nothing = format!("No usages of “{}” found.", running.search.name);
        let answer = match answer {
            Ok(answer) => answer,
            Err(Unavailable::NotReady) => return self.wait(nothing, cx),
            Err(Unavailable::Outdated) => return self.again(cx),
            Err(Unavailable::Stopped) => return self.fail(self.not_running(cx), cx),
            Err(Unavailable::Failed(reason)) => {
                return self.fail(format!("rust-analyzer could not answer: {reason}"), cx);
            }
            Err(Unavailable::NotSupported) => return self.fail(nothing, cx),
        };
        match answer.value {
            None => self.fail("No symbol here.".into(), cx),
            Some(places) if places.is_empty() && answer.complete => self.nothing(nothing, cx),
            Some(places) if places.is_empty() => self.wait(nothing, cx),
            Some(places) => self.read_rows(places, answer.complete, cx),
        }
    }

    /// The code changed before the answer. The place of the search moves with the edits, so it asks again when the
    /// person rests: after [`SLOW`] without an edit. Each edit starts the wait again.
    fn again(&mut self, cx: &mut Context<Self>) {
        let Some(running) = &mut self.running else {
            return;
        };
        let id = running.id;
        running.outdated = true;
        running._again = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if let Some(running) = &mut this.running
                    && running.id == id
                    && running.outdated
                {
                    running.outdated = false;
                    this.run(cx);
                }
            })
            .ok();
        });
    }

    /// The search ends without rows, for the reason `text`. After ⌥F7 the list stays, and the tab shows the text as a
    /// hint; after a rerun the list says it.
    fn fail(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(running) = self.end_running(cx) else {
            return;
        };
        match running.rerun {
            true => self.status = Status::Note(text),
            false => cx.emit(Event::Note {
                tab: running.search.tab,
                text,
            }),
        }
    }

    /// A complete answer without usages. After a rerun the rows go: their usages are gone.
    fn nothing(&mut self, text: String, cx: &mut Context<Self>) {
        if self.running.as_ref().is_some_and(|running| running.rerun) {
            self.edited = false;
            self.set_groups(Vec::new());
        }
        self.fail(text, cx);
    }

    /// An empty answer while the server loads: the header says so, and the search runs again when the server is
    /// ready. The state of the answer can be older than the state now: if the server is ready, the search runs again
    /// once, and then it ends without rows.
    fn wait(&mut self, nothing: String, cx: &mut Context<Self>) {
        let ready = self.server_ready(cx);
        let services =
            (self.workspace.upgrade()).and_then(|workspace| workspace.read(cx).services().cloned());
        let Some(running) = &mut self.running else {
            return;
        };
        if ready {
            if running.retried {
                return self.fail(nothing, cx);
            }
            running.retried = true;
            return self.run(cx);
        }
        running.waiting = true;
        let focus = running.focus.take();
        running._ready = services.map(|services| {
            cx.observe(&services, |this, _, cx| {
                let waiting = (this.running.as_ref()).is_some_and(|running| running.waiting);
                if waiting && this.server_ready(cx) {
                    if let Some(running) = &mut this.running {
                        running.retried = true;
                    }
                    this.run(cx);
                }
            })
        });
        cx.emit(Event::Show { focus });
        cx.notify();
    }

    fn services<'a>(&self, cx: &'a App) -> Option<&'a Services> {
        let workspace = self.workspace.upgrade()?;
        Some(workspace.read(cx).services()?.read(cx))
    }

    fn server_ready(&self, cx: &App) -> bool {
        self.services(cx).is_some_and(|services| {
            matches!(services.rust(), Rust::Running { status, .. }
                if matches!(status.state, ServerState::Ready(_)))
        })
    }

    fn not_running(&self, cx: &App) -> String {
        Services::not_running(self.services(cx))
            .unwrap_or("No language service for this file.")
            .into()
    }

    /// Reads the rows and makes the groups in the background. On the UI thread only the work for each file.
    fn read_rows(&mut self, places: Vec<Place>, complete: bool, cx: &mut Context<Self>) {
        let Some(running) = &self.running else {
            return;
        };
        let documents = self.documents.read(cx);
        let service =
            (documents.find(&running.search.path, cx)).and_then(|file| file.read(cx).service());
        let root = (self.workspace.upgrade())
            .and_then(|workspace| workspace.read(cx).root().map(Path::to_path_buf));
        let files = navigate::files_of(&places, documents, service.as_deref(), root.as_deref(), cx);
        let task = cx.spawn(async move |this, cx| {
            let groups = cx
                .background_spawn(async move { groups_of(navigate::rows(places, &files), &files) })
                .await;
            this.update(cx, |this, cx| this.show_rows(groups, complete, cx))
                .ok();
        });
        if let Some(running) = &mut self.running {
            running._task = task;
        }
    }

    /// The new rows replace the list, and the first result is selected. The edits during the read move the results of
    /// open documents.
    fn show_rows(&mut self, mut groups: Vec<Group>, complete: bool, cx: &mut Context<Self>) {
        let documents = self.documents.read(cx);
        for group in &mut groups {
            let Spans::Open {
                buffer, snapshot, ..
            } = &group.spans
            else {
                continue;
            };
            let (buffer, before) = (*buffer, snapshot.clone());
            let open = (documents.find(&group.path, cx))
                .map(|file| file.read(cx).buffer().clone())
                .filter(|open| open.entity_id() == buffer);
            let Some(open) = open else {
                group.spans.close();
                continue;
            };
            let open = open.read(cx);
            let after = open.snapshot();
            if after.version() != before.version() {
                match open.document().patches_since(before.version()) {
                    Some(patches) => {
                        (group.spans).edit(buffer, &before, &patches, &after, &mut group.removed)
                    }
                    None => group.spans.close(),
                }
            }
        }
        self.generation = documents.generation();
        let Some(running) = self.end_running(cx) else {
            return;
        };
        self.search = Some(running.search);
        self.status = Status::Done {
            incomplete: !complete,
        };
        self.edited = false;
        self.set_groups(groups);
        self.selected = (self.lines.len() > 1).then_some(1);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.emit(Event::Show {
            focus: running.focus,
        });
    }

    /// An edit of an open document: its results move. A result whose text the edit removed stays, struck through.
    pub fn edit(&mut self, path: &Path, buffer: EntityId, edited: &Edited, cx: &mut Context<Self>) {
        if let Some(running) = &mut self.running
            && !edited.reload
        {
            running.focus = None;
            if running.outdated {
                self.again(cx);
            }
        }
        let patches = std::slice::from_ref(&edited.patch);
        let running = self.running.as_mut().map(|running| &mut running.search);
        for search in (self.search.iter_mut().chain(running)).filter(|search| search.path == path) {
            (search.at).edit(buffer, &edited.before, patches, &edited.after, &mut [false]);
        }
        let Some(&ix) = self.by_path.get(path) else {
            return;
        };
        let group = &mut self.groups[ix];
        (group.spans).edit(
            buffer,
            &edited.before,
            patches,
            &edited.after,
            &mut group.removed,
        );
        self.edited = true;
        cx.notify();
    }

    /// A report of the watcher: the groups of deleted files go.
    pub fn changed(&mut self, change: &Change, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = (self.groups.iter())
            .filter(|group| match change {
                Change::Everything => true,
                Change::Paths(paths) => paths.iter().any(|path| group.path.starts_with(path)),
            })
            .map(|group| group.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        let gone = cx.background_spawn(async move {
            (paths.into_iter())
                .filter(|path| !path.exists())
                .collect::<HashSet<_>>()
        });
        cx.spawn(async move |this, cx| {
            let gone = gone.await;
            if gone.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                let selected = this.selected;
                let groups = std::mem::take(&mut this.groups);
                this.set_groups(
                    (groups.into_iter())
                        .filter(|group| !gone.contains(&group.path))
                        .collect(),
                );
                this.selected = selected
                    .zip(this.lines.len().checked_sub(1))
                    .map(|(ix, last)| ix.min(last));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A document that closed: its results keep their lines and columns. Each frame and each command start with it.
    fn sync(&mut self, cx: &App) {
        let documents = self.documents.read(cx);
        if documents.generation() == self.generation {
            return;
        }
        self.generation = documents.generation();
        let open =
            |path: &Path| (documents.find(path, cx)).map(|file| file.read(cx).buffer().entity_id());
        let spans = (self.groups.iter_mut())
            .map(|group| (&group.path, &mut group.spans))
            .chain(
                (self.search.iter_mut())
                    .chain(self.running.as_mut().map(|running| &mut running.search))
                    .map(|search| (&search.path, &mut search.at)),
            );
        for (path, spans) in spans {
            if let Spans::Open { buffer, .. } = spans
                && open(path) != Some(*buffer)
            {
                spans.close();
            }
        }
    }

    fn set_groups(&mut self, groups: Vec<Group>) {
        self.by_path = (groups.iter().enumerate())
            .map(|(ix, group)| (group.path.clone(), ix))
            .collect();
        self.groups = groups;
        self.selected = None;
        self.set_lines();
    }

    /// The visible lines after a change of the groups. The selected line stays; in a group that collapsed, the group
    /// becomes selected.
    fn set_lines(&mut self) {
        let selected = self.selected_line();
        self.lines.clear();
        for (g, group) in self.groups.iter().enumerate() {
            self.lines.push(Line::Group(g));
            if group.expanded {
                self.lines
                    .extend((0..group.len()).map(|u| Line::Usage(g, u)));
            }
        }
        self.selected = selected.and_then(|line| match line {
            Line::Usage(g, _) if !self.groups[g].expanded => self.position(Line::Group(g)),
            line => self.position(line),
        });
    }

    fn position(&self, line: Line) -> Option<usize> {
        self.lines.iter().position(|other| *other == line)
    }

    fn selected_line(&self) -> Option<Line> {
        self.lines.get(self.selected?).copied()
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = Some(ix);
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(last) = self.lines.len().checked_sub(1) else {
            return;
        };
        let ix = match self.selected {
            None => 0,
            Some(ix) if forward => (ix + 1).min(last),
            Some(ix) => ix.saturating_sub(1),
        };
        self.select(ix, cx);
    }

    /// →: a collapsed group expands; in an expanded group its first result becomes selected.
    fn expand(&mut self, cx: &mut Context<Self>) {
        match self.selected_line() {
            Some(Line::Group(g)) if !self.groups[g].expanded => self.toggle(g, cx),
            Some(Line::Group(_)) => self.step(true, cx),
            _ => {}
        }
    }

    /// ←: in a result its group becomes selected; an expanded group collapses.
    fn collapse(&mut self, cx: &mut Context<Self>) {
        match self.selected_line() {
            Some(Line::Usage(g, _)) => {
                if let Some(ix) = self.position(Line::Group(g)) {
                    self.select(ix, cx);
                }
            }
            Some(Line::Group(g)) if self.groups[g].expanded => self.toggle(g, cx),
            _ => {}
        }
    }

    fn toggle(&mut self, g: usize, cx: &mut Context<Self>) {
        self.groups[g].expanded = !self.groups[g].expanded;
        self.set_lines();
        if let Some(ix) = self.selected {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn click(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        self.selected = Some(ix);
        cx.notify();
    }

    /// ⏎, F4, a double click: a result opens by 2.4, and the editor gets the focus. A group expands or collapses.
    fn jump_to_source(&mut self, cx: &mut Context<Self>) {
        match self.selected_line() {
            Some(Line::Usage(g, u)) => self.open(g, u, cx),
            Some(Line::Group(g)) => self.toggle(g, cx),
            None => {}
        }
    }

    fn open(&mut self, g: usize, u: usize, cx: &mut Context<Self>) {
        self.sync(cx);
        let group = &self.groups[g];
        let place = Place {
            path: group.path.clone(),
            at: group.spans.at(u),
        };
        cx.emit(OpenPlace(place));
    }

    /// Next Occurrence (`forward`) and Previous Occurrence: the result after or before the selected line opens.
    pub fn occurrence(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.groups.len();
        let last = |g: usize| Line::Usage(g, self.groups[g].len() - 1);
        let next = match (self.selected_line(), forward) {
            (None, true) => (count > 0).then_some(Line::Usage(0, 0)),
            (None, false) => count.checked_sub(1).map(last),
            (Some(Line::Group(g)), true) => Some(Line::Usage(g, 0)),
            (Some(Line::Group(g)), false) => g.checked_sub(1).map(last),
            (Some(Line::Usage(g, u)), true) if u + 1 < self.groups[g].len() => {
                Some(Line::Usage(g, u + 1))
            }
            (Some(Line::Usage(g, _)), true) => (g + 1 < count).then_some(Line::Usage(g + 1, 0)),
            (Some(Line::Usage(g, u)), false) if u > 0 => Some(Line::Usage(g, u - 1)),
            (Some(Line::Usage(g, _)), false) => g.checked_sub(1).map(last),
        };
        let Some(Line::Usage(g, u)) = next else {
            return;
        };
        if !self.groups[g].expanded {
            self.groups[g].expanded = true;
            self.set_lines();
        }
        if let Some(ix) = self.position(Line::Usage(g, u)) {
            self.select(ix, cx);
        }
        self.open(g, u, cx);
    }

    /// Stop, or ⎋ while the search runs. The list stays.
    fn stop(&mut self, cx: &mut Context<Self>) {
        self.fail("The search stopped.".into(), cx);
    }

    /// The text of the bar: what the list is, and why it can be old or incomplete. While a search runs and the
    /// header says so, the old rows stay below.
    fn header(&self) -> (Option<String>, Vec<String>) {
        match &self.running {
            Some(running) if running.waiting => return (Some(WAITING.to_owned()), Vec::new()),
            Some(running) if running.slow => {
                let name = &running.search.name;
                return (
                    Some(format!("Searching for usages of “{name}”…")),
                    Vec::new(),
                );
            }
            _ => {}
        }
        let Some(search) = &self.search else {
            return (None, Vec::new());
        };
        let title = (!self.groups.is_empty()).then(|| {
            let usages = navigate::number(self.groups.iter().map(Group::len).sum());
            let files = match self.groups.len() {
                1 => "1 file".to_owned(),
                count => format!("{} files", navigate::number(count)),
            };
            format!("Usages of “{}”: {usages} in {files}", search.name)
        });
        let mut notes = Vec::new();
        if self.edited {
            notes.push(CHANGED.to_owned());
        }
        match &self.status {
            Status::Done { incomplete: true } => notes.push(LOADING.to_owned()),
            Status::Note(text) if title.is_some() && !notes.contains(text) => {
                notes.push(text.clone())
            }
            _ => {}
        }
        (title, notes)
    }

    /// The text without rows.
    fn empty_text(&self) -> String {
        match (&self.search, &self.status) {
            (None, _) if self.running.is_none() => "Find Usages ⌥F7 shows its results here.".into(),
            (Some(_), Status::Note(text)) => text.clone(),
            _ => String::new(),
        }
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let focused = self.focus_handle.is_focused(window);
        let theme = Theme::global(cx);
        let muted = theme.muted_foreground;
        let mark = HighlightStyle {
            color: Some(theme.list_highlight_foreground),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        // The column of the line numbers has the width of the longest number of the group. The digits of the font
        // can have different widths, so each digit takes the width of the widest one.
        let font = window
            .text_system()
            .resolve_font(&window.text_style().font());
        let digit = ('0'..='9')
            .filter_map(|c| {
                (window.text_system())
                    .advance(font, group_list::FONT_SIZE, c)
                    .ok()
            })
            .map(|size| size.width)
            .max()
            .unwrap_or(px(8.));
        let end = range.end.min(self.lines.len());
        (range.start..end)
            .map(|ix| {
                let content = match self.lines[ix] {
                    Line::Group(g) => {
                        let group = &self.groups[g];
                        let icon = match group.expanded {
                            true => IconName::ChevronDown,
                            false => IconName::ChevronRight,
                        };
                        let arrow = div()
                            .id(("arrow", g))
                            .size_4()
                            .flex_none()
                            .child(Icon::new(icon).size_4().text_color(muted))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    // The arrow expands or collapses; it does not select.
                                    cx.stop_propagation();
                                    this.toggle(g, cx);
                                }),
                            );
                        group_list::group(
                            Some(arrow.into_any_element()),
                            icons::of_path(&group.path),
                            group.name.clone(),
                            group.folder.clone(),
                            group.len(),
                            theme,
                        )
                    }
                    Line::Usage(g, u) => {
                        let group = &self.groups[g];
                        let (number, text, name) = group.row(u);
                        let digits = group.digits.max(number.len());
                        let marks = (!name.is_empty()).then_some((name, mark));
                        h_flex()
                            .gap_2()
                            .pl(INDENT)
                            .child(
                                div()
                                    .flex_none()
                                    .w(digit * digits as f32)
                                    .whitespace_nowrap()
                                    .text_color(muted)
                                    .child(number),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(group.removed[u], Styled::line_through)
                                    .child(StyledText::new(text).with_highlights(marks)),
                            )
                    }
                };
                group_list::row(ix, content, self.selected == Some(ix), focused, theme)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| this.click(ix, window, cx)),
                    )
                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        if event.click_count() == 2 {
                            this.jump_to_source(cx);
                        }
                    }))
            })
            .collect()
    }
}

impl Render for FindWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(cx);
        // As in the Project tool window: with focus and no selected line, the first result becomes selected.
        if self.focus_handle.is_focused(window) && self.selected.is_none() && !self.lines.is_empty()
        {
            self.selected = Some(self.lines.len().min(2) - 1);
        }
        let theme = Theme::global(cx);
        let content = if self.lines.is_empty() {
            group_list::note(self.empty_text(), theme)
        } else {
            group_list::list(
                uniform_list(
                    "find-results",
                    self.lines.len(),
                    cx.processor(Self::render_rows),
                ),
                &self.scroll,
            )
        };
        let (title, notes) = self.header();
        let mut bar: Vec<AnyElement> = Vec::new();
        if let Some(title) = title {
            bar.push(div().min_w_0().truncate().child(title).into_any_element());
        }
        for note in notes {
            let note = div().flex_none().text_color(theme.warning).child(note);
            bar.push(note.into_any_element());
        }
        bar.push(div().flex_1().into_any_element());
        let says = (self.running.as_ref()).is_some_and(|running| running.slow || running.waiting);
        if says {
            let stop = Button::new("find-stop").label("Stop").ghost().xsmall();
            let stop = stop.on_click(cx.listener(|this, _, _, cx| this.stop(cx)));
            bar.push(stop.into_any_element());
        }
        if self.search.is_some() {
            let rerun = Button::new("find-rerun").label("Rerun").ghost().xsmall();
            let rerun = rerun.on_click(cx.listener(|this, _, _, cx| this.rerun(cx)));
            bar.push(rerun.into_any_element());
        }
        group_list::frame("Find", bar, content, Theme::global(cx))
            .track_focus(&self.focus_handle)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &Expand, _, cx| this.expand(cx)))
            .on_action(cx.listener(|this, _: &Collapse, _, cx| this.collapse(cx)))
            .on_action(cx.listener(|this, _: &JumpToSource, _, cx| this.jump_to_source(cx)))
            .when(self.search.is_some(), |frame| {
                frame.on_action(cx.listener(|this, _: &Rerun, _, cx| this.rerun(cx)))
            })
            // While the search runs, ⎋ stops it; the next ⎋ focuses the editor.
            .capture_action(cx.listener(|this, _: &FocusEditor, _, cx| {
                if this.running.is_some() {
                    cx.stop_propagation();
                    this.stop(cx);
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::EntityId;
    use verstack_language::At;
    use verstack_text::{Document, Edit, Point, StepId};

    // Not `super::*`: the glob of GPUI brings its own `test` attribute.
    use super::Spans;

    /// Mistakes: results do not move with the lines that an edit adds above them; a result whose text an edit
    /// removed is not marked, or it takes the text that comes in its place; a result loses its place when its document
    /// closes and opens again.
    #[test]
    fn results_move_with_edits_and_keep_their_place_after_a_close() {
        let mut document = Document::new("fn a() { b(); }\nfn c() { b(); b(); }\n");
        let start = document.snapshot();
        let buffer = EntityId::from(1);
        let usages = vec![9..10, 25..26, 30..31];
        let mut spans = Spans::Open {
            buffer,
            snapshot: start.clone(),
            ranges: usages,
        };
        let mut removed = vec![false; 3];
        let edit =
            |document: &mut Document, spans: &mut Spans, removed: &mut [bool], change: Edit| {
                let before = document.snapshot();
                let patch = document.apply(vec![change], StepId::new(), None);
                spans.edit(buffer, &before, &[patch], &document.snapshot(), removed);
            };
        let text = |spans: &Spans, ix: usize| {
            spans
                .line(ix)
                .map(|(line, text, name)| (line, text[name].to_owned()))
        };

        // Two lines above.
        let add = Edit {
            range: 0..0,
            text: "// one\n// two\n".into(),
        };
        edit(&mut document, &mut spans, &mut removed, add);
        assert_eq!(text(&spans, 0), Some((2, "b".to_owned())));
        assert_eq!(text(&spans, 2), Some((3, "b".to_owned())));

        // The second `b();` of line 3 goes, and `x` comes in its place.
        let line = document.snapshot().line_range(3);
        let second = line.start + 14;
        let replace = Edit {
            range: second..second + 1,
            text: "x".into(),
        };
        edit(&mut document, &mut spans, &mut removed, replace);
        assert_eq!(removed, [false, false, true]);
        assert_eq!(text(&spans, 2), Some((3, String::new())));
        assert_eq!(
            spans.at(2),
            At::Disk {
                range: Point {
                    line: 3,
                    column: 14
                }..Point {
                    line: 3,
                    column: 14
                },
            }
        );

        // The document closes and opens again with the same text; an edit at the start moves the results again.
        spans.close();
        let mut reopened = Document::new(&document.snapshot().text(0..document.snapshot().len()));
        let other = EntityId::from(2);
        let before = reopened.snapshot();
        let patch = reopened.apply(
            vec![Edit {
                range: 0..0,
                text: "\n".into(),
            }],
            StepId::new(),
            None,
        );
        spans.edit(other, &before, &[patch], &reopened.snapshot(), &mut removed);
        assert_eq!(text(&spans, 0), Some((3, "b".to_owned())));
        assert_eq!(text(&spans, 1), Some((4, "b".to_owned())));
        assert_eq!(removed, [false, false, true]);
    }
}
