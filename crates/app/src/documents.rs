//! The open files of one window: open, save, and follow the disk. Sections 5 and 6 of `docs/specs/window.md`.
//!
//! Each file has one queue of disk work, and one job of it runs at a time. Thus a report of the watcher waits for a
//! running save and then compares the file with the state that the save returned (rule 5). A job takes its
//! snapshot and the known disk state when it starts. An answer of the person goes first, then a save, then a check:
//! a save compares the disk state itself, and a file that changes all the time does not hold it (rule 12).

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    fmt, io, mem,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use futures::channel::oneshot;
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Subscription, Task};
use verstack_editor::Buffer;
use verstack_language::{
    Ask, At, Diagnostic, Documentation, Edited, FileDiagnostics, Health, LanguageService,
    Languages, Origin, Place, Severity, State, Status,
};
use verstack_project::{self as project, DiskState, DiskStatus, Format, ReadError, WriteError};
use verstack_syntax::Language;
use verstack_text::{Document, Edit, Point, Snapshot};

/// The open files of one window. Two windows do not share files: they act like two processes.
#[derive(Default)]
pub struct Documents {
    files: Vec<Entity<OpenFile>>,
    /// The language services of the window. Each gets each open file by its real path, except a file that is
    /// deleted on disk (section 4 of `docs/specs/language-server.md`).
    languages: Rc<RefCell<Languages>>,
    /// The problems of files that are not open, by service and real path, for the Problems tool window.
    closed: HashMap<(Arc<str>, PathBuf), ClosedSet>,
    /// Whether each service answers now, by name. The files share it for their signs.
    answering: Answering,
    /// What each service that answers said about the whole project, by name.
    checks: HashMap<Arc<str>, Check>,
    /// Grows when a set of problems, a check or the open files change.
    generation: u64,
}

/// What a language service said about the whole project, for the Project tab of the Problems tool window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// A cargo check ended since the start of the service.
    pub checked: bool,
    /// The message of a health that is a warning or an error: with it, no check runs.
    pub trouble: Option<String>,
}

/// One problem in the Problems tool window.
#[derive(Clone, Debug)]
pub struct ProblemRow {
    pub severity: Severity,
    pub message: Arc<str>,
    pub full_text: Option<Arc<str>>,
    pub code: Option<Arc<str>>,
    /// The line of the start, from 0.
    pub line: usize,
    /// The start, for the caret.
    pub at: At,
}

impl ProblemRow {
    fn new<P>(item: &Diagnostic<P>, line: usize, at: At) -> Self {
        Self {
            severity: item.severity,
            message: item.message.clone(),
            full_text: item.full_text.clone(),
            code: item.code.as_ref().map(|code| code.name.clone()),
            line,
            at,
        }
    }
}

/// Whether each language service answers now, by name, as [`Services`](crate::services::Services) keeps the state.
type Answering = Rc<RefCell<HashMap<Arc<str>, bool>>>;

/// The problems of one service in a file that is not open.
type ClosedSet = Arc<[Diagnostic<Point>]>;

/// What the sign at the top right of the editor shows: section 2 of `docs/specs/diagnostics.md`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sign {
    /// This service has no answer for the file yet.
    Waiting(Arc<str>),
    /// The counted problems of the file.
    Counts {
        errors: usize,
        warnings: usize,
        weak_warnings: usize,
    },
}

/// One open file. The entity notifies when its [`FileState`] changes.
pub struct OpenFile {
    /// The path as the person opened it, for the name.
    path: PathBuf,
    /// Links resolved, each name in the form that the disk keeps. Two opens of one real path give one file.
    real: PathBuf,
    buffer: Entity<Buffer>,
    /// The text of the last save or reload. A language service needs it when it opens the file: cargo reads the
    /// disk.
    saved: Snapshot,
    /// The state of the file that Verstack saw last. It stays after a deletion, so a file that comes back with it
    /// is case 2 again (case 6). Saves skip a deleted file, so they never create it again with this state. It and
    /// `format` always change together (rule 9).
    known: DiskState,
    format: Format,
    disk: Disk,
    read_only: bool,
    save_error: Option<SharedString>,
    wanted: Wanted,
    /// The queue while a job runs.
    work: Option<Task<()>>,
    /// The callers of the save that runs now. They learn the result when the job ends.
    saving: Vec<oneshot::Sender<()>>,
    modified: bool,
    /// A close started, and no open gave the file since. Only then a close or a discard removes the file.
    closing: bool,
    languages: Rc<RefCell<Languages>>,
    answering: Answering,
    /// The services do not know the document yet: only a preview tab shows it (3.1 of `docs/specs/window.md`).
    quiet: bool,
    outside_crates: bool,
    over_limit: Option<usize>,
    parse_stopped: bool,
    /// A library source or a generated file is read-only (section 3 of `docs/specs/navigation.md`).
    origin: Origin,
    _buffer: Subscription,
    _edits: Subscription,
}

