//! The window: the Project tool window, the tab row and the editor area. Sections 1 and 3 of
//! `docs/specs/window.md`.

use std::{
    collections::{HashMap, HashSet},
    fs,
    os::unix::fs::MetadataExt as _,
    path::{Component, Path, PathBuf},
};

use futures::{StreamExt as _, channel::mpsc, future::Shared};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyHeader, EmptyTitle};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::tab::{Tab as TabItem, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{IconName, Sizable as _, Theme, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::EditorStyle;
use verstack_project::Change;
use verstack_syntax::Highlight;

use crate::close::{self, Ending, Questions};
use crate::documents::{Documents, OpenFile, Reason, Unsaved, reason};
use crate::tab::{self, Tab};
use crate::tool_window::{self, ToolWindow};

gpui_kit::actions!(
    verstack,
    [
        Quit,
        CloseTab,
        CloseWindow,
        SelectNextTab,
        SelectPreviousTab,
        SaveAll,
        ActivateProjectToolWindow,
        JumpToLastToolWindow,
        HideActiveToolWindow,
        FocusEditor
    ]
);

/// What the command line asks for.
pub enum Start {
    Empty,
    Path(PathBuf),
    /// More than one path.
    Many,
}

impl Start {
    /// `verstack [--split] [path]`. `--split` shows a file in two views until Split Right exists.
    pub fn from_args(args: impl Iterator<Item = std::ffi::OsString>) -> (Self, bool) {
        let mut split = false;
        let mut paths = Vec::new();
        for arg in args {
            if arg == "--split" {
                split = true;
            } else {
                paths.push(PathBuf::from(arg));
            }
        }
        let start = match paths.len() {
            0 => Start::Empty,
            1 => Start::Path(paths.remove(0)),
            _ => Start::Many,
        };
        (start, split)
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

pub struct Workspace {
    focus_handle: FocusHandle,
    pub documents: Entity<Documents>,
    pub questions: Questions,
    /// The close of the window while it runs.
    pub closing: Option<Shared<Task<bool>>>,
    /// The window shows only this text: an empty start, or a path that cannot open.
    notice: Option<SharedString>,
    /// `None` until the start path is known, and in an empty window.
    tool_window: Option<Entity<ToolWindow>>,
    tool_window_shown: bool,
    /// The real path of the project folder, and its identity when the watch started.
    root: Option<(PathBuf, Option<FolderId>)>,
    /// The tabs in the order of the tab row.
    tabs: Vec<Entity<Tab>>,
    /// The tabs in the order of activation. The last one is active.
    history: Vec<Entity<Tab>>,
    tab_scroll: ScrollHandle,
    /// The subscriptions to each tab.
    tab_subscriptions: HashMap<EntityId, [Subscription; 2]>,
    /// The files that show message N1 now.
    cannot_save: HashSet<EntityId>,
    split: bool,
    /// Holds the watcher of the project folder.
    _watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(start: Start, split: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Actions go up from the focused element. Without focus they reach only the root of the
        // window, and the handlers of this view do not run.
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Theme::sync_system_appearance(Some(window), cx);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, window, cx| {
                Theme::sync_system_appearance(Some(window), cx);
            }),
            // Each change of the theme, also one that does not come from the system, gives the
            // editors new colours.
            cx.observe_global::<Theme>(|this, cx| {
                let style = editor_style(cx);
                for tab in &this.tabs {
                    tab.update(cx, |tab, cx| tab.set_style(&style, cx));
                }
            }),
            // Section 5.2: save when the window stops being active, check when it becomes active.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.documents
                        .update(cx, |documents, cx| documents.check_all(cx));
                    if this.root.is_some() {
                        this.check_root(cx);
                    }
                } else {
                    this.documents
                        .update(cx, |documents, cx| documents.save_all(cx))
                        .detach();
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

        let mut this = Self {
            focus_handle,
            documents: cx.new(|_| Documents::default()),
            questions: Questions::default(),
            closing: None,
            notice: None,
            tool_window: None,
            tool_window_shown: true,
            root: None,
            tabs: Vec::new(),
            history: Vec::new(),
            tab_scroll: ScrollHandle::new(),
            tab_subscriptions: HashMap::new(),
            cannot_save: HashSet::new(),
            split,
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
        let folder = cx.background_spawn({
            let path = path.clone();
            async move {
                let real = fs::canonicalize(&path)?;
                Ok(fs::metadata(&real)?.is_dir().then_some(real))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder: std::io::Result<Option<PathBuf>> = folder.await;
            this.update_in(cx, |this, window, cx| {
                match folder {
                    Ok(Some(root)) => {
                        let tool_window = cx.new(|cx| ToolWindow::new(Some(root.clone()), cx));
                        this.set_tool_window(tool_window.clone(), window, cx);
                        tool_window
                            .read(cx)
                            .focus_handle()
                            .clone()
                            .focus(window, cx);
                        this.root = Some((root, None));
                        this.watch(cx);
                    }
                    Ok(None) => {
                        let tool_window = cx.new(|cx| ToolWindow::new(None, cx));
                        this.set_tool_window(tool_window, window, cx);
                        this.open(path, true, window, cx);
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
                this.open(open.path.clone(), open.focus, window, cx)
            },
        );
        self._subscriptions.push(open);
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
        self.documents
            .update(cx, |documents, cx| documents.changed(change, cx));
        if everything {
            self.check_root(cx);
        }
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

    /// Reads the file in the background, then shows it in its tab, or in a new tab right of the
    /// active one. An open of a file whose tab closes stops the close (section 5.4, case 9).
    pub fn open(
        &mut self,
        path: PathBuf,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = self
            .documents
            .update(cx, |documents, cx| documents.open(path.clone(), cx));
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| match read {
                Ok(file) => {
                    let found = this
                        .tabs
                        .iter()
                        .find(|tab| tab.read(cx).file() == Some(&file))
                        .cloned();
                    let tab = found.unwrap_or_else(|| {
                        let (views, style) = (if this.split { 2 } else { 1 }, editor_style(cx));
                        let questions = this.questions.clone();
                        let tab =
                            cx.new(|cx| Tab::new(path, file, views, style, questions, window, cx));
                        this.add_tab(tab.clone(), window, cx);
                        tab
                    });
                    tab.update(cx, |tab, _| tab.closing = false);
                    this.activate(&tab, focus, window, cx);
                }
                Err(error) => {
                    let found = this
                        .tabs
                        .iter()
                        .find(|tab| tab.read(cx).path() == path)
                        .cloned();
                    let reason: SharedString = error.to_string().into();
                    if let Some(tab) = found {
                        tab.update(cx, |tab, cx| tab.set_failed(reason, cx));
                        this.activate(&tab, focus, window, cx);
                    } else if this.root.is_none() && this.tabs.is_empty() {
                        // A file from the command line is all that the window shows.
                        let text = format!("Cannot open “{}”: {reason}.", path.display());
                        this.notice = Some(text.into());
                        cx.notify();
                    } else {
                        let tab = cx.new(|_| Tab::failed(path, reason));
                        this.add_tab(tab.clone(), window, cx);
                        this.activate(&tab, focus, window, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts a new tab right of the active one. A file that opens now takes the place of its message
    /// B4.
    fn add_tab(&mut self, tab: Entity<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let path = tab.read(cx).path();
        let failed = self
            .tabs
            .iter()
            .position(|old| old.read(cx).file().is_none() && old.read(cx).path() == path);
        if let Some(ix) = failed {
            let old = std::mem::replace(&mut self.tabs[ix], tab.clone());
            self.history.retain(|tab| *tab != old);
            self.tab_subscriptions.remove(&old.entity_id());
        } else {
            let ix = self
                .active()
                .and_then(|active| self.tabs.iter().position(|tab| tab == active))
                .map_or(self.tabs.len(), |ix| ix + 1);
            self.tabs.insert(ix, tab.clone());
        }
        let subscriptions = [
            cx.observe_in(&tab, window, |this, _, window, cx| {
                this.file_changed(window, cx)
            }),
            cx.subscribe_in(&tab, window, |this, tab, _: &tab::Close, window, cx| {
                close::close_tabs(this, vec![tab.clone()], window, cx)
            }),
        ];
        self.tab_subscriptions
            .insert(tab.entity_id(), subscriptions);
    }

    fn active(&self) -> Option<&Entity<Tab>> {
        self.history.last()
    }

    pub fn has_tab(&self, tab: &Entity<Tab>) -> bool {
        self.tabs.contains(tab)
    }

    /// Makes the tab active. A tab from an old frame that is no longer in the window stays closed.
    fn activate(
        &mut self,
        tab: &Entity<Tab>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_tab(tab) {
            return;
        }
        self.history.retain(|old| old != tab);
        self.history.push(tab.clone());
        if let Some(ix) = self.tabs.iter().position(|old| old == tab) {
            self.tab_scroll.scroll_to_item(ix);
        }
        if focus && !tab.update(cx, |tab, cx| tab.focus(window, cx)) {
            self.focus_handle.focus(window, cx);
        }
        self.update_title(window, cx);
        cx.notify();
    }

    /// Activates the tab of the file, for the answers to questions and messages.
    pub fn activate_file(
        &mut self,
        file: &Entity<OpenFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self
            .tabs
            .iter()
            .find(|tab| tab.read(cx).file() == Some(file))
            .cloned();
        if let Some(tab) = tab {
            self.activate(&tab, true, window, cx);
        }
    }

    /// Removes the tab after its close. The tab that was active before becomes active. If the
    /// closed tab had focus, that tab gets it.
    pub fn remove_tab(&mut self, tab: &Entity<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let focused = tab.read(cx).has_focus(window, cx);
        self.tabs.retain(|old| old != tab);
        self.history.retain(|old| old != tab);
        self.tab_subscriptions.remove(&tab.entity_id());
        if let Some(file) = tab.read(cx).file() {
            let id = file.entity_id();
            if self.cannot_save.remove(&id) {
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

    /// Drag to reorder. The kit gives the index from the start of the drag, and a tab can close
    /// during the drag.
    fn reorder(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to.min(self.tabs.len()), tab);
        cx.notify();
    }

    /// ⌘W: closes the active tab, also when the focus is in a tool window.
    fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active().cloned() {
            close::close_tabs(self, vec![tab], window, cx);
        }
    }

    /// ⌃→ and ⌃←: the next tab in the row, around the end.
    fn select_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self
            .active()
            .and_then(|active| self.tabs.iter().position(|tab| tab == active))
        else {
            return;
        };
        let len = self.tabs.len() as isize;
        let tab = self.tabs[(ix as isize + step).rem_euclid(len) as usize].clone();
        self.activate(&tab, true, window, cx);
    }

    /// A file or a tab changed: the marks, the dot of the close button, message N1.
    fn file_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let files: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|tab| tab.read(cx).file().cloned())
            .collect();
        let edited = files.iter().any(|file| file.read(cx).state(cx).modified);
        window.set_window_edited(edited);
        for file in files {
            let id = file.entity_id();
            let Some(error) = file.read(cx).state(cx).save_error else {
                if self.cannot_save.remove(&id) {
                    window.remove_notification1::<CannotSave>(("n1", id), cx);
                }
                continue;
            };
            // N1 shows once, until a save of the file works or the person presses ⌘S.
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

    /// ⌘S: saves all documents. Message N2 names the files that a change on disk blocks, and N1
    /// shows again for the files that cannot be saved.
    fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for id in self.cannot_save.drain() {
            window.remove_notification1::<CannotSave>(("n1", id), cx);
        }
        window.remove_notification::<NotSaved>(cx);
        let save = self
            .documents
            .update(cx, |documents, cx| documents.save_all(cx));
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
                    // N1 tells about these, and a typed letter goes with the next save.
                    Reason::CannotSave(_) | Reason::ChangedDuringSave => return None,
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
    fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        let focused = self
            .active()
            .cloned()
            .is_some_and(|tab| tab.update(cx, |tab, cx| tab.focus(window, cx)));
        if !focused {
            self.focus_handle.focus(window, cx);
        }
    }

    /// ⌘1 (2.1): a hidden tool window shows and gets focus; a tool window without focus gets it; a
    /// focused one hides, and the editor gets focus.
    fn activate_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tool_window) = &self.tool_window else {
            return;
        };
        let focus = tool_window.read(cx).focus_handle().clone();
        if self.tool_window_shown && focus.contains_focused(window, cx) {
            self.tool_window_shown = false;
            self.focus_editor(window, cx);
        } else {
            self.tool_window_shown = true;
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// F12: the Project tool window is the only tool window of stage 1.
    fn jump_to_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tool_window) = &self.tool_window {
            self.tool_window_shown = true;
            tool_window
                .read(cx)
                .focus_handle()
                .clone()
                .focus(window, cx);
            cx.notify();
        }
    }

    fn hide_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tool_window_shown = false;
        self.focus_editor(window, cx);
        cx.notify();
    }

    /// The tab row of section 3. The close button, a middle click and the menu of a tab go the
    /// way of ⌘W.
    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let root = self.root.as_ref().map(|(root, _)| root.as_path());
        let paths: Vec<&Path> = self.tabs.iter().map(|tab| tab.read(cx).path()).collect();
        let folders = folders(&paths, root);
        let active = self
            .active()
            .and_then(|active| self.tabs.iter().position(|tab| tab == active));
        let this = cx.entity().downgrade();
        let close = move |this: &WeakEntity<Self>, tabs: Vec<Entity<Tab>>| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    close::close_tabs(this, tabs.clone(), window, cx)
                })
                .ok();
            }
        };
        let items = self
            .tabs
            .iter()
            .zip(folders.clone())
            .enumerate()
            .map(|(ix, (tab, folder))| {
                let path = tab.read(cx).path();
                let tooltip: SharedString = root
                    .and_then(|root| path.strip_prefix(root).ok())
                    .unwrap_or(path)
                    .display()
                    .to_string()
                    .into();
                let close_button = close(&this, vec![tab.clone()]);
                let close_middle = close(&this, vec![tab.clone()]);
                TabItem::new()
                    .child(tab.read(cx).label(folder, cx))
                    .suffix(
                        Button::new(("close-tab", ix))
                            .icon(IconName::Close)
                            .xsmall()
                            .ghost()
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                close_button(window, cx);
                            }),
                    )
                    .on_aux_click(move |event, window, cx| {
                        if event.is_middle_click() {
                            close_middle(window, cx);
                        }
                    })
                    .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            });
        let tabs = self.tabs.clone();
        let menu_tabs = self.tabs.clone();
        // The menu tells equal names apart as the tabs do.
        let names: Vec<_> = self
            .tabs
            .iter()
            .zip(folders)
            .map(|(tab, folder)| match folder {
                Some(folder) => format!("{} {folder}", tab.read(cx).name()),
                None => tab.read(cx).name(),
            })
            .collect();
        let overflowing = self.tab_scroll.max_offset().x > px(0.);
        TabBar::new("tabs")
            .track_scroll(&self.tab_scroll)
            .children(items)
            .when_some(active, |bar, ix| bar.selected_index(ix))
            .on_click({
                let (this, tabs) = (this.clone(), tabs.clone());
                move |&ix, window, cx| {
                    let tab = tabs[ix].clone();
                    this.update(cx, |this, cx| this.activate(&tab, true, window, cx))
                        .ok();
                }
            })
            .context_menu({
                let this = this.clone();
                move |ix, menu, _, _| {
                    let others: Vec<_> = tabs
                        .iter()
                        .enumerate()
                        .filter(|&(other, _)| other != ix)
                        .map(|(_, tab)| tab.clone())
                        .collect();
                    let item = |label: &'static str, tabs: Vec<Entity<Tab>>| {
                        let close = close(&this, tabs);
                        PopupMenuItem::new(label).on_click(move |_, window, cx| close(window, cx))
                    };
                    menu.item(item("Close", vec![tabs[ix].clone()]))
                        .item(item("Close Other Tabs", others))
                        .item(item("Close All Tabs", tabs.clone()))
                }
            })
            .on_reorder({
                let this = this.clone();
                move |from, to, _, cx| {
                    this.update(cx, |this, cx| this.reorder(from, to, cx)).ok();
                }
            })
            // The tabs that do not fit are in this menu (section 3).
            .when(overflowing, |bar| {
                bar.suffix(
                    Button::new("all-tabs")
                        .icon(IconName::ChevronDown)
                        .xsmall()
                        .ghost()
                        .dropdown_menu(move |mut menu, _, _| {
                            for (ix, name) in names.iter().enumerate() {
                                let (this, tab) = (this.clone(), menu_tabs[ix].clone());
                                menu = menu.item(
                                    PopupMenuItem::new(name.clone())
                                        .checked(Some(ix) == active)
                                        .on_click(move |_, window, cx| {
                                            this.update(cx, |this, cx| {
                                                this.activate(&tab, true, window, cx)
                                            })
                                            .ok();
                                        }),
                                );
                            }
                            menu
                        }),
                )
            })
    }

    fn render_editor_area(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(active) = self.active() else {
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
        };
        v_flex()
            .size_full()
            .child(self.render_tabs(cx))
            .child(div().flex_1().min_h_0().child(active.clone()))
            .into_any_element()
    }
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
    let syntax = |names: &[&str]| {
        names.iter().find_map(|name| {
            theme
                .highlight_theme
                .style(name)
                .and_then(|style| style.color)
        })
    };
    let kinds: [(Highlight, &[&str]); 17] = [
        (Highlight::Keyword, &["keyword"]),
        (Highlight::String, &["string"]),
        (Highlight::Escape, &["string.escape"]),
        (Highlight::Number, &["number"]),
        (Highlight::Comment, &["comment"]),
        (Highlight::DocComment, &["comment.doc", "comment"]),
        (Highlight::FunctionDeclaration, &["function"]),
        (Highlight::FunctionCall, &["function"]),
        (Highlight::Macro, &["preproc", "function"]),
        (Highlight::Type, &["type"]),
        (Highlight::TypeParameter, &["type"]),
        (Highlight::Constant, &["constant"]),
        (Highlight::Field, &["property"]),
        (Highlight::Parameter, &["variable"]),
        (Highlight::Lifetime, &["label", "keyword"]),
        (Highlight::Attribute, &["attribute"]),
        (Highlight::Punctuation, &["punctuation"]),
    ];
    let font_size = theme.mono_font_size;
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
        scrollbar: theme.scrollbar_thumb,
        highlights: kinds
            .into_iter()
            .filter_map(|(kind, names)| Some((kind, syntax(names)?)))
            .collect(),
        font: font(theme.mono_font_family.clone()),
        font_size,
        line_height: px((f32::from(font_size) * 1.5).round()),
    }
}

/// The file name, or the path if it has none.
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// For each tab with a name that another tab also has: the shortest end of its folder path that
/// no such tab has. A file in the root folder shows the name of the root folder (section 3).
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_active(window, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                close::close_window(this, Ending::Window, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &SelectNextTab, window, cx| this.select_tab(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectPreviousTab, window, cx| {
                this.select_tab(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SaveAll, window, cx| this.save_all(window, cx)))
            .on_action(
                cx.listener(|this, _: &ActivateProjectToolWindow, window, cx| {
                    this.activate_project(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &JumpToLastToolWindow, window, cx| {
                this.jump_to_tool_window(window, cx)
            }))
            .on_action(cx.listener(|this, _: &HideActiveToolWindow, window, cx| {
                this.hide_tool_window(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &FocusEditor, window, cx| this.focus_editor(window, cx)),
            );
        if let Some(notice) = &self.notice {
            return root.child(
                Empty::new()
                    .header(EmptyHeader::new().title(EmptyTitle::new().child(notice.clone()))),
            );
        }
        let Some(tool_window) = &self.tool_window else {
            return root;
        };
        root.child(
            h_resizable("workspace")
                .child(
                    resizable_panel()
                        .size(px(280.))
                        .fixed()
                        .visible(self.tool_window_shown)
                        .child(tool_window.clone()),
                )
                .child(resizable_panel().child(self.render_editor_area(cx))),
        )
    }
}

#[cfg(test)]
mod tests;
