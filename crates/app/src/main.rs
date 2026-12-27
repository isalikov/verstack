mod documents;

use std::path::PathBuf;

use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::component::Theme;
use gpui_kit::component::empty::{Empty, EmptyHeader, EmptyTitle};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::{AskUndoReload, Editor, EditorStyle, KEY_CONTEXT, actions as editor};
use verstack_syntax::Highlight;

use crate::documents::{Disk, Documents, OpenFile, Unsaved};

gpui_kit::actions!(
    verstack,
    [
        Quit,
        CloseWindow,
        SaveAll,
        LoadDiskVersion,
        SaveMyVersion,
        SaveAgain
    ]
);

/// The file to open from the command line, for now: `verstack [--split] <file>`.
struct Args {
    path: Option<PathBuf>,
    split: bool,
}

fn args() -> Args {
    let mut args = Args {
        path: None,
        split: false,
    };
    for arg in std::env::args_os().skip(1) {
        if arg == "--split" {
            args.split = true;
        } else {
            args.path = Some(PathBuf::from(arg));
        }
    }
    args
}

fn main() {
    let args = args();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            // Each window saves first and closes only if no unsaved text is left. Verstack quits when the last
            // window closes. The handler runs inside the update of the active window, so it defers the loop.
            cx.on_action(|_: &Quit, cx| {
                cx.defer(|cx| {
                    for window in cx.windows() {
                        window
                            .update(cx, |_, window, cx| {
                                window.dispatch_action(Box::new(CloseWindow), cx)
                            })
                            .ok();
                    }
                })
            });
            // The menu shows the keys, so bind them before the menu is set.
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
                KeyBinding::new("cmd-s", SaveAll, None),
                // For now the banners of the window part are keys.
                KeyBinding::new("ctrl-alt-l", LoadDiskVersion, None),
                KeyBinding::new("ctrl-alt-m", SaveMyVersion, None),
                KeyBinding::new("ctrl-alt-a", SaveAgain, None),
            ]);
            bind_editor_keys(cx);
            cx.set_menus([
                Menu::new("Verstack").items([MenuItem::action("Quit Verstack", Quit)]),
                Menu::new("File").items([
                    MenuItem::action("Save All", SaveAll),
                    MenuItem::action("Close Window", CloseWindow),
                ]),
            ]);

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Verstack".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::centered(None, size(px(1280.), px(800.)), cx)),
                window_min_size: Some(size(px(640.), px(400.))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| MainWindow::new(args, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

/// The keys of the macOS keymap of JetBrains IDEs: `docs/specs/editor.md`.
fn bind_editor_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", editor::Left, context),
        KeyBinding::new("ctrl-b", editor::Left, context),
        KeyBinding::new("right", editor::Right, context),
        KeyBinding::new("ctrl-f", editor::Right, context),
        KeyBinding::new("up", editor::Up, context),
        KeyBinding::new("ctrl-p", editor::Up, context),
        KeyBinding::new("down", editor::Down, context),
        KeyBinding::new("ctrl-n", editor::Down, context),
        KeyBinding::new("alt-left", editor::PreviousWord, context),
        KeyBinding::new("alt-right", editor::NextWord, context),
        KeyBinding::new("cmd-left", editor::LineStart, context),
        KeyBinding::new("home", editor::LineStart, context),
        KeyBinding::new("ctrl-a", editor::LineStart, context),
        KeyBinding::new("cmd-right", editor::LineEnd, context),
        KeyBinding::new("end", editor::LineEnd, context),
        KeyBinding::new("ctrl-e", editor::LineEnd, context),
        KeyBinding::new("cmd-home", editor::TextStart, context),
        KeyBinding::new("cmd-end", editor::TextEnd, context),
        KeyBinding::new("pageup", editor::PageUp, context),
        KeyBinding::new("pagedown", editor::PageDown, context),
        KeyBinding::new("shift-left", editor::SelectLeft, context),
        KeyBinding::new("ctrl-shift-b", editor::SelectLeft, context),
        KeyBinding::new("shift-right", editor::SelectRight, context),
        KeyBinding::new("ctrl-shift-f", editor::SelectRight, context),
        KeyBinding::new("shift-up", editor::SelectUp, context),
        KeyBinding::new("ctrl-shift-p", editor::SelectUp, context),
        KeyBinding::new("shift-down", editor::SelectDown, context),
        KeyBinding::new("ctrl-shift-n", editor::SelectDown, context),
        KeyBinding::new("alt-shift-left", editor::SelectPreviousWord, context),
        KeyBinding::new("alt-shift-right", editor::SelectNextWord, context),
        KeyBinding::new("cmd-shift-left", editor::SelectLineStart, context),
        KeyBinding::new("shift-home", editor::SelectLineStart, context),
        KeyBinding::new("ctrl-shift-a", editor::SelectLineStart, context),
        KeyBinding::new("cmd-shift-right", editor::SelectLineEnd, context),
        KeyBinding::new("shift-end", editor::SelectLineEnd, context),
        KeyBinding::new("ctrl-shift-e", editor::SelectLineEnd, context),
        KeyBinding::new("cmd-shift-home", editor::SelectTextStart, context),
        KeyBinding::new("cmd-shift-end", editor::SelectTextEnd, context),
        KeyBinding::new("shift-pageup", editor::SelectPageUp, context),
        KeyBinding::new("shift-pagedown", editor::SelectPageDown, context),
        KeyBinding::new("cmd-a", editor::SelectAll, context),
        KeyBinding::new("alt-up", editor::ExtendSelection, context),
        KeyBinding::new("alt-down", editor::ShrinkSelection, context),
        KeyBinding::new("escape", editor::Escape, context),
        KeyBinding::new("enter", editor::Enter, context),
        KeyBinding::new("backspace", editor::Backspace, context),
        KeyBinding::new("shift-backspace", editor::Backspace, context),
        KeyBinding::new("delete", editor::Delete, context),
        KeyBinding::new("alt-backspace", editor::DeleteToWordStart, context),
        KeyBinding::new("alt-delete", editor::DeleteToWordEnd, context),
        KeyBinding::new("tab", editor::Tab, context),
        KeyBinding::new("shift-tab", editor::Unindent, context),
        KeyBinding::new("cmd-c", editor::Copy, context),
        KeyBinding::new("cmd-x", editor::Cut, context),
        KeyBinding::new("cmd-v", editor::Paste, context),
        KeyBinding::new("cmd-z", editor::Undo, context),
        KeyBinding::new("cmd-shift-z", editor::Redo, context),
        KeyBinding::new("ctrl-cmd-space", editor::ShowCharacterPalette, context),
    ]);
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

