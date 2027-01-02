//! One tab: a view of a file, with its banners, marks and find bar, or message B4 for a file that cannot open. Two tabs
//! in two splits can show one file. Sections 3, 4, 5.5 and 6 of `docs/specs/window.md`, and the find bar of
//! `docs/specs/editing.md`.

mod navigate;
mod popup;
mod usages;

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, Sizable as _, Theme, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::actions::{ErrorDescription, Escape, QuickDocumentation};
use verstack_editor::{AskUndoReload, AskUsages, CloseFind, Editor, EditorStyle, Hover, Notice};
use verstack_language::{Diagnostic, Origin, Place, Question};
use verstack_text::StepId;

use crate::close::Questions;
use crate::documents::{Disk, Documents, FileState, OUTSIDE_CRATES, OpenFile, Sign};
use crate::find_bar::{self, FindBar, Memory};
use crate::icons;
use crate::navigate::{
    FindUsages, FindUsagesInFile, GoToDeclaration, GoToImplementation, GoToTypeDeclaration,
    HighlightUsagesInFile, ShowUsages,
};
use crate::theme;
use crate::workspace::{ShowFileProblems, Workspace};

pub use navigate::FindUsagesAt;

/// Close Tab of banner B2: the window closes the tab on its usual path.
pub struct Close;

/// A click on a related place in the problem popup: the window opens the file there.
pub struct OpenPlace(pub Place);

/// What the tabs of one window share.
#[derive(Clone)]
pub struct WindowParts {
    pub questions: Questions,
    /// The last search of the window.
    pub memory: Memory,
    pub documents: Entity<Documents>,
    pub workspace: WeakEntity<Workspace>,
}

