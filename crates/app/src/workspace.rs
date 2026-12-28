//! The window: the Project tool window and the editor area with its splits. Sections 1, 3 and 4 of
//! `docs/specs/window.md`.

mod places;

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    fs, io,
    os::unix::{fs::MetadataExt as _, process::CommandExt as _},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use futures::{StreamExt as _, channel::mpsc, future::Shared};
use gpui_kit::component::button::Button;
use gpui_kit::component::empty::{Empty, EmptyContent, EmptyHeader, EmptyTitle};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{Theme, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::{Buffer, Editor, EditorStyle};
use verstack_language::At;
use verstack_project::Change;

use crate::close::{self, Ending, Questions};
use crate::documents::{Documents, OpenError, OpenFile, Reason, Unsaved, reason};
use crate::find_action::{self, FindAction};
use crate::find_bar;
use crate::find_window::{self, FindWindow};
use crate::history::History;
use crate::layout::{Layout, Node, Side, SplitId};
use crate::navigate::{Back, Forward, NextOccurrence, PreviousOccurrence};
use crate::new_file::{self, Kind};
use crate::problems_window::{ProblemsWindow, Which};
use crate::services::{CompareTextWithRustAnalyzer, Services, ShowLog, Trust, TrustProject};
use crate::split::{self, Drop};
use crate::status_bar;
use crate::tab::{self, Tab, WindowParts};
use crate::theme;
use crate::tool_window::{self, ToolWindow};

gpui_kit::actions!(
    verstack,
    [
        Quit,
        CloseTab,
        CloseOtherTabs,
        CloseAllTabs,
        CloseWindow,
        SelectNextTab,
        SelectPreviousTab,
        Save,
        SaveAll,
        SplitRight,
        SplitDown,
        NextSplitter,
        PreviousSplitter,
        ActivateProjectToolWindow,
        ActivateProblemsToolWindow,
        ActivateFindToolWindow,
        ShowFileProblems,
        JumpToLastToolWindow,
        HideActiveToolWindow,
        FocusEditor,
        Open,
        New,
        SelectIn,
        ReloadAllFromDisk,
        ShowMinimap
    ]
);

/// A preview tab shows the name of the new file and "Loading…" if the read takes longer (3.1).
pub const LOADING: Duration = Duration::from_millis(300);

/// The read for the preview tabs (3.1): at most one runs, and only the newest file waits.
#[derive(Default)]
struct Preview {
    /// The file that the tree selected last, until its read ends.
    wanted: Option<PathBuf>,
    reading: Option<Task<()>>,
    /// Puts "Loading…" in the preview tab when the read takes longer than [`LOADING`].
    loading: Option<Task<()>>,
}

/// What the command line asks for.
pub enum Start {
    Empty,
    Path(PathBuf),
    /// More than one path.
    Many,
}

impl Start {
    /// `verstack [path]`.
    pub fn from_args(args: impl Iterator<Item = std::ffi::OsString>) -> Self {
        let mut paths: Vec<PathBuf> = args.map(PathBuf::from).collect();
        match paths.len() {
            0 => Start::Empty,
            1 => Start::Path(paths.remove(0)),
            _ => Start::Many,
        }
    }
}

/// The identity of the project folder on disk, to see a new folder at its path.
type FolderId = (u64, u64);

/// The id of message N1 of one file.
struct CannotSave;

/// The id of message N2.
struct NotSaved;

/// Where messages N1 and N2 show. At the top they hide the buttons of the banners.
const MESSAGES: Anchor = Anchor::BottomRight;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Project,
    Problems,
    Find,
}