/// What the window shows.
enum Content {
    Empty,
    Loading,
    Error(SharedString),
    Editors(Vec<Entity<Editor>>),
}

/// A simple window until the window part exists: one file, its state in one line of text.
struct MainWindow {
    focus_handle: FocusHandle,
    content: Content,
    documents: Entity<Documents>,
    file: Option<Entity<OpenFile>>,
    /// The files that the last ⌘S did not save.
    message: Option<SharedString>,
    /// Question Q1 is open. GPUI shows one question at a time.
    asking: bool,
    _watcher: Option<verstack_project::Watcher>,
    _subscriptions: Vec<Subscription>,
    _open: Task<()>,
}

impl MainWindow {
    fn new(args: Args, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Actions go up from the focused element. Without focus they reach only
        // the root of the window, and the handlers of this view do not run.
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Theme::sync_system_appearance(Some(window), cx);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, window, cx| {
                Theme::sync_system_appearance(Some(window), cx);
            }),
            // Each change of the theme, also one that does not come from the system, gives the editors new colours.
            cx.observe_global::<Theme>(|this, cx| {
                if let Content::Editors(editors) = &this.content {
                    let style = editor_style(cx);
                    for editor in editors {
                        editor.update(cx, |editor, cx| editor.set_style(style.clone(), cx));
                    }
                }
            }),
            // Section 5.2: save when the window stops being active, check when it becomes active.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.documents
                        .update(cx, |documents, cx| documents.check_all(cx));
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