pub struct Tab {
    /// The path as the person opened it.
    path: PathBuf,
    content: Content,
    /// A close of the tab waits for a save or an answer. A second close does nothing, and an open that shows the
    /// tab again stops the close.
    pub closing: bool,
    /// The find bar, while it is open.
    find: Option<Entity<FindBar>>,
    /// The last search of the window.
    memory: Memory,
    documents: Option<Entity<Documents>>,
    workspace: Option<WeakEntity<Workspace>>,
    /// The problem popup or Quick Documentation, and the messages of a stripe mark, over the view.
    popup: Option<popup::Popup>,
    tip: Option<(Vec<Diagnostic>, Point<Pixels>)>,
    popup_focus: FocusHandle,
    /// The question for Quick Documentation on its way.
    asking: Option<popup::Asking>,
    /// The question of navigation at the caret, the question of the link under the mouse, and the chooser of places.
    asked: Option<navigate::Asked>,
    linking: Option<navigate::Linking>,
    choosing: Option<navigate::Choosing>,
    /// The question of the usages at the caret (section 6 of `docs/specs/navigation.md`).
    highlighting: Option<usages::Highlighting>,
    /// A preview tab (3.1 of `docs/specs/window.md`). The task gives the document to the services after
    /// [`ANNOUNCE`].
    preview: Option<Task<()>>,
    /// The name of the file that the preview waits for, after [`crate::workspace::LOADING`].
    loading: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// A document that only a preview tab shows goes to the services after this time, so that a fast move through the
/// tree does not open each file in them.
const ANNOUNCE: Duration = Duration::from_millis(500);

enum Content {
    File {
        file: Entity<OpenFile>,
        editor: Entity<Editor>,
    },
    /// Message B4, with the reason.
    Failed(SharedString),
}

impl EventEmitter<Close> for Tab {}
impl EventEmitter<OpenPlace> for Tab {}
impl EventEmitter<FindUsagesAt> for Tab {}

impl Tab {
    /// A tab with the view `editor` of the file.
    pub fn new(
        path: PathBuf,
        file: Entity<OpenFile>,
        editor: Entity<Editor>,
        parts: WindowParts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let WindowParts {
            questions,
            memory,
            documents,
            workspace,
        } = parts;
        let popup_focus = cx.focus_handle();
        let subscriptions = vec![
            cx.subscribe_in(&editor, window, |this, _, hover: &Hover, window, cx| {
                this.hover(hover, window, cx)
            }),
            cx.on_focus_out(&popup_focus, window, |this, _, window, cx| {
                this.popup_focus_out(window, cx)
            }),
            cx.subscribe_in(&editor, window, |this, _, _: &CloseFind, window, cx| {
                this.close_find(window, cx)
            }),
            cx.subscribe_in(&editor, window, |this, _, ask: &AskUsages, window, cx| {
                this.caret_rested(*ask, window, cx)
            }),
            cx.subscribe_in(&editor, window, |_, _, notice: &Notice, window, cx| {
                window.push_notification(Notification::warning(notice.0.clone()), cx)
            }),
            cx.subscribe_in(
                &editor,
                window,
                move |this, editor, ask: &AskUndoReload, window, cx| {
                    let name = this.name();
                    ask_undo_reload(&questions, name, editor.clone(), ask.0, window, cx)
                },
            ),
            cx.observe(&file, |_, _, cx| cx.notify()),
        ];
        Self {
            path,
            content: Content::File { file, editor },
            closing: false,
            find: None,
            memory,
            documents: Some(documents),
            workspace: Some(workspace),
            popup: None,
            tip: None,
            popup_focus,
            asking: None,
            asked: None,
            linking: None,
            choosing: None,
            highlighting: None,
            preview: None,
            loading: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn failed(path: PathBuf, reason: SharedString, cx: &mut Context<Self>) -> Self {
        Self {
            path,
            content: Content::Failed(reason),
            closing: false,
            find: None,
            memory: Memory::default(),
            documents: None,
            workspace: None,
            popup: None,
            tip: None,
            popup_focus: cx.focus_handle(),
            asking: None,
            asked: None,
            linking: None,
            choosing: None,
            highlighting: None,
            preview: None,
            loading: None,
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

    #[cfg(test)]
    pub fn has_popup(&self) -> bool {
        self.popup.is_some()
    }

    pub fn is_preview(&self) -> bool {
        self.preview.is_some()
    }

    /// Makes a new tab a preview tab.
    pub fn set_preview(&mut self, cx: &mut Context<Self>) {
        let file = self.file().cloned();
        self.preview = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(ANNOUNCE).await;
            if let Some(file) = file {
                file.update(cx, |file, cx| file.announce(cx));
            }
        }));
        cx.notify();
    }

    /// The preview tab stays as a regular tab, and its document goes to the services at once.
    pub fn keep(&mut self, cx: &mut Context<Self>) {
        if self.preview.take().is_none() {
            return;
        }
        if let Some(file) = self.file() {
            file.update(cx, |file, cx| file.announce(cx));
        }
        cx.notify();
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// A preview tab shows the name of the file that it waits for, and "Loading…" in place of its text.
    pub fn set_loading(&mut self, name: Option<SharedString>, cx: &mut Context<Self>) {
        if self.loading != name {
            self.loading = name;
            cx.notify();
        }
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

    /// The view. Message B4 has none.
    pub fn editor(&self) -> Option<&Entity<Editor>> {
        match &self.content {
            Content::File { editor, .. } => Some(editor),
            Content::Failed(_) => None,
        }
    }

    /// Focuses the view. Gives `false` for message B4, which has no view.
    pub fn focus(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(editor) = self.editor() else {
            return false;
        };
        editor.read(cx).focus_handle(cx).focus(window, cx);
        true
    }

    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.editor().is_some_and(|editor| {
            editor
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        }) || self
            .find
            .as_ref()
            .is_some_and(|bar| bar.read(cx).contains_focus(window, cx))
            || self.chooser_focused(window, cx)
    }

    /// ⌘F and ⌘R. An open bar switches its mode and takes the new seed.
    fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor().cloned() else {
            return;
        };
        let seed = editor.update(cx, |editor, cx| editor.find_seed(cx));
        let memory = self.memory.clone();
        let bar = self
            .find
            .get_or_insert_with(|| cx.new(|cx| FindBar::new(editor, memory, window, cx)))
            .clone();
        bar.update(cx, |bar, cx| bar.open(seed, replace, window, cx));
        cx.notify();
    }

    /// ⌘G and ⌘⇧G, also ⏎ and ⇧⏎ in the find field. With the bar closed they use the last search of the window, and
    /// without one they open the bar. In the text, while kept usages stay, they go to the next or previous usage.
    fn find_step(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor().cloned() else {
            return;
        };
        if editor.read(cx).focus_handle(cx).is_focused(window)
            && editor.update(cx, |editor, cx| editor.step_usage(next, cx))
        {
            return;
        }
        let query = self.memory.query();
        if self.find.is_none() && query.is_none() {
            self.open_find(false, window, cx);
            return;
        }
        editor.update(cx, |editor, cx| {
            if next {
                editor.find_next(query, cx)
            } else {
                editor.find_previous(query, cx)
            }
        });
    }

    /// ⎋ or the close button: the highlights go, the selection stays, and the text gets the focus.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_none() {
            return;
        }
        if let Some(editor) = self.editor() {
            editor.update(cx, |editor, cx| editor.close_find(cx));
        }
        self.focus(window, cx);
        cx.notify();
    }

