//! One tab: a file in a view (in two views with `--split` until Split Right exists), with its banners and marks,
//! or message B4 for a file that cannot open. Sections 3, 5.5 and 6 of `docs/specs/window.md`.

use std::path::{Path, PathBuf};

use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, IconName, Sizable as _, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::{AskUndoReload, Editor, EditorStyle};
use verstack_text::StepId;

use crate::close::Questions;
use crate::documents::{Disk, FileState, OpenFile};

/// Close Tab of banner B2: the window closes the tab on its usual path.
pub struct Close;

pub struct Tab {
    /// The path as the person opened it.
    path: PathBuf,
    content: Content,
    /// A close of the tab runs. A second close does nothing, and an open of the file stops the close.
    pub closing: bool,
    _subscriptions: Vec<Subscription>,
}

enum Content {
    File {
        file: Entity<OpenFile>,
        editors: Vec<Entity<Editor>>,
    },
    /// Message B4, with the reason.
    Failed(SharedString),
}

impl EventEmitter<Close> for Tab {}

impl Tab {
    pub fn new(
        path: PathBuf,
        file: Entity<OpenFile>,
        views: usize,
        style: EditorStyle,
        questions: Questions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let buffer = file.read(cx).buffer().clone();
        let editors: Vec<_> = (0..views)
            .map(|_| cx.new(|cx| Editor::new(buffer.clone(), style.clone(), window, cx)))
            .collect();
        let mut subscriptions: Vec<_> = editors
            .iter()
            .map(|editor| {
                let questions = questions.clone();
                cx.subscribe_in(
                    editor,
                    window,
                    move |this, editor, ask: &AskUndoReload, window, cx| {
                        let name = this.name();
                        ask_undo_reload(&questions, name, editor.clone(), ask.0, window, cx)
                    },
                )
            })
            .collect();
        subscriptions.push(cx.observe(&file, |_, _, cx| cx.notify()));
        Self {
            path,
            content: Content::File { file, editors },
            closing: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn failed(path: PathBuf, reason: SharedString) -> Self {
        Self {
            path,
            content: Content::Failed(reason),
            closing: false,
            _subscriptions: Vec::new(),
        }
    }

    /// A new reason for message B4. A tab of a file keeps its file.
    pub fn set_failed(&mut self, reason: SharedString, cx: &mut Context<Self>) {
        if let Content::Failed(old) = &mut self.content {
            *old = reason;
            cx.notify();
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file(&self) -> Option<&Entity<OpenFile>> {
        match &self.content {
            Content::File { file, .. } => Some(file),
            Content::Failed(_) => None,
        }
    }

    pub fn name(&self) -> String {
        let path = &self.path;
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    fn editors(&self) -> &[Entity<Editor>] {
        match &self.content {
            Content::File { editors, .. } => editors,
            Content::Failed(_) => &[],
        }
    }

    /// Focuses the first view. Gives `false` for message B4, which has no view.
    pub fn focus(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(editor) = self.editors().first() else {
            return false;
        };
        editor.read(cx).focus_handle(cx).focus(window, cx);
        true
    }

    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.editors().iter().any(|editor| {
            editor
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        })
    }

    pub fn set_style(&self, style: &EditorStyle, cx: &mut App) {
        for editor in self.editors() {
            editor.update(cx, |editor, cx| editor.set_style(style.clone(), cx));
        }
    }

    fn state(&self, cx: &App) -> Option<FileState> {
        Some(self.file()?.read(cx).state(cx))
    }

    /// The content of the tab in the tab row: the marks of section 3, the name, and the end of the folder path that
    /// tells equal names apart.
    pub fn label(&self, folder: Option<String>, cx: &App) -> impl IntoElement {
        let theme = Theme::global(cx);
        let state = self.state(cx);
        let state = state.as_ref();
        let disk = state.map(|state| &state.disk);
        let conflict = disk == Some(&Disk::Conflict);
        let warning = conflict || matches!(disk, Some(Disk::Unreadable(_)));
        let mark = |icon: Icon, color| icon.size_3p5().flex_none().text_color(color);
        h_flex()
            .gap_1()
            .items_center()
            .when(state.is_some_and(|state| state.read_only), |label| {
                label.child(mark(
                    Icon::new(assets::IconName::Lock),
                    theme.muted_foreground,
                ))
            })
            .when(warning, |label| {
                label.child(mark(Icon::new(IconName::TriangleAlert), theme.warning))
            })
            .when(
                state.is_some_and(|state| state.save_error.is_some()),
                |label| label.child(mark(Icon::new(IconName::CircleAlert), theme.danger)),
            )
            .child(
                div()
                    .when(conflict, |name| name.text_color(theme.warning))
                    .when(disk == Some(&Disk::Deleted), |name| name.line_through())
                    .child(self.name()),
            )
            .when_some(folder, |label, folder| {
                label.child(div().text_color(theme.muted_foreground).child(folder))
            })
            .when(state.is_some_and(|state| state.modified), |label| {
                label.child(
                    div()
                        .size(px(6.))
                        .flex_none()
                        .rounded_full()
                        .bg(theme.foreground),
                )
            })
    }

    /// Banners B1, B2a, B2b, B3 and B5 of section 5.5.
    fn banners(&self, file: &Entity<OpenFile>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let state = file.read(cx).state(cx);
        let name = self.name();
        let answer = |id: &'static str,
                      label: &'static str,
                      answer: fn(&mut OpenFile, &mut Context<OpenFile>)| {
            let file = file.clone();
            Button::new(id)
                .label(label)
                .small()
                .on_click(move |_, _, cx| file.update(cx, answer))
        };
        let close = Button::new("close-tab")
            .label("Close Tab")
            .small()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Close)));
        let mut banners = Vec::new();
        match &state.disk {
            Disk::Seen => {}
            Disk::Conflict => banners.push(banner(
                Level::Warning,
                format!("“{name}” changed on disk, and you have unsaved changes in Verstack."),
                vec![
                    answer(
                        "load-disk-version",
                        "Load Disk Version",
                        OpenFile::load_disk_version,
                    ),
                    answer(
                        "save-my-version",
                        "Save My Version",
                        OpenFile::save_my_version,
                    ),
                ],
                cx,
            )),
            Disk::Deleted if state.modified => banners.push(banner(
                Level::Warning,
                format!("“{name}” was deleted on disk. Your text is only in Verstack."),
                vec![
                    answer("save-again", "Save Again", OpenFile::save_again),
                    close,
                ],
                cx,
            )),
            Disk::Deleted => banners.push(banner(
                Level::Info,
                format!("“{name}” was deleted on disk."),
                vec![close],
                cx,
            )),
            Disk::Unreadable(reason) => banners.push(banner(
                Level::Warning,
                format!(
                    "“{name}” changed on disk, and Verstack cannot read it: {reason}. Here is the last text \
                     that Verstack knows."
                ),
                Vec::new(),
                cx,
            )),
        }
        if state.read_only {
            banners.push(banner(
                Level::Info,
                format!("“{name}” is read-only. Verstack cannot change it."),
                Vec::new(),
                cx,
            ));
        }
        banners
    }
}

#[derive(Clone, Copy)]
enum Level {
    Info,
    Warning,
}

/// A banner above the text: an icon, the text and the buttons.
fn banner(level: Level, text: String, buttons: Vec<Button>, cx: &App) -> AnyElement {
    let theme = Theme::global(cx);
    let (icon, color) = match level {
        Level::Info => (IconName::Info, theme.info),
        Level::Warning => (IconName::TriangleAlert, theme.warning),
    };
    h_flex()
        .w_full()
        .flex_none()
        .gap_2()
        .px_3()
        .py_1p5()
        .text_sm()
        .bg(color.opacity(0.1))
        .border_b_1()
        .border_color(color.opacity(0.4))
        .child(Icon::new(icon).size_4().flex_none().text_color(color))
        .child(div().flex_1().min_w_0().child(text))
        .children(buttons)
        .into_any_element()
}

/// Question Q1 of section 6. Only "Undo Reload" undoes the reload. While another question of the window is open,
/// ⌘Z does nothing.
fn ask_undo_reload(
    questions: &Questions,
    name: String,
    editor: Entity<Editor>,
    step: StepId,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(turn) = questions.try_turn() else {
        return;
    };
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
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            editor.update(cx, |editor, cx| editor.undo_reload(step, cx));
        }
        drop(turn);
    })
    .detach();
}

impl Render for Tab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let file = match &self.content {
            Content::File { file, .. } => file.clone(),
            Content::Failed(reason) => {
                let text = format!("Cannot open “{}”: {reason}.", self.name());
                return div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(Theme::global(cx).muted_foreground)
                    .child(text)
                    .into_any_element();
            }
        };
        let border = Theme::global(cx).border;
        v_flex()
            .size_full()
            .children(self.banners(&file, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .children(self.editors().iter().enumerate().map(|(i, editor)| {
                        div()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .when(i > 0, |view| view.border_l_1().border_color(border))
                            .child(editor.clone())
                    })),
            )
            .into_any_element()
    }
}