        let documents = cx.new(|_| Documents::default());
        let (content, open) = match args.path {
            Some(path) => (
                Content::Loading,
                open(path, args.split, &documents, window, cx),
            ),
            None => (Content::Empty, Task::ready(())),
        };
        Self {
            focus_handle,
            content,
            documents,
            file: None,
            message: None,
            asking: false,
            _watcher: None,
            _subscriptions: subscriptions,
            _open: open,
        }
    }

    fn show(
        &mut self,
        file: Entity<OpenFile>,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let buffer = file.read(cx).buffer().clone();
        let style = editor_style(cx);
        let editors: Vec<_> = (0..if split { 2 } else { 1 })
            .map(|_| cx.new(|cx| Editor::new(buffer.clone(), style.clone(), window, cx)))
            .collect();
        for editor in &editors {
            let subscription = cx.subscribe_in(
                editor,
                window,
                |this, editor, ask: &AskUndoReload, window, cx| {
                    this.ask_undo_reload(editor.clone(), ask.0, window, cx)
                },
            );
            self._subscriptions.push(subscription);
        }
        self._subscriptions
            .push(cx.observe(&file, |_, _, cx| cx.notify()));
        editors[0].read(cx).focus_handle(cx).focus(window, cx);
        self.content = Content::Editors(editors);
        self.file = Some(file);
    }

    /// Question Q1 of section 6. Only "Undo Reload" undoes the reload. A second ⌘Z while the question is open does
    /// nothing.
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
            "“{name}” changed on disk, and Verstack loaded the new text. Undo puts back the text from before the \
             reload. The next save writes that text to the disk."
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

    /// Saves the file first. A file that still has unsaved changes keeps the window open, until question Q3 of
    /// the window part exists.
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
}

/// Reads the file in the background, then shows it in one view, or in two views of one buffer. Watches the folder
/// of the file, so that changes from outside show without a switch of the window.
fn open(
    path: PathBuf,
    split: bool,
    documents: &Entity<Documents>,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> Task<()> {
    let read = documents.update(cx, |documents, cx| documents.open(path.clone(), cx));
    cx.spawn_in(window, async move |this, cx| {
        let file = read.await;
        let opened = file.is_ok();
        this.update_in(cx, |this, window, cx| {
            match file {
                Ok(file) => this.show(file, split, window, cx),
                Err(error) => {
                    let message = format!("Cannot open “{}”: {error}.", path.display());
                    this.content = Content::Error(message.into());
                }
            }
            cx.notify();
        })
        .ok();
        if !opened {
            return;
        }
        // The documents compare real paths, so the watcher gets a real folder.
        let (sender, mut changes) = mpsc::unbounded();
        let watcher = cx
            .background_spawn(async move {
                let folder = path.canonicalize().ok()?.parent()?.to_path_buf();
                verstack_project::watch(&folder, move |change| {
                    sender.unbounded_send(change).ok();
                })
                .ok()
            })
            .await;
        this.update(cx, |this, _| this._watcher = watcher).ok();
        while let Some(change) = changes.next().await {
            let changed = this.update(cx, |this, cx| {
                this.documents
                    .update(cx, |documents, cx| documents.changed(change, cx));
            });
            if changed.is_err() {
                break;
            }
        }
    })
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

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            );
        match &self.content {
            Content::Empty => {
                root.child(Empty::new().header(
                    EmptyHeader::new().title(EmptyTitle::new().child("No project is open")),
                ))
            }
            Content::Loading => root,
            Content::Error(error) => root.p_4().child(error.clone()),
            Content::Editors(editors) => {
                let theme = Theme::global(cx);
                let line = self.file.as_ref().map(|file| {
                    let mut line = state_line(file.read(cx), cx);
                    if let Some(message) = &self.message {
                        line = format!("{line} · {message}");
                    }
                    line
                });
                root.child(h_flex().flex_1().min_h_0().w_full().children(
                    editors.iter().enumerate().map(|(i, editor)| {
                        div()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .when(i > 0, |div| div.border_l_1().border_color(theme.border))
                            .child(editor.clone())
                    }),
                ))
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .border_t_1()
                        .border_color(theme.border)
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .children(line),
                )
            }
        }
    }
}