/// The text of banner B6 (section 7 of `docs/specs/diagnostics.md`). The File tab of the Problems window says it too.
pub const OUTSIDE_CRATES: &str =
    "This file is not part of any crate. rust-analyzer does not check it.";

/// What the tab mark and the banner show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileState {
    pub modified: bool,
    pub disk: Disk,
    pub read_only: bool,
    /// The reason why the last save failed, while the document has unsaved changes.
    pub save_error: Option<SharedString>,
    /// Banner B6: no crate includes the file, so rust-analyzer does not check it.
    pub outside_crates: bool,
    /// Banner B9: the limit in bytes of the language of the file, when the file was larger and opened without
    /// colours.
    pub over_limit: Option<usize>,
    /// A parse of the file took longer than 5 s, and the file has no colours until it opens again.
    pub parse_stopped: bool,
    /// Banners B7 and B8 in place of the banner of a read-only file.
    pub origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Disk {
    /// The file on disk has the state that Verstack saw last.
    Seen,
    /// The file changed on disk, and the document has other unsaved text.
    Conflict,
    Deleted,
    /// The file changed on disk, and Verstack cannot read it now, for this reason (case 13).
    Unreadable(SharedString),
}

/// A file that still has unsaved changes after a save.
pub struct Unsaved {
    pub file: Entity<OpenFile>,
    pub reason: Reason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    Conflict,
    Deleted,
    Unreadable(SharedString),
    ReadOnly,
    CannotSave(SharedString),
    /// Nothing blocks a save: the person did not save yet, or typed during the write.
    Modified,
}

/// Why a file cannot be opened. `Display` gives the reason of message B4.
#[derive(Debug)]
pub struct OpenError(pub ReadError);

/// Work that waits for its turn in the queue of a file.
#[derive(Default)]
struct Wanted {
    check: bool,
    /// With the check, also ask whether the person may write the file.
    permission: bool,
    /// The callers that wait for a save.
    save: Vec<oneshot::Sender<()>>,
    answer: Option<Answer>,
}

/// The buttons of the banners.
#[derive(Clone, Copy)]
enum Answer {
    LoadDiskVersion,
    SaveMyVersion,
    SaveAgain,
}

/// One job of the queue. It runs on a background thread.
enum Job {
    /// Compares the file with `known` and reads it if it is other. `known: None` always reads. If `reload`, also
    /// makes the edits from the snapshot to the text of the file.
    Check {
        known: Option<DiskState>,
        permission: bool,
        snapshot: Snapshot,
        reload: bool,
    },
    /// Writes the snapshot over `expected`, or only where no file is if it is `None`.
    Save {
        snapshot: Snapshot,
        format: Format,
        expected: Option<DiskState>,
    },
    /// Save My Version: takes the state on disk now and writes over it.
    SaveOver { snapshot: Snapshot, format: Format },
}

enum Done {
    Checked {
        found: Found,
        may_write: Option<bool>,
        snapshot: Snapshot,
    },
    Saved {
        result: io::Result<DiskState>,
        snapshot: Snapshot,
    },
}

/// What a check found on disk.
enum Found {
    /// The known state.
    Same,
    /// No file, or no regular file.
    Deleted,
    Other {
        disk: DiskState,
        format: Format,
        text: Text,
    },
    /// The file exists but cannot be read as text, for this reason. The document cannot show it.
    Unreadable(SharedString),
}

enum Text {
    Equal,
    /// The edits from the snapshot of the job to the text on disk.
    Edits(Vec<Edit>),
    /// Other text, and the job must not reload it.
    Other,
}