pub struct Workspace {
    focus_handle: FocusHandle,
    pub documents: Entity<Documents>,
    pub questions: Questions,
    /// The last search of the window, for the find bars of its tabs.
    find: find_bar::Memory,
    /// The close of the window while it runs.
    pub closing: Option<Shared<Task<bool>>>,
    /// The window shows only this text: an empty start, or a path that cannot open.
    notice: Option<SharedString>,
    /// `None` until the start path is known, and in an empty window.
    tool_window: Option<Entity<ToolWindow>>,
    /// The start path is not known yet, so the window is not empty for Open….
    starting: bool,
    tool_window_shown: bool,
    problems: Entity<ProblemsWindow>,
    find_window: Entity<FindWindow>,
    /// The tool window at the bottom: Problems or Find. One shows at a time.
    bottom: Option<Tool>,
    /// The heights of the editor area and the tool window at the bottom, from its first show. The kit would show a
    /// panel that was hidden from the start at its smallest height: so the state gets the first height before.
    bottom_split: Option<Entity<ResizableState>>,
    /// The tool window that F12 shows.
    last_tool: Tool,
    /// The real path of the project folder, and its identity when the watch started.
    root: Option<(PathBuf, Option<FolderId>)>,
    /// The splits and their tabs.
    layout: Layout<Entity<Tab>>,
    /// Where a dragged tab drops now.
    pub drop: Option<Drop>,
    /// The subscriptions to each tab.
    tab_subscriptions: HashMap<EntityId, Vec<Subscription>>,
    preview: Preview,
    /// The files that show message N1 now.
    cannot_save: HashSet<EntityId>,
    /// The language services of the project. `None` without a project.
    services: Option<Entity<Services>>,
    /// The places of Back and Forward, the tab whose view had the focus last, and a subscription to the edits of
    /// each open document, which move the places.
    history: History,
    here: WeakEntity<Tab>,
    edits: HashMap<EntityId, (WeakEntity<Buffer>, Subscription)>,
    /// Holds the watcher of the project folder.
    _watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(start: Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Actions go up from the focused element. Without focus they reach only the root of the
        // window, and the handlers of this view do not run.
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let mut subscriptions = vec![
            // Each change of the theme gives the editors new colours.
            cx.observe_global::<Theme>(|this, cx| {
                let style = editor_style(cx);
                for tab in this.layout.tabs() {
                    tab.update(cx, |tab, cx| tab.set_style(&style, cx));
                }
            }),
            // Section 5.2: check when the window becomes active. Only the person saves, so nothing happens when it
            // stops being active.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.documents
                        .update(cx, |documents, cx| documents.check_all(cx));
                    if this.root.is_some() {
                        this.check_root(cx);
                    }
                }
            }),
        ];

        // The close button of the window goes the way of ⌘⇧W.
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| {
                close::close_window(this, Ending::Window, window, cx);
            })
            .is_err()
        });

        let documents = cx.new(|_| Documents::default());
        // The dots of unsaved files come from the documents, also of files without a tab.
        subscriptions.push(cx.observe_in(&documents, window, |this, _, window, cx| {
            this.file_changed(window, cx)
        }));
        let workspace = cx.entity().downgrade();
        let problems = cx.new(|cx| ProblemsWindow::new(documents.clone(), workspace.clone(), cx));
        subscriptions.push(cx.subscribe_in(
            &problems,
            window,
            |this, _, open: &tab::OpenPlace, window, cx| {
                let place = open.0.clone();
                this.open(place.path, true, false, Some(place.at), window, cx)
            },
        ));
        let find = cx.new(|cx| FindWindow::new(documents.clone(), workspace, cx));
        subscriptions.extend([
            // A result opens by 2.4 of navigation.md, as a jump.
            cx.subscribe_in(
                &find,
                window,
                |this, _, open: &tab::OpenPlace, window, cx| {
                    let place = open.0.clone();
                    let arrival = Arrival {
                        at: place.at,
                        height: None,
                        go: Go::Jump,
                    };
                    this.go_to(place.path, None, arrival, window, cx);
                },
            ),
            cx.subscribe_in(
                &find,
                window,
                |this, _, event: &find_window::Event, window, cx| match event {
                    find_window::Event::Show { focus } => {
                        this.set_shown(Tool::Find, true);
                        this.last_tool = Tool::Find;
                        // Only the first show of a search takes the focus, and only from where ⌥F7 was.
                        if focus.is_some() && window.focused(cx) == *focus {
                            this.find_window
                                .read(cx)
                                .focus_handle()
                                .clone()
                                .focus(window, cx);
                        }
                        cx.notify();
                    }
                    find_window::Event::Note { tab, text } => {
                        tab.update(cx, |tab, cx| tab.hint(text, cx)).ok();
                    }
                    find_window::Event::Forget(file) => this.forget(file, cx),
                },
            ),
        ]);
        let mut this = Self {
            focus_handle,
            documents,
            questions: Questions::default(),
            find: find_bar::Memory::default(),
            closing: None,
            notice: None,
            tool_window: None,
            starting: false,
            tool_window_shown: true,
            problems,
            find_window: find,
            bottom: None,
            bottom_split: None,
            last_tool: Tool::Project,
            root: None,
            layout: Layout::new(),
            drop: None,
            tab_subscriptions: HashMap::new(),
            preview: Preview::default(),
            cannot_save: HashSet::new(),
            services: None,
            history: History::default(),
            here: WeakEntity::new_invalid(),
            edits: HashMap::new(),
            _watch: Task::ready(()),
            _subscriptions: subscriptions,
        };
        match start {
            Start::Empty => this.notice = Some("No project is open".into()),
            Start::Many => this.notice = Some("Verstack opens one folder or one file.".into()),
            Start::Path(path) => this.start(path, window, cx),
        }
        this
    }

    /// Finds out on the background thread whether the path is a folder or a file. The window does
    /// not wait for it.
    fn start(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.starting = true;
        let folder = cx.background_spawn({
            let path = path.clone();
            async move {
                let real = fs::canonicalize(&path)?;
                Ok(fs::metadata(&real)?.is_dir().then_some(real))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder: io::Result<Option<PathBuf>> = folder.await;
            this.update_in(cx, |this, window, cx| {
                this.starting = false;
                match folder {
                    Ok(Some(root)) => {
                        let tool_window = cx.new(|cx| ToolWindow::new(Some(root.clone()), cx));
                        this.set_tool_window(tool_window.clone(), window, cx);
                        tool_window
                            .read(cx)
                            .focus_handle()
                            .clone()
                            .focus(window, cx);
                        let (documents, questions) =
                            (this.documents.clone(), this.questions.clone());
                        let services = cx.new(|cx| {
                            Services::new(root.clone(), documents, questions, window, cx)
                        });
                        this._subscriptions
                            .push(cx.observe(&services, |_, _, cx| cx.notify()));
                        this.services = Some(services);
                        this.root = Some((root, None));
                        this.watch(cx);
                    }
                    Ok(None) => {
                        let tool_window = cx.new(|cx| ToolWindow::new(None, cx));
                        this.set_tool_window(tool_window, window, cx);
                        this.open(path, true, false, None, window, cx);
                    }
                    Err(error) => {
                        let text = format!("Cannot open “{}”: {}.", path.display(), reason(&error));
                        this.notice = Some(text.into());
                    }
                }
                this.update_title(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The window shows no project and no file, and no start runs.
    fn is_empty(&self) -> bool {
        self.root.is_none() && self.layout.tabs().next().is_none() && !self.starting
    }

    /// Open… (section 1): the macOS folder chooser. Two choosers can be open at the same time.
    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    log::warn!("Open…: {error}");
                    None
                }
                _ => None,
            };
            if let Some(folder) = folder {
                this.update_in(cx, |this, window, cx| this.open_folder(folder, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// The answer of Open…: an empty window takes the folder, else a new process of Verstack opens it. Thus of two
    /// answers in an empty window, the first fills it, and the second opens a new window.
    fn open_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_empty() {
            self.notice = None;
            self.start(folder, window, cx);
            cx.notify();
        } else if let Err(error) = new_process(&folder) {
            let text = format!(
                "Cannot start Verstack for “{}”: {}.",
                folder.display(),
                reason(&error)
            );
            window.push_notification(Notification::error(text).placement(MESSAGES), cx);
        }
    }

    fn set_tool_window(
        &mut self,
        tool_window: Entity<ToolWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = cx.subscribe_in(
            &tool_window,
            window,
            |this, _, open: &tool_window::Open, window, cx| {
                this.open(open.path.clone(), open.focus, open.right, None, window, cx)
            },
        );
        let show = cx.subscribe_in(
            &tool_window,
            window,
            |this, _, show: &tool_window::Show, window, cx| {
                this.preview(show.path.clone(), window, cx)
            },
        );
        self._subscriptions.extend([open, show]);
        self.tool_window = Some(tool_window);
    }

    /// Watches the project folder. Its reports go to the documents and to the tree. Dropping the
    /// task drops the watcher.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let Some((root, _)) = self.root.clone() else {
            return;
        };
        let (sender, mut changes) = mpsc::unbounded();
        self._watch = cx.spawn(async move |this, cx| {
            let watched = cx
                .background_spawn(async move {
                    let id = folder_id(&root);
                    let watcher = verstack_project::watch(&root, move |change| {
                        sender.unbounded_send(change).ok();
                    });
                    (id, watcher)
                })
                .await;
            let (id, watcher) = watched;
            let started = this.update(cx, |this, cx| {
                if let Some((_, known)) = &mut this.root {
                    *known = id;
                }
                // A change before the watch started has no report: look at everything once.
                if watcher.is_ok() {
                    this.changed(Change::Everything, cx);
                }
            });
            let _watcher = match watcher {
                Ok(watcher) if started.is_ok() => watcher,
                Ok(_) => return,
                Err(error) => {
                    log::warn!("Cannot watch the project folder: {error}");
                    return;
                }
            };
            while let Some(change) = changes.next().await {
                if this
                    .update(cx, |this, cx| this.changed(change, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    fn changed(&mut self, change: Change, cx: &mut Context<Self>) {
        let everything = change == Change::Everything;
        if let Some(tool_window) = &self.tool_window {
            tool_window.update(cx, |tool_window, cx| tool_window.changed(&change, cx));
        }
        if let Some(services) = &self.services {
            services.update(cx, |services, cx| services.changed(&change, cx));
        }
        self.find_window
            .update(cx, |find, cx| find.changed(&change, cx));
        self.documents
            .update(cx, |documents, cx| documents.changed(change, cx));
        if everything {
            self.check_root(cx);
        }
    }

    /// Removes the window after the check of close.rs, in the same update, then ends the language services. The
    /// window is gone at once; Verstack quits after the ends.
    pub fn remove_window(&mut self, ending: Ending, window: &mut Window, cx: &mut Context<Self>) {
        window.remove_window();
        if let Some(services) = &self.services {
            services.update(cx, |services, cx| services.end(ending, cx));
        }
    }

    /// Show Log: the log of rust-analyzer in a tab.
    fn show_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let services = self.services.as_ref().map(|services| services.read(cx));
        if let Some(server) = services.and_then(|services| services.server()) {
            let log = server.log_path().to_path_buf();
            self.open(log, true, false, None, window, cx);
        }
    }

    /// Trust Project… in the File menu asks the question again in Safe Mode.
    fn trust_project(&mut self, cx: &mut Context<Self>) {
        if let Some(services) = &self.services {
            services.update(cx, |services, cx| services.ask(Trust::Project, cx));
        }
    }

    /// Compare Text with rust-analyzer, for the document of the active tab.
    fn compare_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(services), Some(file)) = (
            self.services.clone(),
            self.active().and_then(|tab| tab.read(cx).file().cloned()),
        ) else {
            return;
        };
        let (path, buffer) = {
            let file = file.read(cx);
            (file.real().to_path_buf(), file.buffer().clone())
        };
        services.update(cx, |services, cx| {
            services.compare(path, buffer, window, cx)
        });
    }

    /// The watcher reports a change of the project folder itself as `Change::Everything`. If the
    /// folder is gone, the tool window says so. If a new folder is at its path, Verstack watches
    /// it again (section "Edges").
    fn check_root(&mut self, cx: &mut Context<Self>) {
        let Some((root, known)) = self.root.clone() else {
            return;
        };
        let id = cx.background_spawn(async move { folder_id(&root) });
        cx.spawn(async move |this, cx| {
            let id = id.await;
            this.update(cx, |this, cx| {
                if let Some(tool_window) = &this.tool_window {
                    tool_window
                        .update(cx, |tool_window, cx| tool_window.set_gone(id.is_none(), cx));
                }
                // A folder that comes back gets a new watch and a new listing, also with the
                // same inode.
                if id.is_none()
                    && let Some((_, known)) = &mut this.root
                {
                    *known = None;
                }
                if id.is_some() && id != known {
                    this.watch(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Reads the file in the background, then shows it in the active split, or with `right` in the
    /// split on its right (sections 3 and 4). An open of a file whose tab closes stops the close
    /// (section 5.4, case 9).
    pub fn open(
        &mut self,
        path: PathBuf,
        focus: bool,
        right: bool,
        at: Option<At>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The open of a row of Problems is a jump (navigation.md, section 4).
        let arrival = at.map(|at| Arrival {
            at,
            height: None,
            go: Go::Jump,
        });
        self.open_at(path, focus, right, arrival, window, cx);
    }

    /// [`Workspace::open`] that puts the caret at the arrival and tells the history.
    fn open_at(
        &mut self,
        path: PathBuf,
        focus: bool,
        right: bool,
        arrival: Option<Arrival>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = self
            .documents
            .update(cx, |documents, cx| documents.open(path.clone(), false, cx));
        let going = arrival.as_ref().map(|_| self.history.opening());
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| {
                // A newer jump, Back or Forward came first: this place opens nothing in front of it.
                if let Some(going) = going
                    && !this.history.opened(going)
                {
                    if let Ok(file) = &read {
                        this.forget(file, cx);
                    }
                    return;
                }
                // The split that gets the file. `None`: a new split on the right.
                let active = this.layout.active_split().id;
                let target = if right {
                    this.layout.right_of(active)
                } else {
                    Some(active)
                };
                let found = |this: &Self, cx: &App, same: &dyn Fn(&Tab) -> bool| {
                    let split = this.layout.split(target?)?;
                    split.tabs.iter().find(|tab| same(tab.read(cx))).cloned()
                };
                match read {
                    Ok(file) => {
                        let tab = match found(this, cx, &|tab| tab.file() == Some(&file)) {
                            Some(tab) => tab,
                            None => {
                                let tab = this.new_tab(path.clone(), file, window, cx);
                                this.place_opened(&path, tab.clone(), target, window, cx);
                                tab
                            }
                        };
                        tab.update(cx, |tab, cx| {
                            tab.closing = false;
                            tab.keep(cx);
                        });
                        this.activate(&tab, focus, window, cx);
                        if let Some(arrival) = arrival {
                            this.arrive(&tab, arrival, cx);
                        }
                    }
                    Err(error) => {
                        if let Some(arrival) = &arrival
                            && this.not_arrived(path.clone(), &error.0, arrival.go, window, cx)
                        {
                            return;
                        }
                        let reason: SharedString = error.to_string().into();
                        if let Some(tab) = found(this, cx, &|tab| tab.path() == path) {
                            tab.update(cx, |tab, cx| {
                                tab.set_failed(reason, cx);
                                tab.keep(cx);
                            });
                            this.activate(&tab, focus, window, cx);
                        } else if this.root.is_none() && this.layout.tabs().next().is_none() {
                            // A file from the command line is all that the window shows.
                            let text = format!("Cannot open “{}”: {reason}.", path.display());
                            this.notice = Some(text.into());
                            cx.notify();
                        } else {
                            let tab = cx.new(|cx| Tab::failed(path.clone(), reason, cx));
                            this.place_opened(&path, tab.clone(), target, window, cx);
                            this.activate(&tab, focus, window, cx);
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts the new tab of an open in its split. If the first click of a double click asked for a preview of the
    /// file and its read did not end yet, the tab takes the place of the preview tab.
    fn place_opened(
        &mut self,
        path: &Path,
        tab: Entity<Tab>,
        target: Option<SplitId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.layout.active_split().id;
        let preview = (target == Some(active) && self.preview.wanted.as_deref() == Some(path))
            .then(|| self.preview_tab(cx))
            .flatten();
        match preview {
            Some(old) => {
                self.preview.wanted = None;
                self.replace_tab(&old, tab, window, cx);
            }
            None => self.place(tab, target, window, cx),
        }
    }

    /// Shows a file that the tree selected, by the rules of 3.1. Focus stays where it is.
    pub fn preview(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_tab_of(&path, None, window, cx) {
            self.preview.wanted = None;
            return;
        }
        self.preview.wanted = Some(path);
        if self.preview.reading.is_none() {
            self.read_preview(window, cx);
        }
    }

    /// Reads the file that the preview waits for. The result for a file that is no longer selected goes away, and
    /// the read of the newest file starts.
    fn read_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.preview.wanted.clone() else {
            self.set_loading(None, cx);
            return;
        };
        let name: SharedString = name(&path).into();
        if self.layout.tabs().any(|tab| tab.read(cx).is_loading()) {
            self.set_loading(Some(name), cx);
        } else {
            self.preview.loading = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOADING).await;
                this.update(cx, |this, cx| this.set_loading(Some(name), cx))
                    .ok();
            }));
        }
        let read = self
            .documents
            .update(cx, |documents, cx| documents.open(path.clone(), true, cx));
        self.preview.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| {
                this.preview.reading = None;
                this.preview.loading = None;
                if this.preview.wanted.as_ref() != Some(&path) {
                    if let Ok(file) = &read {
                        this.forget(file, cx);
                    }
                    return this.read_preview(window, cx);
                }
                this.preview.wanted = None;
                this.set_loading(None, cx);
                this.show_preview(path, read, window, cx);
            })
            .ok();
        }));
    }

    /// Rules 3 and 4 of 3.1, or rules 1 and 2 if an open gave the file a tab during the read.
    fn show_preview(
        &mut self,
        path: PathBuf,
        read: Result<Entity<OpenFile>, OpenError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show_tab_of(&path, read.as_ref().ok(), window, cx) {
            return;
        }
        let tab = match read {
            Ok(file) => self.new_tab(path, file, window, cx),
            Err(error) => {
                let reason = error.to_string().into();
                cx.new(|cx| Tab::failed(path, reason, cx))
            }
        };
        tab.update(cx, |tab, cx| tab.set_preview(cx));
        let focus = match self.preview_tab(cx) {
            Some(old) => {
                let focus = old.read(cx).has_focus(window, cx);
                self.replace_tab(&old, tab.clone(), window, cx);
                focus
            }
            None => {
                let id = self.layout.active_split().id;
                self.place(tab.clone(), Some(id), window, cx);
                false
            }
        };
        self.activate(&tab, focus, window, cx);
    }

    /// The preview tab of the active split, which the next file replaces. A preview with unsaved changes stays as a
    /// regular tab: a letter that came during the read wins (5.6, rule 13).
    fn preview_tab(&self, cx: &mut App) -> Option<Entity<Tab>> {
        let old = (self.layout.active_split().tabs.iter())
            .find(|tab| tab.read(cx).is_preview())
            .cloned()?;
        if is_modified(&old, cx) {
            old.update(cx, |old, cx| old.keep(cx));
            return None;
        }
        Some(old)
    }

    /// Puts a new tab in the place of a preview tab. The document of the old tab closes if no view shows it.
    fn replace_tab(
        &mut self,
        old: &Entity<Tab>,
        tab: Entity<Tab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layout.replace(old, tab.clone());
        self.tab_subscriptions.remove(&old.entity_id());
        self.watch_tab(&tab, window, cx);
        if let Some(file) = old.read(cx).file().cloned() {
            self.forget(&file, cx);
        }
    }

    /// Rules 1 and 2 of 3.1: a tab of the file in the active split, else in another split, becomes active in its
    /// split. The active split does not change. Gives `false` without such a tab.
    fn show_tab_of(
        &mut self,
        path: &Path,
        file: Option<&Entity<OpenFile>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let same = |tab: &&Entity<Tab>| {
            let tab = tab.read(cx);
            tab.path() == path || (file.is_some() && tab.file() == file)
        };
        let tab = (self.layout.active_split().tabs.iter().find(same))
            .or_else(|| self.layout.tabs().find(same))
            .cloned();
        let Some(tab) = tab else {
            return false;
        };
        self.layout.show(&tab);
        self.update_title(window, cx);
        cx.notify();
        true
    }

    /// The name and "Loading…" in the preview tab of the active split. `None` takes them away from each tab.
    fn set_loading(&self, name: Option<SharedString>, cx: &mut App) {
        let tabs: Vec<_> = match &name {
            Some(_) => (self.layout.active_split().tabs.iter())
                .find(|tab| tab.read(cx).is_preview())
                .into_iter()
                .cloned()
                .collect(),
            None => self.layout.tabs().cloned().collect(),
        };
        for tab in tabs {
            tab.update(cx, |tab, cx| tab.set_loading(name.clone(), cx));
        }
    }

    /// Closes the document of a preview that went away, if no other view shows it.
    fn forget(&mut self, file: &Entity<OpenFile>, cx: &mut Context<Self>) {
        if self.views(file, cx).next().is_none() {
            self.documents
                .update(cx, |documents, cx| documents.forget(file, cx));
        }
    }

    /// A tab of the file. If another split shows the file, the new view starts with its carets and
    /// scroll.
    fn new_tab(
        &self,
        path: PathBuf,
        file: Entity<OpenFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Tab> {
        let shown = self
            .views(&file, cx)
            .find_map(|tab| tab.read(cx).editor().cloned());
        let editor = match shown {
            Some(editor) => editor.update(cx, |editor, cx| editor.split(window, cx)),
            None => {
                let (buffer, style) = (file.read(cx).buffer().clone(), editor_style(cx));
                cx.new(|cx| Editor::new(buffer, style, window, cx))
            }
        };
        let parts = self.window_parts(cx);
        cx.new(|cx| Tab::new(path, file, editor, parts, window, cx))
    }

    /// Puts a new tab into the split, right of its active tab, or in the place of message B4 of the
    /// same path. Without a split, the tab gets a new split right of the active one.
    fn place(
        &mut self,
        tab: Entity<Tab>,
        target: Option<SplitId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = tab.read(cx).path().to_path_buf();
        match target.and_then(|id| self.layout.split(id)) {
            Some(split) => {
                let id = split.id;
                let failed = split
                    .tabs
                    .iter()
                    .find(|old| old.read(cx).file().is_none() && old.read(cx).path() == path)
                    .cloned();
                if let Some(old) = failed {
                    self.layout.replace(&old, tab.clone());
                    self.tab_subscriptions.remove(&old.entity_id());
                } else {
                    self.layout.insert(id, tab.clone());
                }
            }
            None => {
                let active = self.layout.active_split().id;
                self.layout.add_split(active, Side::Right, tab.clone());
            }
        }
        self.watch_tab(&tab, window, cx);
    }

    fn window_parts(&self, cx: &Context<Self>) -> WindowParts {
        WindowParts {
            questions: self.questions.clone(),
            memory: self.find.clone(),
            documents: self.documents.clone(),
            workspace: cx.entity().downgrade(),
        }
    }

    fn watch_tab(&mut self, tab: &Entity<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let mut subscriptions = vec![
            cx.observe_in(tab, window, |this, _, window, cx| {
                this.file_changed(window, cx)
            }),
            cx.subscribe_in(tab, window, |this, tab, _: &tab::Close, window, cx| {
                close::close_tabs(this, vec![tab.clone()], window, cx)
            }),
            cx.subscribe_in(
                tab,
                window,
                |this, tab, find: &tab::FindUsagesAt, window, cx| {
                    let tab = tab.downgrade();
                    let (file, offset, name) = (find.file.clone(), find.offset, find.name.clone());
                    let focus = window.focused(cx);
                    this.find_window.update(cx, |find, cx| {
                        find.find_usages(tab, &file, offset, name, focus, cx)
                    });
                },
            ),
            cx.subscribe_in(
                tab,
                window,
                |this, tab, open: &tab::OpenPlace, window, cx| {
                    let place = open.0.clone();
                    // The jump leaves the tab that asked. An inactive window gets no focus events.
                    this.here = tab.downgrade();
                    let arrival = Arrival {
                        at: place.at,
                        height: None,
                        go: Go::Jump,
                    };
                    this.go_to(place.path, None, arrival, window, cx);
                },
            ),
        ];
        // Focus in a view makes its tab and its split active (section 4), and records a place of the history.
        if let Some(editor) = tab.read(cx).editor() {
            let focus = editor.read(cx).focus_handle(cx);
            let tab = tab.clone();
            subscriptions.push(cx.on_focus_in(&focus, window, move |this, window, cx| {
                this.entered(&tab, cx);
                if this.layout.activate(&tab) {
                    this.update_title(window, cx);
                    cx.notify();
                }
            }));
        }
        self.follow_edits(tab, cx);
        self.tab_subscriptions
            .insert(tab.entity_id(), subscriptions);
    }

    /// The active tab of the active split.
    pub fn active(&self) -> Option<&Entity<Tab>> {
        self.layout.active()
    }

    pub fn has_tab(&self, tab: &Entity<Tab>) -> bool {
        self.layout.find(tab).is_some()
    }

    pub fn services(&self) -> Option<&Entity<Services>> {
        self.services.as_ref()
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_ref().map(|(root, _)| root.as_path())
    }

    /// The tabs of the file, in all splits.
    fn views<'a>(
        &'a self,
        file: &'a Entity<OpenFile>,
        cx: &'a App,
    ) -> impl Iterator<Item = &'a Entity<Tab>> {
        self.layout
            .tabs()
            .filter(move |tab| tab.read(cx).file() == Some(file))
    }

    /// Another tab shows the file of this one. Then a close of this tab keeps the document and asks
    /// nothing (section 4). A tab that closes too counts: its own close decides about the document.
    pub fn has_other_view(&self, tab: &Entity<Tab>, cx: &App) -> bool {
        let Some(file) = tab.read(cx).file() else {
            return false;
        };
        self.views(file, cx).any(|other| other != tab)
    }

    /// Makes the tab and its split active. A tab from an old frame that is no longer in the window
    /// stays closed.
    pub fn activate(
        &mut self,
        tab: &Entity<Tab>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.layout.activate(tab) {
            return;
        }
        if focus && !tab.update(cx, |tab, cx| tab.focus(window, cx)) {
            self.focus_handle.focus(window, cx);
        }
        self.update_title(window, cx);
        cx.notify();
    }

    /// Activates a tab of the file, for the answers to questions and messages. A tab in the active
    /// split comes first.
    pub fn activate_file(
        &mut self,
        file: &Entity<OpenFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_file = |tab: &&Entity<Tab>| tab.read(cx).file() == Some(file);
        let tab = (self.layout.active_split().tabs.iter().find(is_file))
            .or_else(|| self.layout.tabs().find(is_file))
            .cloned();
        if let Some(tab) = tab {
            self.activate(&tab, true, window, cx);
        }
    }

    /// Removes the tab after its close. The tab that was active before in its split becomes active.
    /// A split without tabs goes away, and the split that was active before becomes active. If the
    /// closed tab had focus, the new active tab gets it.
    pub fn remove_tab(&mut self, tab: &Entity<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let focused = tab.read(cx).has_focus(window, cx);
        self.leave(tab, cx);
        self.layout.remove(tab);
        self.tab_subscriptions.remove(&tab.entity_id());
        if let Some(file) = tab.read(cx).file().cloned() {
            let id = file.entity_id();
            if self.views(&file, cx).next().is_none() && self.cannot_save.remove(&id) {
                window.remove_notification1::<CannotSave>(("n1", id), cx);
            }
        }
        if let Some(active) = self.active().cloned() {
            self.activate(&active, focused, window, cx);
        } else if focused {
            self.focus_handle.focus(window, cx);
        }
        self.file_changed(window, cx);
    }

    /// Removes all tabs of a file that closed.
    pub fn remove_views(
        &mut self,
        file: &Entity<OpenFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let views: Vec<_> = self.views(file, cx).cloned().collect();
        for tab in views {
            self.remove_tab(&tab, window, cx);
        }
    }

    /// Split Right and Split Down: a second view of the document of the tab, in a new split beside
    /// the split of the tab. The new view gets focus.
    pub fn split_tab(
        &mut self,
        tab: &Entity<Tab>,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.layout.find(tab) else {
            return;
        };
        // Message B4 has no document to show twice.
        let (Some(file), Some(editor)) = (tab.read(cx).file(), tab.read(cx).editor()) else {
            return;
        };
        let (path, file, editor) = (
            tab.read(cx).path().to_path_buf(),
            file.clone(),
            editor.clone(),
        );
        let editor = editor.update(cx, |editor, cx| editor.split(window, cx));
        let parts = self.window_parts(cx);
        let new = cx.new(|cx| Tab::new(path, file, editor, parts, window, cx));
        tab.update(cx, |tab, cx| tab.keep(cx));
        self.layout.add_split(id, side, new.clone());
        self.watch_tab(&new, window, cx);
        self.activate(&new, true, window, cx);
    }

    /// A drop of a tab on a row, at the place `ix`. A split shows a file in one tab only, so a drop on
    /// another split with a tab of the same file does nothing.
    pub fn move_tab(
        &mut self,
        tab: &Entity<Tab>,
        to: SplitId,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.layout.find(tab) != Some(to) && self.shows_file_of(to, tab, cx) {
            return;
        }
        tab.update(cx, |tab, cx| tab.keep(cx));
        self.layout.move_tab(tab, to, ix);
        self.activate(tab, true, window, cx);
    }

    /// A drop of a tab on the view of a split: a new split at the edge, or the split itself.
    pub fn move_to_side(
        &mut self,
        tab: &Entity<Tab>,
        beside: SplitId,
        side: Option<Side>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match side {
            Some(side) => self.layout.move_to_side(tab, beside, side),
            None => return self.move_tab(tab, beside, usize::MAX, window, cx),
        }
        tab.update(cx, |tab, cx| tab.keep(cx));
        self.activate(tab, true, window, cx);
    }

    /// The split has a tab of the same file as `tab`.
    fn shows_file_of(&self, id: SplitId, tab: &Entity<Tab>, cx: &App) -> bool {
        let Some(file) = tab.read(cx).file() else {
            return false;
        };
        self.layout.split(id).is_some_and(|split| {
            split
                .tabs
                .iter()
                .any(|other| other.read(cx).file() == Some(file))
        })
    }

    /// Select In ⌥F1 (2.4): shows the Project tool window and focuses it, and selects the row of the file of the
    /// active tab.
    fn select_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tool_window) = self.tool_window.clone() else {
            return;
        };
        self.tool_window_shown = true;
        tool_window
            .read(cx)
            .focus_handle()
            .clone()
            .focus(window, cx);
        if let Some(path) = self.active().map(|tab| tab.read(cx).path().to_path_buf()) {
            tool_window.update(cx, |tool_window, cx| tool_window.reveal(&path, cx));
        }
        cx.notify();
    }

    /// A file outside the root, as a library source, is not in the Project tool window.
    fn outside_root(&self, cx: &App) -> Option<Entity<Tab>> {
        let tab = self.active()?;
        let real = tab.read(cx).file()?.read(cx).real().to_path_buf();
        let root = self.root()?;
        (!real.starts_with(root)).then(|| tab.clone())
    }

    /// New… ⌘N (2.7): the list File, Directory, then the field of the name, for the folder that is selected in the
    /// tree.
    fn new_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) =
            (self.tool_window.as_ref()).and_then(|tool| tool.read(cx).selected_folder())
        else {
            return;
        };
        let field = cx.new(|cx| new_file::NewEntry::new(folder, window, cx));
        let focus = field.read(cx).focus_handle();
        let first = Cell::new(true);
        let id = window.open_dialog(cx, {
            let field = field.clone();
            move |dialog, window, cx| {
                if first.replace(false) {
                    focus.focus(window, cx);
                }
                let (ok, cancel) = (field.clone(), field.clone());
                dialog
                    .title(field.read(cx).title())
                    .w(px(360.))
                    .child(field.clone())
                    .on_ok(move |_, window, cx| {
                        ok.update(cx, |field, cx| field.confirm(window, cx));
                        false
                    })
                    // ⎋, the close button and a click beside the dialog wait for the write.
                    .on_cancel(move |_, _, cx| !cancel.read(cx).busy())
            }
        });
        // By its ID: another dialog can be on top by then.
        cx.subscribe_in(
            &field,
            window,
            move |this, _, created: &new_file::Created, window, cx| {
                window.close_dialog_by_id(id, cx);
                this.created(created, window, cx);
            },
        )
        .detach();
    }

    /// After New…: the tree lists the folders of the path again and selects the row. A new file opens in the active
    /// split; a new folder opens no tab. The watcher reports the path later; its listing gives the same row, and its
    /// check finds the content that the open read.
    fn created(
        &mut self,
        created: &new_file::Created,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = created.path.clone();
        if let Some(tool_window) = &self.tool_window {
            let new = path
                .ancestors()
                .take_while(|new| new.starts_with(&created.folder) && *new != created.folder)
                .map(Path::to_path_buf)
                .collect();
            tool_window.update(cx, |tool_window, cx| {
                tool_window.changed(&Change::Paths(new), cx);
                tool_window.reveal(&path, cx);
            });
        }
        if created.kind == Kind::File {
            self.open(path, true, false, None, window, cx);
        }
    }

    /// ⌘W: closes the active tab, also when the focus is in a tool window.
    fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active().cloned() {
            close::close_tabs(self, vec![tab], window, cx);
        }
    }

    /// Close Other Tabs and Close All Tabs: the tabs of the active split, as the tab menu does for its tab.
    fn close_in_split(&mut self, others: bool, window: &mut Window, cx: &mut Context<Self>) {
        let split = self.layout.active_split();
        let active = split.active();
        let tabs: Vec<_> = (split.tabs.iter())
            .filter(|&tab| !others || Some(tab) != active)
            .cloned()
            .collect();
        close::close_tabs(self, tabs, window, cx);
    }

    /// ⌃→ and ⌃←: the next tab in the row of the active split, around the end.
    fn select_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let split = self.layout.active_split();
        let Some(ix) = split.active().and_then(|active| split.position(active)) else {
            return;
        };
        let len = split.tabs.len() as isize;
        let tab = split.tabs[(ix as isize + step).rem_euclid(len) as usize].clone();
        self.activate(&tab, true, window, cx);
    }

    /// ⌥⇥ and ⌥⇧⇥: the active tab of the next split gets focus.
    fn select_split(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.layout.next_split(step);
        let tab = self
            .layout
            .split(id)
            .and_then(|split| split.active())
            .cloned();
        if let Some(tab) = tab {
            self.activate(&tab, true, window, cx);
        }
    }

    /// Split Right and Split Down of the Window menu: the active tab.
    fn split_active(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active().cloned() {
            self.split_tab(&tab, side, window, cx);
        }
    }

    /// A file or a tab changed: the marks, the dots of the close button and of the tree, message N1.
    fn file_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A preview tab with unsaved changes stays (3.1).
        let edited: Vec<_> = (self.layout.tabs())
            .filter(|tab| tab.read(cx).is_preview() && is_modified(tab, cx))
            .cloned()
            .collect();
        for tab in edited {
            tab.update(cx, |tab, cx| tab.keep(cx));
        }
        let files = self.documents.read(cx).files().to_vec();
        let unsaved: Vec<_> = (files.iter())
            .filter(|file| file.read(cx).state(cx).modified)
            .map(|file| file.read(cx).real().to_path_buf())
            .collect();
        window.set_window_edited(!unsaved.is_empty());
        if let Some(tool_window) = &self.tool_window {
            tool_window.update(cx, |tool_window, cx| tool_window.set_unsaved(unsaved, cx));
        }
        for file in files {
            let id = file.entity_id();
            let Some(error) = file.read(cx).state(cx).save_error else {
                if self.cannot_save.remove(&id) {
                    window.remove_notification1::<CannotSave>(("n1", id), cx);
                }
                continue;
            };
            // N1 shows once, until a save of the file works or the person saves it again.
            if !self.cannot_save.insert(id) {
                continue;
            }
            let name = file.read(cx).name();
            let this = cx.entity().downgrade();
            let note = Notification::error(format!("{error}. Your changes are still in Verstack."))
                .title(format!("Cannot save “{name}”"))
                .id1::<CannotSave>(("n1", id))
                .placement(MESSAGES)
                .autohide(false)
                .action(move |_, _, _| {
                    let (this, file) = (this.clone(), file.clone());
                    Button::new("try-again")
                        .label("Try Again")
                        .on_click(move |_, window, cx| {
                            this.update(cx, |this, cx| this.try_again(&file, window, cx))
                                .ok();
                        })
                });
            window.push_notification(note, cx);
        }
        cx.notify();
    }

    /// Try Again of message N1.
    fn try_again(&mut self, file: &Entity<OpenFile>, window: &mut Window, cx: &mut Context<Self>) {
        // A save of a closed file would write the text that the person chose to lose.
        if !self.documents.read(cx).files().contains(file) {
            return;
        }
        let id = file.entity_id();
        self.cannot_save.remove(&id);
        window.remove_notification1::<CannotSave>(("n1", id), cx);
        let save = self.documents.update(cx, |documents, cx| {
            documents.save(std::slice::from_ref(file), cx)
        });
        cx.spawn_in(window, async move |this, cx| {
            save.await;
            this.update_in(cx, |this, window, cx| this.file_changed(window, cx))
                .ok();
        })
        .detach();
    }

    /// Save ⌘S: saves the document of the active tab.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.active().and_then(|tab| tab.read(cx).file().cloned()) {
            self.save_files(vec![file], window, cx);
        }
    }

    /// Save All ⌥⌘S: saves all documents of the window, also the ones without a tab.
    fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.documents.read(cx).files().to_vec();
        self.save_files(files, window, cx);
    }

    /// Message N2 names the files that a change on disk blocks, and N1 shows again for the files that cannot be
    /// saved.
    fn save_files(
        &mut self,
        files: Vec<Entity<OpenFile>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for file in &files {
            if self.cannot_save.remove(&file.entity_id()) {
                window.remove_notification1::<CannotSave>(("n1", file.entity_id()), cx);
            }
        }
        window.remove_notification::<NotSaved>(cx);
        let save = self
            .documents
            .update(cx, |documents, cx| documents.save(&files, cx));
        cx.spawn_in(window, async move |this, cx| {
            let unsaved = save.await;
            this.update_in(cx, |this, window, cx| {
                this.file_changed(window, cx);
                this.not_saved(unsaved, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Message N2.
    fn not_saved(&self, unsaved: Vec<Unsaved>, window: &mut Window, cx: &mut Context<Self>) {
        let skipped: Vec<_> = unsaved
            .into_iter()
            .filter_map(|unsaved| {
                let name = unsaved.file.read(cx).name();
                let why = match unsaved.reason {
                    Reason::Conflict => format!("“{name}” changed on disk"),
                    Reason::Deleted => format!("“{name}” was deleted on disk"),
                    Reason::ReadOnly => format!("“{name}” is read-only"),
                    Reason::Unreadable(_) => {
                        format!("“{name}” changed on disk, and Verstack cannot read it")
                    }
                    // N1 tells about these, and a letter typed during the save waits for the next save.
                    Reason::CannotSave(_) | Reason::Modified => return None,
                };
                Some((unsaved.file, why))
            })
            .collect();
        let Some((first, _)) = skipped.first() else {
            return;
        };
        let files = match skipped.len() {
            1 => "1 file".to_owned(),
            files => format!("{files} files"),
        };
        let reasons: Vec<_> = skipped.iter().map(|(_, why)| why.as_str()).collect();
        let text = format!("Verstack did not save {files}: {}.", reasons.join(", "));
        let (this, first) = (cx.entity().downgrade(), first.clone());
        let note = Notification::warning(text)
            .id::<NotSaved>()
            .placement(MESSAGES)
            .on_click(move |_, window, cx| {
                this.update(cx, |this, cx| this.activate_file(&first, window, cx))
                    .ok();
            });
        window.push_notification(note, cx);
    }

    /// "‹project› – ‹file of the active tab›" (section 1).
    fn update_title(&self, window: &mut Window, cx: &App) {
        let project = self.root.as_ref().map(|(root, _)| name(root));
        let file = self.active().map(|tab| tab.read(cx).name());
        let title = match (project, file) {
            (Some(project), Some(file)) => format!("{project} – {file}"),
            (Some(name), None) | (None, Some(name)) => name,
            (None, None) => "Verstack".into(),
        };
        window.set_window_title(&title);
    }

    /// The view of the active tab, or the window if no tab has a view.
    pub fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        let focused = self
            .active()
            .cloned()
            .is_some_and(|tab| tab.update(cx, |tab, cx| tab.focus(window, cx)));
        if !focused {
            self.focus_handle.focus(window, cx);
        }
    }

    /// The focus handle of a tool window, and whether it is shown. `None` without the tool window.
    fn tool(&self, tool: Tool, cx: &App) -> Option<(FocusHandle, bool)> {
        match tool {
            Tool::Project => (self.tool_window.as_ref()).map(|window| {
                (
                    window.read(cx).focus_handle().clone(),
                    self.tool_window_shown,
                )
            }),
            Tool::Problems => Some((
                self.problems.read(cx).focus_handle().clone(),
                self.bottom == Some(tool),
            )),
            Tool::Find => Some((
                self.find_window.read(cx).focus_handle().clone(),
                self.bottom == Some(tool),
            )),
        }
    }

    /// A tool window at the bottom hides the other one.
    fn set_shown(&mut self, tool: Tool, shown: bool) {
        match tool {
            Tool::Project => self.tool_window_shown = shown,
            _ if shown => self.bottom = Some(tool),
            _ if self.bottom == Some(tool) => self.bottom = None,
            _ => {}
        }
    }

    /// ⌘1, ⌘3 and ⌘6 (2.1): a hidden tool window shows and gets focus; a tool window without focus
    /// gets it; a focused one hides, and the editor gets focus.
    fn activate_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((focus, shown)) = self.tool(tool, cx) else {
            return;
        };
        if shown && focus.contains_focused(window, cx) {
            self.set_shown(tool, false);
            self.focus_editor(window, cx);
        } else {
            self.set_shown(tool, true);
            self.last_tool = tool;
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// F12: the tool window that was shown last.
    fn jump_to_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((focus, _)) = self.tool(self.last_tool, cx) {
            self.set_shown(self.last_tool, true);
            focus.focus(window, cx);
            cx.notify();
        }
    }

    /// ⇧⎋: the tool window with focus hides.
    fn hide_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for tool in [Tool::Project, Tool::Problems, Tool::Find] {
            if let Some((focus, _)) = self.tool(tool, cx)
                && focus.contains_focused(window, cx)
            {
                self.set_shown(tool, false);
            }
        }
        self.focus_editor(window, cx);
        cx.notify();
    }

    /// A click on the sign of the editor: the Problems tool window on the tab File.
    fn show_file_problems(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.problems
            .update(cx, |problems, cx| problems.show(Which::File, cx));
        self.set_shown(Tool::Problems, true);
        self.last_tool = Tool::Problems;
        self.problems
            .read(cx)
            .focus_handle()
            .clone()
            .focus(window, cx);
        cx.notify();
    }

    fn render_editor_area(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.active().is_none() {
            let theme = Theme::global(cx);
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted_foreground)
                .when(self.root.is_some(), |area| {
                    area.child("No file is open. Select a file in the Project tool window (⌘1).")
                })
                .into_any_element();
        }
        // Two views of one file count as one name.
        let mut paths: Vec<&Path> = self.layout.tabs().map(|tab| tab.read(cx).path()).collect();
        paths.sort();
        paths.dedup();
        let folders = folders(&paths, self.root());
        let folders: HashMap<PathBuf, String> = paths
            .iter()
            .zip(folders)
            .filter_map(|(path, folder)| Some((path.to_path_buf(), folder?)))
            .collect();
        self.render_node(self.layout.root(), &folders, cx)
    }

    /// Splits side by side or one above the other. The id of a group changes with its splits, so
    /// new splits share the space equally (section 4).
    fn render_node(
        &self,
        node: &Node<Entity<Tab>>,
        folders: &HashMap<PathBuf, String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (axis, nodes) = match node {
            Node::Split(split) => return split::render(self, split, folders, cx),
            Node::Group(axis, nodes) => (*axis, nodes),
        };
        let mut ids = Vec::new();
        collect_ids(node, &mut ids);
        let id = ElementId::Name(format!("splits-{axis:?}-{ids:?}").into());
        let group = match axis {
            Axis::Horizontal => h_resizable(id),
            Axis::Vertical => v_resizable(id),
        };
        let panels: Vec<_> = nodes
            .iter()
            .map(|node| resizable_panel().child(self.render_node(node, folders, cx)))
            .collect();
        group.children(panels).into_any_element()
    }
}

fn collect_ids(node: &Node<Entity<Tab>>, ids: &mut Vec<SplitId>) {
    match node {
        Node::Split(split) => ids.push(split.id),
        Node::Group(_, nodes) => nodes.iter().for_each(|node| collect_ids(node, ids)),
    }
}

/// Starts Verstack again with the folder, as a process of its own (section 1). The child has its own process group,
/// so ⌃C in the terminal of the parent does not end it, and it lives on when the parent quits. A thread waits for its
/// end, so it does not stay a zombie while the parent runs.
///
/// Call it on the UI thread. The child gets the signal mask of the calling thread, and the background threads of GPUI
/// block signals: a child started there ignores SIGTERM. The start takes about 1 ms.
fn new_process(folder: &Path) -> io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg(folder)
        .stdin(Stdio::null())
        // The driver of GPUI Kit, for tests of the parent, would read the closed input and quit at once.
        .env_remove("GPUI_KIT_DRIVER")
        .process_group(0)
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The device and the inode of a folder, or `None` if it is not there.
fn folder_id(path: &std::path::Path) -> Option<FolderId> {
    let meta = fs::metadata(path).ok().filter(|meta| meta.is_dir())?;
    Some((meta.dev(), meta.ino()))
}

/// The editor colours and font from the theme of the kit.
fn editor_style(cx: &App) -> EditorStyle {
    let theme = Theme::global(cx);
    let editor = &theme.highlight_theme.style;
    let font_size = theme.mono_font_size;
    let colors = theme::colors();
    EditorStyle {
        background: editor.editor_background.unwrap_or(theme.background),
        text: editor.editor_foreground.unwrap_or(theme.foreground),
        selection: theme.selection,
        current_line: editor.editor_active_line.unwrap_or(theme.secondary),
        gutter: editor
            .editor_gutter_background
            .or(editor.editor_background)
            .unwrap_or(theme.background),
        line_number: editor.editor_line_number.unwrap_or(theme.muted_foreground),
        current_line_number: editor.editor_active_line_number.unwrap_or(theme.foreground),
        caret: theme.caret,
        matching_bracket: colors.matching_bracket,
        scrollbar: theme.scrollbar_thumb,
        // With the alpha of the thumb at rest, so that the code under the box stays readable.
        minimap_box_hover: theme.scrollbar_thumb_hover.alpha(theme.scrollbar_thumb.a),
        border: theme.border,
        find_match: colors.find_match,
        find_current: colors.find_current,
        find_current_border: colors.find_current_border,
        find_scope: colors.find_scope,
        usage_read: colors.usage_read,
        usage_write: colors.usage_write,
        usage_border: colors.usage_border,
        usage_read_mark: colors.usage_read_mark,
        usage_write_mark: colors.usage_write_mark,
        error: colors.error,
        warning: colors.warning,
        weak_warning: colors.weak_warning,
        link: theme.link,
        highlights: theme::highlights(cx),
        font: font(theme.mono_font_family.clone()),
        font_size,
        line_height: px((f32::from(font_size) * 1.5).round()),
    }
}

/// The button Open… of an empty window and of the tool window without a project (section 1).
pub fn open_button() -> Button {
    Button::new("open")
        .label("Open…")
        .on_click(|_, window, cx| window.dispatch_action(Box::new(Open), cx))
}

/// The document of the tab has unsaved changes.
fn is_modified(tab: &Entity<Tab>, cx: &App) -> bool {
    (tab.read(cx).file()).is_some_and(|file| file.read(cx).state(cx).modified)
}

/// The file name, or the path if it has none.
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// For each path with a name that another path also has: the shortest end of its folder path that
/// no such path has. A file in the root folder shows the name of the root folder (section 3).
fn folders(paths: &[&Path], root: Option<&Path>) -> Vec<Option<String>> {
    let folder = |path: &Path| -> Vec<String> {
        let parent = path.parent().unwrap_or(Path::new(""));
        let (base, rest) = match root.and_then(|root| Some((root, parent.strip_prefix(root).ok()?)))
        {
            Some((root, rest)) => (root.file_name(), rest),
            None => (None, parent),
        };
        let rest = rest.components().filter_map(|part| match part {
            Component::Normal(part) => Some(part),
            _ => None,
        });
        base.into_iter()
            .chain(rest)
            .map(|part| part.to_string_lossy().into_owned())
            .collect()
    };
    let folders: Vec<_> = paths.iter().map(|path| folder(path)).collect();
    let end =
        |folder: &[String], parts: usize| folder[folder.len().saturating_sub(parts)..].join("/");
    (0..paths.len())
        .map(|i| {
            let others: Vec<_> = (0..paths.len())
                .filter(|&j| j != i && paths[j].file_name() == paths[i].file_name())
                .collect();
            if others.is_empty() {
                return None;
            }
            let mine = &folders[i];
            let parts = (1..=mine.len())
                .find(|&parts| {
                    others
                        .iter()
                        .all(|&j| end(&folders[j], parts) != end(mine, parts))
                })
                .unwrap_or(mine.len());
            Some(end(mine, parts))
        })
        .collect()
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Section 2.5 of `docs/specs/actions.md`: a handler only while its action can run, so that the menu and Find
        // Action show it grey. A key before the next frame still finds the old handler, so each one checks again.
        let split = self.layout.active_split();
        let has_tab = split.active().is_some();
        let tabs = split.tabs.len();
        let splits = self.layout.splits().len();
        let root = v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .when(has_tab, |root| {
                root.on_action(
                    cx.listener(|this, _: &CloseTab, window, cx| this.close_active(window, cx)),
                )
                .on_action(cx.listener(|this, _: &CloseAllTabs, window, cx| {
                    this.close_in_split(false, window, cx)
                }))
                .on_action(cx.listener(|this, _: &SplitRight, window, cx| {
                    this.split_active(Side::Right, window, cx)
                }))
                .on_action(cx.listener(|this, _: &SplitDown, window, cx| {
                    this.split_active(Side::Bottom, window, cx)
                }))
                .on_action(cx.listener(
                    |this, _: &SelectIn, window, cx| match this.outside_root(cx) {
                        Some(tab) => tab.update(cx, |tab, cx| {
                            tab.hint("The file is outside the project.", cx)
                        }),
                        None => this.select_in(window, cx),
                    },
                ))
            })
            .when(tabs > 1, |root| {
                root.on_action(cx.listener(|this, _: &CloseOtherTabs, window, cx| {
                    this.close_in_split(true, window, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &SelectNextTab, window, cx| {
                        this.select_tab(1, window, cx)
                    }),
                )
                .on_action(cx.listener(
                    |this, _: &SelectPreviousTab, window, cx| this.select_tab(-1, window, cx),
                ))
            })
            .when(self.history.can_back(), |root| {
                root.on_action(
                    cx.listener(|this, _: &Back, window, cx| this.step(true, window, cx)),
                )
                .on_mouse_down(
                    MouseButton::Navigate(NavigationDirection::Back),
                    cx.listener(|this, _, window, cx| this.step(true, window, cx)),
                )
            })
            .when(self.history.can_forward(), |root| {
                root.on_action(
                    cx.listener(|this, _: &Forward, window, cx| this.step(false, window, cx)),
                )
                .on_mouse_down(
                    MouseButton::Navigate(NavigationDirection::Forward),
                    cx.listener(|this, _, window, cx| this.step(false, window, cx)),
                )
            })
            .when(splits > 1, |root| {
                root.on_action(cx.listener(|this, _: &NextSplitter, window, cx| {
                    this.select_split(1, window, cx)
                }))
                .on_action(cx.listener(
                    |this, _: &PreviousSplitter, window, cx| this.select_split(-1, window, cx),
                ))
            })
            // With one split the two actions above have no handler, and GPUI gives the key to the input system of
            // macOS. Its key bindings have no command for ⇧⌥⇥, so a typed character is possible. Only keys that no
            // handler took come here.
            .on_key_down(|event, _, cx| {
                let keys = &event.keystroke;
                if keys.key == "tab" && keys.modifiers.alt && !keys.modifiers.control {
                    cx.stop_propagation();
                }
            })
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                close::close_window(this, Ending::Window, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Save, window, cx| this.save(window, cx)))
            .on_action(cx.listener(|this, _: &SaveAll, window, cx| this.save_all(window, cx)))
            .on_action(
                cx.listener(|this, _: &FindAction, window, cx| find_action::open(this, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ActivateProjectToolWindow, window, cx| {
                    this.activate_tool(Tool::Project, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &ActivateProblemsToolWindow, window, cx| {
                    this.activate_tool(Tool::Problems, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ActivateFindToolWindow, window, cx| {
                this.activate_tool(Tool::Find, window, cx)
            }))
            .when(self.find_window.read(cx).has_results(), |root| {
                root.on_action(cx.listener(|this, _: &NextOccurrence, _, cx| {
                    this.find_window
                        .update(cx, |find, cx| find.occurrence(true, cx))
                }))
                .on_action(cx.listener(|this, _: &PreviousOccurrence, _, cx| {
                    this.find_window
                        .update(cx, |find, cx| find.occurrence(false, cx))
                }))
            })
            .on_action(cx.listener(|this, _: &ShowFileProblems, window, cx| {
                this.show_file_problems(window, cx)
            }))
            .on_action(cx.listener(|this, _: &JumpToLastToolWindow, window, cx| {
                this.jump_to_tool_window(window, cx)
            }))
            .on_action(cx.listener(|this, _: &HideActiveToolWindow, window, cx| {
                this.hide_tool_window(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &FocusEditor, window, cx| this.focus_editor(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Open, window, cx| this.choose_folder(window, cx)))
            .on_action(cx.listener(|this, _: &New, window, cx| this.new_entry(window, cx)))
            // ⌥⌘Y (5.2): the same work as a report of the watcher that lost events.
            .on_action(cx.listener(|this, _: &ReloadAllFromDisk, _, cx| {
                this.changed(Change::Everything, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowLog, window, cx| this.show_log(window, cx)))
            .on_action(cx.listener(|this, _: &TrustProject, _, cx| this.trust_project(cx)))
            .on_action(
                cx.listener(|this, _: &CompareTextWithRustAnalyzer, window, cx| {
                    this.compare_text(window, cx)
                }),
            );
        if let Some(notice) = &self.notice {
            return root.child(
                Empty::new()
                    .header(EmptyHeader::new().title(EmptyTitle::new().child(notice.clone())))
                    .content(EmptyContent::new().child(open_button())),
            );
        }
        let Some(tool_window) = &self.tool_window else {
            return root;
        };
        if self.bottom.is_some() && self.bottom_split.is_none() {
            // Section 5 of diagnostics.md: 30% of the height.
            let height = window.viewport_size().height * 0.3;
            self.bottom_split = Some(cx.new(|cx| {
                let mut state = ResizableState::default();
                state.insert_panel(None, None, cx);
                state.insert_panel(Some(height), None, cx);
                state
            }));
        }
        let mut bottom_split = v_resizable("editor-and-bottom");
        if let Some(state) = &self.bottom_split {
            bottom_split = bottom_split.with_state(state);
        }
        let bottom = match self.bottom {
            Some(Tool::Find) => self.find_window.clone().into_any_element(),
            _ => self.problems.clone().into_any_element(),
        };
        let status_bar =
            (self.services.as_ref()).and_then(|services| status_bar::render(services, cx));
        root.child(
            div().flex_1().min_h_0().child(
                h_resizable("workspace")
                    .child(
                        resizable_panel()
                            .size(px(280.))
                            .fixed()
                            .visible(self.tool_window_shown)
                            .child(tool_window.clone()),
                    )
                    .child(
                        resizable_panel().child(
                            bottom_split
                                .child(resizable_panel().child(self.render_editor_area(cx)))
                                .child(
                                    // The state has the height; `fixed` needs a size to work.
                                    resizable_panel()
                                        .size(px(240.))
                                        .fixed()
                                        .visible(self.bottom.is_some())
                                        .child(bottom),
                                ),
                        ),
                    ),
            ),
        )
        .children(status_bar)
    }
}

#[cfg(test)]
mod tests;

pub use places::{Arrival, Go};