    pub fn set_style(&self, style: &EditorStyle, cx: &mut App) {
        if let Some(editor) = self.editor() {
            editor.update(cx, |editor, cx| editor.set_style(style.clone(), cx));
        }
    }

    fn state(&self, cx: &App) -> Option<FileState> {
        Some(self.file()?.read(cx).state(cx))
    }

    /// The content of the tab in the tab row: the file icon, the marks of section 3, the name, and the end of the folder
    /// path that tells equal names apart.
    pub fn label(&self, folder: Option<String>, cx: &App) -> impl IntoElement {
        let theme = Theme::global(cx);
        let state = self.state(cx);
        let state = state.as_ref();
        let disk = state.map(|state| &state.disk);
        let conflict = disk == Some(&Disk::Conflict);
        let warning = conflict || matches!(disk, Some(Disk::Unreadable(_)));
        let mark = |icon: Icon, color| icon.size_3p5().flex_none().text_color(color);
        // The icon stays at the left edge of each tab: section 2 of `docs/specs/file-icons.md`.
        let picture = match &self.loading {
            Some(name) => icons::file(name, ""),
            None => icons::of_path(&self.path),
        };
        h_flex()
            .gap_1()
            .items_center()
            .child(icons::image(picture))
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
                    .when(self.is_preview(), |name| name.italic())
                    .child(self.loading.clone().unwrap_or_else(|| self.name().into())),
            )
            .when_some(
                folder.filter(|_| self.loading.is_none()),
                |label, folder| label.child(div().text_color(theme.muted_foreground).child(folder)),
            )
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
        // B7 and B8 of `docs/specs/navigation.md`, section 3, in place of the banner of a read-only file.
        let read_only = match &state.origin {
            Origin::Library(library) => Some(format!(
                "“{name}” is a file of the library {library}. Verstack does not change libraries."
            )),
            Origin::Generated => Some(format!(
                "Cargo generated “{name}”. Verstack does not change it, because the next build replaces it."
            )),
            Origin::Other => (state.read_only)
                .then(|| format!("“{name}” is read-only. Verstack cannot change it.")),
        };
        if let Some(text) = read_only {
            banners.push(banner(Level::Info, text, Vec::new(), cx));
        }
        // B6 of `docs/specs/diagnostics.md`, section 7. The fix that adds `mod` comes with the context actions.
        if state.outside_crates {
            banners.push(banner(Level::Info, OUTSIDE_CRATES.into(), Vec::new(), cx));
        }
        // B9 of `docs/specs/languages.md`, section 6. The limits are in bytes: 1 MB is 1,000,000.
        if let Some(limit) = state.over_limit {
            let megabytes = limit as f64 / 1_000_000.;
            banners.push(banner(
                Level::Info,
                format!("No syntax colours: the file is larger than {megabytes} MB."),
                Vec::new(),
                cx,
            ));
        }
        // Section 6 of `docs/specs/languages-3.md`.
        if state.parse_stopped {
            banners.push(banner(
                Level::Info,
                "Colours are off: this file took longer than 5 s to parse. Reopen it to try again."
                    .into(),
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

/// A banner above the text: an icon, the text and the buttons. In a narrow split the buttons go to the next line,
/// so the text keeps a width that people can read.
fn banner(level: Level, text: String, buttons: Vec<Button>, cx: &App) -> AnyElement {
    let theme = Theme::global(cx);
    let (icon, color) = match level {
        Level::Info => (IconName::Info, theme.info),
        Level::Warning => (IconName::TriangleAlert, theme.warning),
    };
    h_flex()
        .w_full()
        .flex_none()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_1p5()
        .text_sm()
        .bg(color.opacity(0.1))
        .border_b_1()
        .border_color(color.opacity(0.4))
        .child(Icon::new(icon).size_4().flex_none().text_color(color))
        .child(div().flex_1().min_w(px(160.)).child(text))
        .children(buttons)
        .into_any_element()
}

/// The sign at the top right of the text, left of the minimap and the scrollbar: section 2 of
/// `docs/specs/diagnostics.md`. A click opens the Problems tool window when it exists.
fn sign_element(sign: Sign, minimap: Pixels, cx: &App) -> impl IntoElement {
    let theme = Theme::global(cx);
    let colors = theme::colors();
    let (icons, tooltip) = match sign {
        Sign::Waiting(service) => (
            vec![(IconName::LoaderCircle, theme.muted_foreground, None)],
            format!("{service} checks this file"),
        ),
        Sign::Counts {
            errors: 0,
            warnings: 0,
            weak_warnings: 0,
        } => (
            vec![(IconName::CircleCheck, theme.success, None)],
            "No problems".to_owned(),
        ),
        Sign::Counts {
            errors,
            warnings,
            weak_warnings,
        } => {
            let kinds = [
                (errors, IconName::CircleX, colors.error, "error"),
                (warnings, IconName::TriangleAlert, colors.warning, "warning"),
                (
                    weak_warnings,
                    IconName::TriangleAlert,
                    colors.weak_warning,
                    "weak warning",
                ),
            ];
            let kinds = kinds.into_iter().filter(|(count, ..)| *count > 0);
            let text: Vec<String> = kinds
                .clone()
                .map(|(count, _, _, name)| {
                    format!("{count} {name}{}", if count == 1 { "" } else { "s" })
                })
                .collect();
            let icons = kinds.map(|(count, icon, color, _)| (icon, color, Some(count)));
            (icons.collect(), text.join(", "))
        }
    };
    let tooltip = SharedString::from(tooltip);
    h_flex()
        .id("problems-sign")
        .absolute()
        .top(px(4.))
        .right(px(14.) + minimap)
        .gap_1p5()
        .px_1()
        .rounded_sm()
        .text_xs()
        .bg(theme
            .highlight_theme
            .style
            .editor_background
            .unwrap_or(theme.background))
        .children(icons.into_iter().map(|(icon, color, count)| {
            h_flex()
                .gap_0p5()
                .child(Icon::new(icon).size_3p5().text_color(color))
                .children(count.map(|count| count.to_string()))
        }))
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowFileProblems), cx))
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drop_old_popup(window, cx);
        self.drop_old_chooser(window, cx);
        let message = |text: String| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(Theme::global(cx).muted_foreground)
                .child(text)
                .into_any_element()
        };
        if self.loading.is_some() {
            return message("Loading…".into());
        }
        let (file, editor) = match &self.content {
            Content::File { file, editor } => (file.clone(), editor.clone()),
            Content::Failed(reason) => {
                return message(format!("Cannot open “{}”: {reason}.", self.name()));
            }
        };
        v_flex()
            .size_full()
            .on_action(
                cx.listener(|this, _: &find_bar::Find, window, cx| {
                    this.open_find(false, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &find_bar::Replace, window, cx| {
                this.open_find(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &find_bar::FindNext, window, cx| {
                this.find_step(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &find_bar::FindPrevious, window, cx| {
                this.find_step(false, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &find_bar::Close, window, cx| this.close_find(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ErrorDescription, _, cx| this.error_description(cx)))
            .on_action(
                cx.listener(|this, _: &QuickDocumentation, _, cx| this.quick_documentation(cx)),
            )
            .when(self.navigates(cx), |tab| {
                tab.on_action(cx.listener(|this, _: &GoToDeclaration, window, cx| {
                    this.navigate(Question::Declaration, window, cx)
                }))
                .on_action(cx.listener(|this, _: &GoToTypeDeclaration, window, cx| {
                    this.navigate(Question::TypeDeclaration, window, cx)
                }))
                .on_action(cx.listener(|this, _: &GoToImplementation, window, cx| {
                    this.navigate(Question::Implementation, window, cx)
                }))
                .on_action(cx.listener(|this, _: &ShowUsages, window, cx| {
                    this.navigate(Question::Usages, window, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &FindUsages, window, cx| this.find_usages(window, cx)),
                )
                .on_action(cx.listener(|this, _: &FindUsagesInFile, window, cx| {
                    this.highlight_usages(true, window, cx)
                }))
                .on_action(cx.listener(
                    |this, _: &HighlightUsagesInFile, window, cx| {
                        this.highlight_usages(false, window, cx)
                    },
                ))
            })
            // ⎋ first cancels a question at the caret, then closes a popup. The view gets it after them.
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.cancel_asked(cx) || this.escape_popup(cx) {
                    cx.stop_propagation();
                }
            }))
            // The next key closes a hint. A key of an action closes it through the view, if the action moves the
            // caret or edits.
            .on_key_down(cx.listener(|this, _: &KeyDownEvent, _, cx| this.close_hint(cx)))
            .children(self.banners(&file, cx))
            .children(self.find.clone())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(editor.clone())
                    .children(
                        file.read(cx)
                            .sign(cx)
                            .map(|sign| sign_element(sign, editor.read(cx).minimap_width(), cx)),
                    )
                    .children(self.popup_element(&editor, window, cx))
                    .children(self.chooser_element(&editor, window, cx))
                    .children(self.tip_element(cx)),
            )
            .into_any_element()
    }
}