impl Documents {
    /// Reads the file in the background. If its real path is open, gives that file. A `quiet` new file does not go to
    /// the services until [`OpenFile::announce`]; an open that is not quiet announces the file.
    pub fn open(
        &mut self,
        path: PathBuf,
        quiet: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entity<OpenFile>, OpenError>> {
        cx.spawn(async move |this, cx| {
            let (path, real, file, document, may_write) = cx
                .background_spawn(async move {
                    let real = path.canonicalize().map_err(ReadError::Io)?;
                    let file = project::read(&real)?;
                    let document = Document::new(&file.text);
                    // A file that was read opens also when the test of the permission fails. Then the views
                    // refuse edits, and the next check asks again.
                    let may_write = project::may_write(&real).unwrap_or(false);
                    Ok((path, real, file, document, may_write))
                })
                .await
                .map_err(OpenError)?;
            this.update(cx, |this, cx| {
                let found = this.files.iter().find(|open| open.read(cx).real == real);
                if let Some(open) = found.cloned() {
                    open.update(cx, |open, cx| {
                        // The open wins over a close that runs: a view shows the file again.
                        open.closing = false;
                        if !quiet {
                            open.announce(cx);
                        }
                    });
                    return open;
                }
                let saved = document.snapshot();
                // A file above the limit opens as plain text.
                let found = Language::of_path(&path, &saved);
                let language = found.filter(|language| saved.len() <= language.limit());
                let over_limit = found.filter(|_| language.is_none()).map(Language::limit);
                let origin = (this.languages.borrow().of(&real))
                    .map(|service| service.origin(&real))
                    .find(|origin| *origin != Origin::Other)
                    .unwrap_or(Origin::Other);
                let read_only = !may_write || origin != Origin::Other;
                let buffer = cx.new(|cx| {
                    let mut buffer = Buffer::new(document, language, cx);
                    buffer.set_read_only(read_only, cx);
                    buffer
                });
                let languages = this.languages.clone();
                let answering = this.answering.clone();
                let open = cx.new(|cx| OpenFile {
                    path,
                    real,
                    _edits: cx.subscribe(&buffer, |this: &mut OpenFile, _, edited: &Edited, _| {
                        if this.disk != Disk::Deleted {
                            this.tell(|service, path| service.edit(path, edited));
                        }
                    }),
                    _buffer: cx.observe(&buffer, |this: &mut OpenFile, buffer, cx| {
                        let modified = buffer.read(cx).is_modified();
                        if buffer.read(cx).parse_stopped() && !this.parse_stopped {
                            this.parse_stopped = true;
                            cx.notify();
                        }
                        // A check waits while a composition runs, and goes on when it ends.
                        if this.wanted.check && buffer.read(cx).marked().is_none() {
                            this.run(cx);
                        }
                        if this.modified == modified {
                            return;
                        }
                        this.modified = modified;
                        // The person undid all own changes in a conflict: now the disk version can load.
                        if !modified && this.disk == Disk::Conflict {
                            this.wanted.check = true;
                            this.run(cx);
                        }
                        cx.notify();
                    }),
                    buffer,
                    saved,
                    known: file.disk,
                    format: file.format,
                    disk: Disk::Seen,
                    read_only,
                    save_error: None,
                    wanted: Wanted::default(),
                    work: None,
                    saving: Vec::new(),
                    modified: false,
                    closing: false,
                    languages,
                    answering,
                    quiet,
                    outside_crates: false,
                    origin,
                    over_limit,
                    parse_stopped: false,
                });
                // A change after the read had no file to report to.
                open.update(cx, |open, cx| {
                    let snapshot = open.buffer.read(cx).snapshot();
                    open.tell(|service, path| service.open(path, &snapshot, &open.saved));
                    open.wanted.check = true;
                    open.run(cx);
                });
                // The workspace learns from the documents which files have unsaved changes, also files without a
                // tab.
                cx.observe(&open, |_, _, cx| cx.notify()).detach();
                this.files.push(open.clone());
                this.generation += 1;
                open
            })
            .map_err(|_| OpenError(ReadError::Io(io::Error::other("the window is closed"))))
        })
    }

    /// Saves the files that have unsaved changes and can be saved. Waits for these saves only (rule 12), then asks
    /// each file again and gives the ones that still have unsaved changes (rule 10).
    pub fn save(
        &mut self,
        files: &[Entity<OpenFile>],
        cx: &mut Context<Self>,
    ) -> Task<Vec<Unsaved>> {
        let saved: Vec<_> = files
            .iter()
            .map(|file| {
                file.update(cx, |file, cx| {
                    // A save first ends a composition where it is.
                    file.buffer
                        .update(cx, |buffer, cx| buffer.commit_composition(cx));
                    let (sender, saved) = oneshot::channel();
                    file.wanted.save.push(sender);
                    file.run(cx);
                    saved
                })
            })
            .collect();
        let files = files.to_vec();
        cx.spawn(async move |_, cx| {
            // The queue drops the sender when the save ends, or when it decides that no save is needed.
            for saved in saved {
                saved.await.ok();
            }
            cx.update(|cx| {
                files
                    .into_iter()
                    .filter_map(|file| {
                        let reason = file.read(cx).unsaved(cx)?;
                        Some(Unsaved { file, reason })
                    })
                    .collect()
            })
        })
    }

    pub fn files(&self) -> &[Entity<OpenFile>] {
        &self.files
    }

    pub fn save_all(&mut self, cx: &mut Context<Self>) -> Task<Vec<Unsaved>> {
        let files = self.files.clone();
        self.save(&files, cx)
    }

    /// A report of the watcher. Its paths must be real: give the watcher a real root. A folder stands for all
    /// that is in it.
    pub fn changed(&mut self, change: project::Change, cx: &mut Context<Self>) {
        let paths = match change {
            project::Change::Everything => return self.check_all(cx),
            project::Change::Paths(paths) => paths,
        };
        for file in &self.files {
            file.update(cx, |file, cx| {
                if paths.iter().any(|path| file.real.starts_with(path)) {
                    file.wanted.check = true;
                    file.run(cx);
                }
            });
        }
        // The problems of a deleted file go at once, not at the next check (section 5 of diagnostics.md).
        let mut sets: Vec<PathBuf> = (self.closed.keys())
            .filter(|(_, path)| paths.iter().any(|changed| path.starts_with(changed)))
            .map(|(_, path)| path.clone())
            .collect();
        if sets.is_empty() {
            return;
        }
        sets.dedup();
        let gone = cx.background_spawn(async move {
            sets.retain(|path| !path.exists());
            sets
        });
        cx.spawn(async move |this, cx| {
            let gone = gone.await;
            this.update(cx, |this, cx| {
                let count = this.closed.len();
                this.closed.retain(|(_, path), _| !gone.contains(path));
                if this.closed.len() != count {
                    this.generation += 1;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Checks the content of each file and whether the person may write it: when the window becomes active, and
    /// for Reload All from Disk.
    pub fn check_all(&mut self, cx: &mut Context<Self>) {
        for file in &self.files {
            file.update(cx, |file, cx| {
                file.wanted.check = true;
                file.wanted.permission = true;
                file.run(cx);
            });
        }
    }

    /// Call it when the last views of these files close: starts their close, and waits for a save that the person
    /// started before. It saves nothing itself (principle 5 of `docs/PRODUCT.md`). An open of a file after this call
    /// stops its close. When the task ends, call [`Self::finish_close`]; a caller that saves on the answer of the
    /// person uses [`Self::save`], so that an open in between still counts.
    pub fn close(&mut self, files: &[Entity<OpenFile>], cx: &mut Context<Self>) -> Task<()> {
        for file in files {
            file.update(cx, |file, _| file.closing = true);
        }
        self.wait_for_saves(files, cx)
    }

    /// Waits for the saves of these files that run or wait in their queues, and starts none. Thus ⌘S and then ⌘W at
    /// once ask nothing.
    pub fn wait_for_saves(
        &mut self,
        files: &[Entity<OpenFile>],
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let saves: Vec<_> = files
            .iter()
            .filter_map(|file| file.update(cx, |file, _| file.wait_for_save()))
            .collect();
        cx.background_spawn(async move {
            for save in saves {
                save.await.ok();
            }
        })
    }

    /// Closes the file if it has no unsaved changes now. Call it in the update that removes the view, with no await
    /// between: a letter typed after the check would go into a closed file. Gives `Ok(false)` if an open gave the
    /// file again during the close: then it stays open with its text, and there is nothing to ask. Else the file stays
    /// open, and the caller gets the reason for question Q2.
    pub fn finish_close(&mut self, file: &Entity<OpenFile>, cx: &App) -> Result<bool, Reason> {
        if !file.read(cx).closing {
            return Ok(false);
        }
        if let Some(reason) = file.read(cx).unsaved(cx) {
            return Err(reason);
        }
        self.remove(file, cx);
        Ok(true)
    }

    /// Closes the file without a save: the answers "Don't Save" and "Close and Lose Changes" after a close. Gives
    /// `false` and keeps the file if an open gave it after the close started.
    pub fn discard(&mut self, file: &Entity<OpenFile>, cx: &mut Context<Self>) -> bool {
        if !file.read(cx).closing {
            return false;
        }
        self.remove(file, cx);
        true
    }

    /// The open file at a real path.
    pub fn find(&self, real: &Path, cx: &App) -> Option<Entity<OpenFile>> {
        self.files
            .iter()
            .find(|open| open.read(cx).real == real)
            .cloned()
    }

    /// Closes a file that no view shows any more, after a preview tab showed it. A file with unsaved changes stays.
    pub fn forget(&mut self, file: &Entity<OpenFile>, cx: &App) {
        if file.read(cx).unsaved(cx).is_none() {
            self.remove(file, cx);
        }
    }

    fn remove(&mut self, file: &Entity<OpenFile>, cx: &App) {
        self.files.retain(|open| open != file);
        self.generation += 1;
        let file = file.read(cx);
        if file.disk != Disk::Deleted {
            file.tell(|service, path| service.close(path));
        }
    }

    /// Takes the sets of problems that `service` made since the last call: call it on each wake of the service, with
    /// its status. The set of an open file goes to its buffer. A set of a document that closed a moment ago goes
    /// nowhere.
    pub fn take_diagnostics(
        &mut self,
        service: &dyn LanguageService,
        status: &Status,
        cx: &mut Context<Self>,
    ) {
        let name: Arc<str> = service.name().into();
        let answers = answers(&status.state);
        // The signs show or go.
        let before = self.answering.borrow_mut().insert(name.clone(), answers);
        if before != Some(answers) {
            for file in &self.files {
                file.update(cx, |_, cx| cx.notify());
            }
        }
        let diagnostics = service.take_diagnostics();
        let check = answers.then(|| Check {
            checked: diagnostics.checked,
            trouble: matches!(status.state, State::Ready(health) if health != Health::Ok)
                .then(|| status.message.clone())
                .flatten(),
        });
        if self.checks.get(&name) != check.as_ref() || !diagnostics.files.is_empty() {
            match check {
                Some(check) => self.checks.insert(name.clone(), check),
                None => self.checks.remove(&name),
            };
            self.generation += 1;
            cx.notify();
        }
        for set in diagnostics.files {
            let (path, set) = match set {
                FileDiagnostics::Open {
                    path,
                    version,
                    items,
                    outside_crates,
                } => (path, Some((version, items, outside_crates))),
                FileDiagnostics::Disk { path, items } => {
                    let key = (name.clone(), path);
                    if items.is_empty() {
                        self.closed.remove(&key);
                    } else {
                        self.closed.insert(key, items);
                    }
                    continue;
                }
                FileDiagnostics::Gone { path } => (path, None),
            };
            let key = (name.clone(), path);
            self.closed.remove(&key);
            let Some(file) = self.files.iter().find(|file| file.read(cx).real == key.1) else {
                continue;
            };
            file.update(cx, |file, cx| {
                file.outside_crates = set.as_ref().is_some_and(|(.., outside)| *outside);
                file.buffer.update(cx, |buffer, cx| match set {
                    Some((version, items, _)) => buffer.set_diagnostics(&name, version, items, cx),
                    None => buffer.clear_diagnostics(&name, cx),
                });
                cx.notify();
            });
        }
    }

    /// Grows when the problems of a file that is not open, a check or the open files change. The problems of an open
    /// file are in its buffer.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// What each service that answers said about the whole project.
    pub fn checks(&self) -> impl Iterator<Item = &Check> {
        self.checks.values()
    }

    /// The errors and warnings of all files, by path, each file by place. An open file has the set of a service in its
    /// buffer; until the first one comes, the set from before the open counts.
    pub fn project_problems(&self, cx: &App) -> Vec<(PathBuf, Vec<ProblemRow>)> {
        let shown = |severity: Severity| severity >= Severity::Warning;
        let mut files: BTreeMap<PathBuf, Vec<ProblemRow>> = BTreeMap::new();
        for file in &self.files {
            let file = file.read(cx);
            let rows = file.problems(cx).into_iter();
            let rows = rows.filter(|row| shown(row.severity));
            files.entry(file.real.clone()).or_default().extend(rows);
        }
        for ((service, path), items) in &self.closed {
            let open = self.files.iter().find(|file| &file.read(cx).real == path);
            if open.is_some_and(|file| file.read(cx).buffer.read(cx).has_diagnostics(service)) {
                continue;
            }
            let rows = items
                .iter()
                .filter(|item| shown(item.severity))
                .map(|item| {
                    let at = At::Disk {
                        range: item.range.clone(),
                    };
                    ProblemRow::new(item, item.range.start.line, at)
                });
            files.entry(path.clone()).or_default().extend(rows);
        }
        files
            .into_iter()
            .filter(|(_, rows)| !rows.is_empty())
            .map(|(path, mut rows)| {
                rows.sort_by_key(|row| row.line);
                (path, rows)
            })
            .collect()
    }

    /// The line of a place that a problem names, from 0: in the open document of its path, else as on disk.
    pub fn line_of(&self, place: &Place, cx: &App) -> Option<usize> {
        let open = self
            .files
            .iter()
            .find(|file| file.read(cx).real == place.path);
        match (open, &place.at) {
            (Some(file), at) => {
                let buffer = file.read(cx).buffer.read(cx);
                Some(buffer.snapshot().point(buffer.offset_of(at)).line)
            }
            (None, At::Disk { range }) => Some(range.start.line),
            (None, At::Open { .. }) => None,
        }
    }

    /// Adds a service and gives it the files that are open now.
    pub fn add_service(&mut self, service: Arc<dyn LanguageService>, cx: &App) {
        for file in &self.files {
            let file = file.read(cx);
            if file.disk != Disk::Deleted && !file.quiet && service.handles(&file.real) {
                service.open(&file.real, &file.buffer.read(cx).snapshot(), &file.saved);
            }
        }
        self.languages.borrow_mut().add(service);
    }
}

impl OpenFile {
    /// The file name, for tabs, banners and questions.
    pub fn name(&self) -> String {
        let path = &self.path;
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    pub fn buffer(&self) -> &Entity<Buffer> {
        &self.buffer
    }

    /// The path with links resolved: the one that language services know.
    pub fn real(&self) -> &Path {
        &self.real
    }

    /// The counted problems of the file by place, for the File tab of the Problems tool window.
    pub fn problems(&self, cx: &App) -> Vec<ProblemRow> {
        let buffer = self.buffer.read(cx);
        let snapshot = buffer.snapshot();
        (buffer.listed_problems(None).into_iter())
            .map(|(range, item)| {
                let line = snapshot.point(range.start).line;
                let at = At::Open {
                    version: snapshot.version(),
                    range,
                };
                ProblemRow::new(&item, line, at)
            })
            .collect()
    }

    /// Asks the first service of the file that answers for Quick Documentation at `offset`. `None` without one.
    pub fn documentation(&self, offset: usize, cx: &App) -> Option<Ask<Option<Documentation>>> {
        let languages = self.languages.borrow();
        let answering = self.answering.borrow();
        let service = (languages.of(&self.real))
            .find(|service| answering.get(service.name()) == Some(&true))?;
        let snapshot = self.buffer.read(cx).snapshot();
        Some(service.documentation(&self.real, &snapshot, offset))
    }

    /// The first service of the file that answers now.
    pub fn service(&self) -> Option<Arc<dyn LanguageService>> {
        let answering = self.answering.borrow();
        (self.languages.borrow().of(&self.real))
            .find(|service| answering.get(service.name()) == Some(&true))
            .cloned()
    }

    /// Whether a language service handles the file, also one that does not run now.
    pub fn handled(&self) -> bool {
        self.languages.borrow().of(&self.real).next().is_some()
    }

    /// `None` if no service answers for the file, and while banner B6 shows: nobody checks the file, so a tick would
    /// tell a lie. A library or generated file has no sign: the server gives no problems for it.
    pub fn sign(&self, cx: &App) -> Option<Sign> {
        if self.outside_crates || self.origin != Origin::Other {
            return None;
        }
        let buffer = self.buffer.read(cx);
        let languages = self.languages.borrow();
        let answering = self.answering.borrow();
        let mut services = languages
            .of(&self.real)
            .filter(|service| answering.get(service.name()) == Some(&true))
            .peekable();
        services.peek()?;
        if let Some(service) = services.find(|service| !buffer.has_diagnostics(service.name())) {
            return Some(Sign::Waiting(service.name().into()));
        }
        Some(Sign::Counts {
            errors: buffer.problem_count(Severity::Error),
            warnings: buffer.problem_count(Severity::Warning),
            weak_warnings: buffer.problem_count(Severity::WeakWarning),
        })
    }

    /// Gives the document to the services, after a preview tab kept it from them.
    pub fn announce(&mut self, cx: &App) {
        if !mem::take(&mut self.quiet) || self.disk == Disk::Deleted {
            return;
        }
        let snapshot = self.buffer.read(cx).snapshot();
        self.tell(|service, path| service.open(path, &snapshot, &self.saved));
    }

    fn tell(&self, call: impl Fn(&dyn LanguageService, &Path)) {
        if self.quiet {
            return;
        }
        for service in self.languages.borrow().of(&self.real) {
            call(service.as_ref(), &self.real);
        }
    }

    pub fn state(&self, cx: &App) -> FileState {
        let modified = self.buffer.read(cx).is_modified();
        FileState {
            modified,
            disk: self.disk.clone(),
            read_only: self.read_only,
            // Without unsaved changes, a failed save does not matter.
            save_error: self.save_error.clone().filter(|_| modified),
            outside_crates: self.outside_crates && self.origin == Origin::Other,
            over_limit: self.over_limit,
            parse_stopped: self.parse_stopped,
            origin: self.origin.clone(),
        }
    }

    /// Reads the file and puts its text in place of the text of the person, as one undo step.
    pub fn load_disk_version(&mut self, cx: &mut Context<Self>) {
        self.answer(Answer::LoadDiskVersion, cx);
    }

    /// Writes the text of the person over the file as it is on disk now.
    pub fn save_my_version(&mut self, cx: &mut Context<Self>) {
        self.answer(Answer::SaveMyVersion, cx);
    }

    /// Creates the deleted file again with the text. Writes only if no file is at the path.
    pub fn save_again(&mut self, cx: &mut Context<Self>) {
        self.answer(Answer::SaveAgain, cx);
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        self.buffer
            .update(cx, |buffer, cx| buffer.commit_composition(cx));
        self.wanted.answer = Some(answer);
        self.run(cx);
    }

    /// A receiver that ends with the save that runs or waits in the queue. `None` if no save runs or waits: then the
    /// call adds none.
    fn wait_for_save(&mut self) -> Option<oneshot::Receiver<()>> {
        let (sender, receiver) = oneshot::channel();
        if !self.wanted.save.is_empty() {
            self.wanted.save.push(sender);
        } else if !self.saving.is_empty() {
            self.saving.push(sender);
        } else {
            return None;
        }
        Some(receiver)
    }

    /// Why the file still has unsaved changes, if it has them.
    pub fn unsaved(&self, cx: &App) -> Option<Reason> {
        if !self.buffer.read(cx).is_modified() {
            return None;
        }
        Some(match (&self.disk, &self.save_error) {
            (Disk::Conflict, _) => Reason::Conflict,
            (Disk::Deleted, _) => Reason::Deleted,
            (Disk::Unreadable(reason), _) => Reason::Unreadable(reason.clone()),
            (Disk::Seen, _) if self.read_only => Reason::ReadOnly,
            (Disk::Seen, Some(error)) => Reason::CannotSave(error.clone()),
            (Disk::Seen, None) => Reason::Modified,
        })
    }

    /// Starts the queue if it does not run. The first job starts now, so it takes the text of now.
    fn run(&mut self, cx: &mut Context<Self>) {
        if self.work.is_some() {
            return;
        }
        let Some(mut job) = self.next_job(cx) else {
            return;
        };
        let real = self.real.clone();
        let work = cx.spawn(async move |this, cx| {
            loop {
                let real = real.clone();
                let done = cx.background_spawn(async move { job.run(&real) }).await;
                let next = this.update(cx, |this, cx| {
                    this.finish(done, cx);
                    let next = this.next_job(cx);
                    if next.is_none() {
                        this.work = None;
                    }
                    next
                });
                match next {
                    Ok(Some(next)) => job = next,
                    _ => break,
                }
            }
        });
        self.work = Some(work);
    }

    fn next_job(&mut self, cx: &App) -> Option<Job> {
        let buffer = self.buffer.read(cx);
        let snapshot = buffer.snapshot();
        let modified = buffer.is_modified();
        let format = self.format;
        // Rule 11: an answer fits only the state of its banner. Else the person sees the new state, and the answer is
        // dropped.
        let fits = |answer| match answer {
            Answer::LoadDiskVersion | Answer::SaveMyVersion => self.disk == Disk::Conflict,
            Answer::SaveAgain => self.disk == Disk::Deleted,
        };
        if let Some(answer) = self.wanted.answer.take().filter(|&answer| fits(answer)) {
            return Some(match answer {
                Answer::LoadDiskVersion => Job::Check {
                    known: None,
                    permission: false,
                    snapshot,
                    reload: true,
                },
                Answer::SaveMyVersion => Job::SaveOver { snapshot, format },
                Answer::SaveAgain => Job::Save {
                    snapshot,
                    format,
                    expected: None,
                },
            });
        }
        // Save and Save All skip a file in conflict, deleted or read-only; the person decides with a banner. Then the
        // callers learn at once that no save runs.
        let save = mem::take(&mut self.wanted.save);
        if !save.is_empty() && modified && self.disk == Disk::Seen && !self.read_only {
            self.saving = save;
            return Some(Job::Save {
                snapshot,
                format,
                expected: Some(self.known.clone()),
            });
        }
        // Whether a composition is in the text or not decides between a reload and a conflict, so a check waits
        // for its end. The buffer then notifies, and the check goes on.
        if buffer.marked().is_none() && mem::take(&mut self.wanted.check) {
            return Some(Job::Check {
                known: Some(self.known.clone()),
                permission: mem::take(&mut self.wanted.permission),
                snapshot,
                // Rule 1: a document with unsaved changes never reloads by itself.
                reload: !modified,
            });
        }
        None
    }

    fn finish(&mut self, done: Done, cx: &mut Context<Self>) {
        let deleted = self.disk == Disk::Deleted;
        let mut saved = None;
        match done {
            Done::Checked {
                found,
                may_write,
                snapshot,
            } => {
                if let Some(may_write) = may_write {
                    let read_only = !may_write || self.origin != Origin::Other;
                    self.read_only = read_only;
                    self.buffer
                        .update(cx, |buffer, cx| buffer.set_read_only(read_only, cx));
                }
                match found {
                    Found::Same => self.disk = Disk::Seen,
                    Found::Deleted => self.disk = Disk::Deleted,
                    Found::Unreadable(reason) => self.disk = Disk::Unreadable(reason),
                    Found::Other { disk, format, text } => {
                        let applied = match text {
                            // Rule 6: the same text is no conflict. The document takes the new format.
                            Text::Equal => {
                                self.buffer
                                    .update(cx, |buffer, cx| buffer.mark_saved(&snapshot, cx));
                                self.saved = snapshot.clone();
                                // The disk changed: the services check it again, and cargo problems belong to it.
                                saved = Some(snapshot.clone());
                                true
                            }
                            // Rule 7: only at the version of the job.
                            Text::Edits(edits) => {
                                let applied = self.buffer.update(cx, |buffer, cx| {
                                    buffer.reload(snapshot.version(), edits, cx)
                                });
                                if applied {
                                    self.saved = self.buffer.read(cx).snapshot();
                                }
                                applied
                            }
                            Text::Other => false,
                        };
                        let buffer = self.buffer.read(cx);
                        if applied {
                            self.known = disk;
                            self.format = format;
                            self.disk = Disk::Seen;
                        } else if buffer.marked().is_some() {
                            // A composition started during the check: look again when it ends.
                            self.wanted.check = true;
                        } else if buffer.is_modified() {
                            self.disk = Disk::Conflict;
                        } else {
                            // The text moved after the job started, but without unsaved changes: look again.
                            self.wanted.check = true;
                        }
                    }
                }
            }
            Done::Saved { result, snapshot } => match result {
                Ok(disk) => {
                    self.known = disk;
                    self.disk = Disk::Seen;
                    self.save_error = None;
                    // Text typed during the write stays unsaved.
                    self.buffer
                        .update(cx, |buffer, cx| buffer.mark_saved(&snapshot, cx));
                    self.saved = snapshot.clone();
                    saved = Some(snapshot);
                }
                Err(error) => self.save_error = Some(reason(&error).into()),
            },
        }
        // Cases 5 and 6: the services forget a deleted file, and get it again with the current text when a file comes
        // back at the path.
        match (deleted, self.disk == Disk::Deleted) {
            (false, true) => self.tell(|service, path| service.close(path)),
            (true, false) => {
                let snapshot = self.buffer.read(cx).snapshot();
                self.tell(|service, path| service.open(path, &snapshot, &self.saved));
            }
            _ => {}
        }
        // After the open above: Save Again brings a deleted file back.
        if let Some(snapshot) = saved {
            self.tell(|service, path| service.saved(path, &snapshot));
        }
        // The callers of a save learn the state after it.
        self.saving.clear();
        cx.notify();
    }
}

impl Job {
    fn run(self, real: &Path) -> Done {
        match self {
            Job::Check {
                known,
                permission,
                snapshot,
                reload,
            } => Done::Checked {
                found: check(real, known.as_ref(), &snapshot, reload),
                may_write: permission.then(|| project::may_write(real).ok()).flatten(),
                snapshot,
            },
            Job::Save {
                snapshot,
                format,
                expected,
            } => save(real, snapshot, format, expected),
            Job::SaveOver { snapshot, format } => {
                let expected = match project::read(real) {
                    Ok(file) => Some(file.disk),
                    Err(ReadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => None,
                    // Verstack does not write over content that it cannot show.
                    Err(error) => {
                        return Done::Checked {
                            found: Found::Unreadable(OpenError(error).to_string().into()),
                            may_write: None,
                            snapshot,
                        };
                    }
                };
                save(real, snapshot, format, expected)
            }
        }
    }
}

/// Writes the snapshot over `expected`. If the file is not in that state, finds out what it is now: so the caller
/// of the save learns "conflict" or "deleted" from this job, and not after a later check.
fn save(real: &Path, snapshot: Snapshot, format: Format, expected: Option<DiskState>) -> Done {
    let chunks = snapshot.chunks(0..snapshot.len());
    match project::write(real, chunks, format, expected.as_ref()) {
        Ok(disk) => Done::Saved {
            result: Ok(disk),
            snapshot,
        },
        Err(WriteError::Io(error)) => Done::Saved {
            result: Err(error),
            snapshot,
        },
        // A save runs only with unsaved changes, so it never reloads (rule 1).
        Err(WriteError::Changed) => Done::Checked {
            found: check(real, expected.as_ref(), &snapshot, false),
            may_write: None,
            snapshot,
        },
    }
}

fn check(real: &Path, known: Option<&DiskState>, snapshot: &Snapshot, reload: bool) -> Found {
    if let Some(known) = known {
        match project::status(real, known) {
            Ok(DiskStatus::Same) => return Found::Same,
            Ok(DiskStatus::Deleted) => return Found::Deleted,
            Ok(DiskStatus::Changed) => {}
            Err(error) => return Found::Unreadable(reason(&error).into()),
        }
    }
    let file = match project::read(real) {
        Ok(file) => file,
        // A file that became a folder or a pipe counts as deleted, and so does a file whose folder became a file.
        Err(ReadError::Io(error))
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound
                    | io::ErrorKind::InvalidInput
                    | io::ErrorKind::NotADirectory
            ) =>
        {
            return Found::Deleted;
        }
        Err(error) => return Found::Unreadable(OpenError(error).to_string().into()),
    };
    let text = if equal(snapshot, &file.text) {
        Text::Equal
    } else if reload {
        Text::Edits(snapshot.edits_to(&file.text))
    } else {
        Text::Other
    };
    Found::Other {
        disk: file.disk,
        format: file.format,
        text,
    }
}

fn equal(snapshot: &Snapshot, text: &str) -> bool {
    let mut rest = text;
    snapshot.len() == text.len()
        && snapshot
            .chunks(0..snapshot.len())
            .all(|chunk| match rest.strip_prefix(chunk) {
                Some(after) => {
                    rest = after;
                    true
                }
                None => false,
            })
}

/// A service that is not installed, being installed, failed or stopped has no answers: its files show no sign.
fn answers(state: &State) -> bool {
    !matches!(
        state,
        State::NotInstalled(_) | State::Installing | State::Failed { .. } | State::Stopped
    )
}

/// The message of an error of the system, without the number: "Permission denied".
pub fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    match text.find(" (os error") {
        Some(end) => text[..end].to_owned(),
        None => text,
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MB: u64 = 1024 * 1024;
        match &self.0 {
            ReadError::NotText => f.write_str("the file is not UTF-8 text"),
            ReadError::TooLarge { bytes } => write!(
                f,
                "the file is too large ({} MB). The limit is {} MB",
                bytes.div_ceil(MB),
                project::MAX_FILE_BYTES / MB
            ),
            ReadError::Io(error) => f.write_str(&reason(error)),
        }
    }
}

#[cfg(test)]
mod tests;
