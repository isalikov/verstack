use std::path::{Path, PathBuf};

use gpui_kit::component::Theme;
use gpui_kit::component::empty::{Empty, EmptyHeader, EmptyTitle};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::{Buffer, Editor, EditorStyle, KEY_CONTEXT, actions as editor};
use verstack_syntax::{Highlight, Language};
use verstack_text::Document;

gpui_kit::actions!(verstack, [Quit, CloseWindow]);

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

            cx.on_action(|_: &Quit, cx| cx.quit());
            // The menu shows the keys, so bind them before the menu is set.
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
            ]);
            bind_editor_keys(cx);
            cx.set_menus([
                Menu::new("Verstack").items([MenuItem::action("Quit Verstack", Quit)]),
                Menu::new("File").items([MenuItem::action("Close Window", CloseWindow)]),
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

struct MainWindow {
    focus_handle: FocusHandle,
    content: Content,
    _subscriptions: [Subscription; 2],
    _open: Task<()>,
}

impl MainWindow {
    fn new(args: Args, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Actions go up from the focused element. Without focus they reach only
        // the root of the window, and the handlers of this view do not run.
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Theme::sync_system_appearance(Some(window), cx);
        let subscriptions = [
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
        ];

        let (content, open) = match args.path {
            Some(path) => (Content::Loading, open(path, args.split, window, cx)),
            None => (Content::Empty, Task::ready(())),
        };
        Self {
            focus_handle,
            content,
            _subscriptions: subscriptions,
            _open: open,
        }
    }
}

/// Reads the file in the background, then shows it in one view, or in two views of one buffer.
fn open(path: PathBuf, split: bool, window: &mut Window, cx: &mut Context<MainWindow>) -> Task<()> {
    cx.spawn_in(window, async move |this, cx| {
        let read = cx
            .background_spawn(async move {
                let file = verstack_project::read(&path).map_err(|error| describe(&path, error))?;
                Ok::<_, String>((Document::new(&file.text), Language::of_path(&path)))
            })
            .await;
        this.update_in(cx, |this, window, cx| {
            this.content = match read {
                Ok((document, language)) => {
                    let buffer = cx.new(|cx| Buffer::new(document, language, cx));
                    let style = editor_style(cx);
                    let editors: Vec<_> = (0..if split { 2 } else { 1 })
                        .map(|_| {
                            cx.new(|cx| Editor::new(buffer.clone(), style.clone(), window, cx))
                        })
                        .collect();
                    editors[0].read(cx).focus_handle(cx).focus(window, cx);
                    Content::Editors(editors)
                }
                Err(error) => Content::Error(error.into()),
            };
            cx.notify();
        })
        .ok();
    })
}

fn describe(path: &Path, error: verstack_project::ReadError) -> String {
    let reason = match error {
        verstack_project::ReadError::NotText => "the file is not UTF-8 text".to_owned(),
        verstack_project::ReadError::TooLarge { bytes } => {
            format!("the file is too large: {bytes} bytes")
        }
        verstack_project::ReadError::Io(error) => error.to_string(),
    };
    format!("Cannot open {}: {reason}", path.display())
}

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_action(|_: &CloseWindow, window, _| window.remove_window());
        match &self.content {
            Content::Empty => {
                root.child(Empty::new().header(
                    EmptyHeader::new().title(EmptyTitle::new().child("No project is open")),
                ))
            }
            Content::Loading => root,
            Content::Error(error) => root.p_4().child(error.clone()),
            Content::Editors(editors) => {
                let border = Theme::global(cx).border;
                root.child(
                    h_flex()
                        .size_full()
                        .children(editors.iter().enumerate().map(|(i, editor)| {
                            div()
                                .flex_1()
                                .h_full()
                                .min_w_0()
                                .when(i > 0, |div| div.border_l_1().border_color(border))
                                .child(editor.clone())
                        })),
                )
            }
        }
    }
}
