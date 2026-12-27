//! The window: the Project tool window and the editor area. Section 1 of `docs/specs/window.md`.

use std::{fs, os::unix::fs::MetadataExt as _, path::PathBuf};

use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::component::empty::{Empty, EmptyHeader, EmptyTitle};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::{Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::{AskUndoReload, Editor, EditorStyle};
use verstack_project::Change;
use verstack_syntax::Highlight;

use crate::documents::{Disk, Documents, OpenFile, Unsaved, reason};
use crate::tool_window::{self, ToolWindow};

gpui_kit::actions!(
    verstack,
    [
        Quit,
        CloseWindow,
        SaveAll,
        LoadDiskVersion,
        SaveMyVersion,
        SaveAgain,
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

pub struct Workspace {
    focus_handle: FocusHandle,
    documents: Entity<Documents>,
    /// The window shows only this text: an empty start, or a path that cannot open.
    notice: Option<SharedString>,
    /// `None` until the start path is known, and in an empty window.
    tool_window: Option<Entity<ToolWindow>>,
    tool_window_shown: bool,
    /// The real path of the project folder, and its identity when the watch started.
    root: Option<(PathBuf, Option<FolderId>)>,
    /// The file in the editor area, in one view, or in two with `--split`.
    file: Option<Entity<OpenFile>>,
    editors: Vec<Entity<Editor>>,
    split: bool,
    /// Why the last open or save did not happen.
    message: Option<SharedString>,
    /// The file that the open flow shows next, and whether its view gets focus.
    wanted: Option<(PathBuf, bool)>,
    opening: bool,
    /// Question Q1 is open. GPUI shows one question at a time.
    asking: bool,
    /// Holds the watcher of the project folder.
    _watch: Task<()>,
    _subscriptions: Vec<Subscription>,
    /// The subscriptions to the file and its views.
    _file_subscriptions: Vec<Subscription>,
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
                for editor in &this.editors {
                    editor.update(cx, |editor, cx| editor.set_style(style.clone(), cx));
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

        // The close button of the window goes the way of ⌘W.
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.close_window(window, cx))
                .is_err()
        });

        let mut this = Self {
            focus_handle,
            documents: cx.new(|_| Documents::default()),
            notice: None,
            tool_window: None,
            tool_window_shown: true,
            root: None,
            file: None,
            editors: Vec::new(),
            split,
            message: None,
            wanted: None,
            opening: false,
            asking: false,
            _watch: Task::ready(()),
            _subscriptions: subscriptions,
            _file_subscriptions: Vec::new(),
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

    /// Shows a file in the editor area. Until tabs exist, the file that it shows closes first. If
    /// that file keeps unsaved text, it stays, and the state line says why.
    pub fn open(
        &mut self,
        path: PathBuf,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wanted = Some((path, focus));
        if self.opening {
            return;
        }
        self.opening = true;
        // One open at a time, and to its end: a flow that stops after a close could leave a view
        // of a closed file.
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some((path, focus))) = this.update(cx, |this, _| this.wanted.take()) {
                let Ok(read) = this.update(cx, |this, cx| {
                    this.documents
                        .update(cx, |documents, cx| documents.open(path.clone(), cx))
                }) else {
                    return;
                };
                let file = match read.await {
                    Ok(file) => file,
                    Err(error) => {
                        let text = format!("Cannot open “{}”: {error}.", path.display());
                        this.update(cx, |this, cx| {
                            // A file from the command line is all that the window shows.
                            if this.root.is_none() && this.file.is_none() {
                                this.notice = Some(text.into());
                            } else {
                                this.message = Some(text.into());
                            }
                            cx.notify();
                        })
                        .ok();
                        continue;
                    }
                };
                let old = this.update(cx, |this, _| this.file.clone()).ok().flatten();
                if let Some(old) = old.filter(|old| *old != file) {
                    let Ok(close) = this.update(cx, |this, cx| {
                        this.documents
                            .update(cx, |documents, cx| documents.close(&old, cx))
                    }) else {
                        return;
                    };
                    if let Err(unsaved) = close.await {
                        this.update(cx, |this, cx| {
                            this.message = Some(not_saved(&[unsaved], cx).into());
                            // The new file has no changes, so it closes without a question.
                            this.documents
                                .update(cx, |documents, cx| documents.close(&file, cx))
                                .detach();
                            cx.notify();
                        })
                        .ok();
                        continue;
                    }
                }
                this.update_in(cx, |this, window, cx| this.show(file, focus, window, cx))
                    .ok();
            }
            this.update(cx, |this, _| this.opening = false).ok();
        })
        .detach();
    }

    fn show(
        &mut self,
        file: Entity<OpenFile>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.message = None;
        if self.file.as_ref() != Some(&file) {
            let buffer = file.read(cx).buffer().clone();
            let style = editor_style(cx);
            let editors: Vec<_> = (0..if self.split { 2 } else { 1 })
                .map(|_| cx.new(|cx| Editor::new(buffer.clone(), style.clone(), window, cx)))
                .collect();
            let mut subscriptions: Vec<_> = editors
                .iter()
                .map(|editor| {
                    cx.subscribe_in(
                        editor,
                        window,
                        |this, editor, ask: &AskUndoReload, window, cx| {
                            this.ask_undo_reload(editor.clone(), ask.0, window, cx)
                        },
                    )
                })
                .collect();
            subscriptions.push(cx.observe(&file, |_, _, cx| cx.notify()));
            self._file_subscriptions = subscriptions;
            self.editors = editors;
            self.file = Some(file);
            self.update_title(window, cx);
        }
        if focus {
            self.focus_editor(window, cx);
        }
        cx.notify();
    }

    /// "‹project› – ‹file›" (section 1).
    fn update_title(&self, window: &mut Window, cx: &App) {
        let name = |path: &std::path::Path| {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
        };
        let project = self.root.as_ref().map(|(root, _)| name(root));
        let file = self.file.as_ref().map(|file| name(file.read(cx).path()));
        let title = match (project, file) {
            (Some(project), Some(file)) => format!("{project} – {file}"),
            (Some(name), None) | (None, Some(name)) => name,
            (None, None) => "Verstack".into(),
        };
        window.set_window_title(&title);
    }

    /// The view of the file, or the window if no file is open.
    fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        match self.editors.first() {
            Some(editor) => editor.read(cx).focus_handle(cx).focus(window, cx),
            None => self.focus_handle.focus(window, cx),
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

    /// Question Q1 of section 6. Only "Undo Reload" undoes the reload. A second ⌘Z while the
    /// question is open does nothing.
    fn ask_undo_reload(
        &mut self,
        editor: Entity<Editor>,
        step: verstack_text::StepId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = &self.file else {
            return;
        };
        if self.asking {
            return;
        }
        let path = file.read(cx).path();
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        let detail = format!(
            "“{name}” changed on disk, and Verstack loaded the new text. Undo puts back the text from \
             before the reload. The next save writes that text to the disk."
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            "Undo Reload from Disk?",
            Some(&detail),
            &["Undo Reload", "Cancel"],
            cx,
        );
        self.asking = true;
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                this.asking = false;
                if answer == Ok(0) {
                    editor.update(cx, |editor, cx| editor.undo_reload(step, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    fn save_all(&mut self, cx: &mut Context<Self>) {
        let save = self
            .documents
            .update(cx, |documents, cx| documents.save_all(cx));
        cx.spawn(async move |this, cx| {
            let unsaved = save.await;
            this.update(cx, |this, cx| {
                this.message = (!unsaved.is_empty()).then(|| not_saved(&unsaved, cx).into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Saves the file first. A file that still has unsaved changes keeps the window open, until
    /// question Q3 exists.
    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else {
            window.remove_window();
            return;
        };
        let close = self
            .documents
            .update(cx, |documents, cx| documents.close(&file, cx));
        cx.spawn_in(window, async move |this, cx| {
            let closed = close.await;
            this.update_in(cx, |this, window, cx| match closed {
                Ok(true) => window.remove_window(),
                // An open gave the file to this window again during the close.
                Ok(false) => {}
                Err(unsaved) => {
                    this.message = Some(not_saved(&[unsaved], cx).into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn answer(
        &mut self,
        cx: &mut Context<Self>,
        answer: fn(&mut OpenFile, &mut Context<OpenFile>),
    ) {
        if let Some(file) = &self.file {
            file.update(cx, answer);
        }
    }

    fn render_editor_area(&self, cx: &App) -> AnyElement {
        let theme = Theme::global(cx);
        if self.editors.is_empty() {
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
        h_flex()
            .size_full()
            .children(self.editors.iter().enumerate().map(|(i, editor)| {
                div()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .when(i > 0, |div| div.border_l_1().border_color(theme.border))
                    .child(editor.clone())
            }))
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

/// Message N2, for now as text.
fn not_saved(unsaved: &[Unsaved], cx: &App) -> String {
    let files: Vec<String> = unsaved
        .iter()
        .map(|unsaved| format!("{} ({:?})", name(unsaved.file.read(cx)), unsaved.reason))
        .collect();
    format!("Not saved: {}", files.join(", "))
}

fn name(file: &OpenFile) -> String {
    file.path()
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// The state of the file in one line, until the window part draws tab marks and banners.
fn state_line(file: &OpenFile, cx: &App) -> String {
    let state = file.state(cx);
    let mut parts = vec![name(file)];
    if state.modified {
        parts.push("unsaved changes".into());
    }
    match state.disk {
        Disk::Seen => {}
        Disk::Conflict => {
            parts.push("changed on disk: ⌃⌥L Load Disk Version, ⌃⌥M Save My Version".into())
        }
        Disk::Deleted => parts.push("deleted on disk: ⌃⌥A Save Again".into()),
        Disk::Unreadable(reason) => parts.push(format!("changed on disk, cannot read: {reason}")),
    }
    if state.read_only {
        parts.push("read-only".into());
    }
    if let Some(error) = state.save_error {
        parts.push(format!("cannot save: {error}"));
    }
    parts.join(" · ")
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx);
        let root = v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_action(
                cx.listener(|this, _: &CloseWindow, window, cx| this.close_window(window, cx)),
            )
            .on_action(cx.listener(|this, _: &SaveAll, _, cx| this.save_all(cx)))
            .on_action(cx.listener(|this, _: &LoadDiskVersion, _, cx| {
                this.answer(cx, OpenFile::load_disk_version)
            }))
            .on_action(cx.listener(|this, _: &SaveMyVersion, _, cx| {
                this.answer(cx, OpenFile::save_my_version)
            }))
            .on_action(
                cx.listener(|this, _: &SaveAgain, _, cx| this.answer(cx, OpenFile::save_again)),
            )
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
        let line = self.file.as_ref().map(|file| state_line(file.read(cx), cx));
        let line = match (line, &self.message) {
            (Some(line), Some(message)) => Some(format!("{line} · {message}")),
            (line, message) => line.or_else(|| message.as_ref().map(ToString::to_string)),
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
        .when_some(line, |root, line| {
            root.child(
                div()
                    .px_2()
                    .py_1()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(line),
            )
        })
    }
}
