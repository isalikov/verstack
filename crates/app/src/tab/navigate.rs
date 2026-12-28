//! The questions of `docs/specs/navigation.md` in a tab: Go to Declaration, Type Declaration and Implementation and
//! Show Usages at the caret (2.2, 2.3), the link under the mouse while ⌘ is held (2.5), and the chooser of places at
//! the caret.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{Theme, ThemeStyled as _, v_flex};
use gpui_kit::*;
use verstack_language::{Answer, Can, Place, Question, State, Targets, Unavailable};
use verstack_text::{Matcher, Version};

use super::{Content, OpenPlace, Tab};
use crate::chooser::{Chooser, ChooserEvent, Row, Section};
use crate::documents::OpenFile;
use crate::icons;
use crate::navigate::{self, Target};

/// After this time without an answer, the hint says that Verstack waits (2.2).
const SLOW: Duration = Duration::from_millis(500);
const WAITING: &str = "Waiting for rust-analyzer…";
/// The widest chooser, and the height of its field and padding, for the choice of a side.
const WIDTH: Pixels = px(600.);
const ROW: Pixels = px(26.);
const FRAME: Pixels = px(48.);

/// A question at the caret on its way. A drop cancels it, also the reads of the rows of its chooser.
pub(super) struct Asked {
    question: Question,
    offset: usize,
    version: Version,
    /// The question went again after an empty answer of a server that was ready, or that became ready.
    retried: bool,
    /// The hint says that the question waits until the server is ready: the close of the hint cancels it (2.2).
    waiting: bool,
    _answer: Task<()>,
    _slow: Task<()>,
    /// While the server loads: the question goes again when the server is ready.
    _ready: Option<Subscription>,
}

/// The question of the link under the mouse, for the word where the mouse is.
pub(super) struct Linking {
    word: Range<usize>,
    modifiers: Modifiers,
    version: Version,
    _answer: Task<()>,
}

/// The chooser of places, below or above the line of the caret.
pub(super) struct Choosing {
    chooser: Entity<Chooser<usize>>,
    targets: Rc<Vec<Target>>,
    anchor: usize,
    version: Version,
    below: Option<bool>,
    /// The place of the caret in the last frame where its line was on the screen.
    bounds: Option<Bounds<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

/// Find Usages ⌥F7 for the name at `offset` of the file: the Find tool window runs the search (5.2).
pub struct FindUsagesAt {
    pub file: Entity<OpenFile>,
    pub offset: usize,
    pub name: String,
}

/// The question of the keys of a link: ⌘ alone, ⇧⌘ or ⌥⌘ (2.1).
fn question_of(modifiers: Modifiers) -> Question {
    if modifiers.shift {
        Question::TypeDeclaration
    } else if modifiers.alt {
        Question::Implementation
    } else {
        Question::Declaration
    }
}

impl Tab {
    /// ⌘B, ⇧⌘B, ⌥⌘B and ⌥⌘F7 at the primary caret. A new question drops the old one.
    pub(super) fn navigate(
        &mut self,
        question: Question,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choosing = None;
        self.close_popup(cx);
        if let Some(offset) = self.caret(cx) {
            self.ask(question, offset, window, cx);
        }
    }

    /// ⌥F7 at the primary caret, or in the chooser of places for its name.
    pub(super) fn find_usages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let anchor = self.choosing.take().map(|choosing| choosing.anchor);
        if anchor.is_some() {
            self.focus(window, cx);
        }
        self.asked = None;
        self.close_popup(cx);
        let (Some(offset), Some(file)) = (anchor.or_else(|| self.caret(cx)), self.file().cloned())
        else {
            return;
        };
        if file.read(cx).service().is_none() {
            let text = self.not_running(cx);
            return self.show_note(offset, None, text, cx);
        }
        let name = self.word(offset, None, cx);
        cx.emit(FindUsagesAt { file, offset, name });
    }

    /// A hint at the caret, for example from Select In.
    pub fn hint(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(offset) = self.caret(cx) {
            self.show_note(offset, None, text.to_owned(), cx);
        }
    }

    /// Whether a language service handles the file of the tab: else the actions are grey.
    pub(super) fn navigates(&self, cx: &App) -> bool {
        self.file().is_some_and(|file| file.read(cx).handled())
    }

    fn ask(
        &mut self,
        question: Question,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Content::File { file, .. } = &self.content else {
            return;
        };
        let Some(service) = file.read(cx).service() else {
            self.asked = None;
            let text = self.not_running(cx);
            self.show_note(offset, None, text, cx);
            return;
        };
        let (path, snapshot) = (
            file.read(cx).real().to_path_buf(),
            file.read(cx).buffer().read(cx).snapshot(),
        );
        let version = snapshot.version();
        let answer = match question {
            Question::Usages => {
                let ask = service.usages(&path, &snapshot, offset, false);
                cx.spawn_in(window, async move |this, cx| {
                    let answer = ask.await;
                    this.update_in(cx, |this, window, cx| {
                        let answer = answer.map(|answer| Answer {
                            value: answer.value.map(|places| Targets {
                                asked: None,
                                places,
                            }),
                            version: answer.version,
                            complete: answer.complete,
                        });
                        this.answer(question, offset, version, answer, window, cx)
                    })
                    .ok();
                })
            }
            _ => {
                let ask = service.targets(&path, &snapshot, offset, question);
                cx.spawn_in(window, async move |this, cx| {
                    let answer = ask.await;
                    this.update_in(cx, |this, window, cx| {
                        let answer = answer.map(|answer| Answer {
                            value: Some(answer.value),
                            version: answer.version,
                            complete: answer.complete,
                        });
                        this.answer(question, offset, version, answer, window, cx)
                    })
                    .ok();
                })
            }
        };
        let slow = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if this
                    .asked
                    .as_ref()
                    .is_some_and(|asked| asked.offset == offset)
                {
                    this.show_note(offset, None, WAITING.into(), cx);
                }
            })
            .ok();
        });
        self.asked = Some(Asked {
            question,
            offset,
            version,
            retried: false,
            waiting: false,
            _answer: answer,
            _slow: slow,
            _ready: None,
        });
    }

    /// The answer of 2.3. `None` in the value: no symbol at the caret, for Usages.
    fn answer(
        &mut self,
        question: Question,
        offset: usize,
        version: Version,
        answer: Result<Answer<Option<Targets>>, Unavailable>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = |asked: &Asked| {
            asked.question == question && asked.offset == offset && asked.version == version
        };
        if !self.asked.as_ref().is_some_and(same) {
            return;
        }
        // Another view changed the text.
        if self.version(cx) != Some(version) {
            self.asked = None;
            return;
        }
        let name = self.word(offset, None, cx);
        let nothing = match question {
            Question::TypeDeclaration => "No type declaration here.".to_owned(),
            Question::Implementation => "No implementations here.".to_owned(),
            Question::Usages => format!("No usages of “{name}” found."),
            _ => "No declaration here.".to_owned(),
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(Unavailable::NotReady) => return self.wait(nothing, window, cx),
            Err(reason) => {
                self.asked = None;
                let text = match reason {
                    Unavailable::Outdated => "The code changed. Try again.".to_owned(),
                    Unavailable::Stopped => self.not_running(cx),
                    Unavailable::Failed(reason) => {
                        format!("rust-analyzer could not answer: {reason}")
                    }
                    Unavailable::NotReady | Unavailable::NotSupported => nothing,
                };
                return self.show_note(offset, None, text, cx);
            }
        };
        let Some(targets) = answer.value else {
            self.asked = None;
            return self.show_note(offset, None, "No symbol here.".into(), cx);
        };
        if targets.places.is_empty() && !answer.complete {
            return self.wait(nothing, window, cx);
        }
        let path = self.file().map(|file| file.read(cx).real().to_path_buf());
        // On the declaration, ⌘B shows its usages.
        if question == Question::Declaration
            && path.is_some_and(|path| targets.on_declaration(&path, answer.version, offset))
        {
            return self.ask(Question::Usages, offset, window, cx);
        }
        // The answer is here: the hint goes, and the question stays for the read of the rows.
        if let Some(asked) = &mut self.asked {
            asked.waiting = false;
        }
        if self.popup.is_some() {
            self.close_popup(cx);
        }
        // The answer is for the current version, so the range of the asked word is in the current text.
        let name = match targets.asked {
            Some(asked) => self.word(offset, Some(asked), cx),
            None => name,
        };
        let mut places = targets.places;
        match places.len() {
            0 => {
                self.asked = None;
                self.show_note(offset, None, nothing, cx);
            }
            1 => {
                self.asked = None;
                cx.emit(OpenPlace(places.remove(0)));
            }
            _ => self.read_rows(question, offset, name, places, window, cx),
        }
    }

    /// An empty answer while the server loads: the hint stays, and the question goes again when the server is ready.
    /// The state of the answer can be older than the state now, and `lsp` can leave out all places: if the server is
    /// ready, the question goes again once, and then the hint says that nothing is here.
    fn wait(&mut self, nothing: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else {
            return;
        };
        let (offset, retried) = (asked.offset, asked.retried);
        if self.server_ready(cx) {
            if retried {
                self.asked = None;
                return self.show_note(offset, None, nothing, cx);
            }
            return self.ask_again(window, cx);
        }
        self.show_note(offset, None, WAITING.into(), cx);
        let services = (self.workspace.as_ref().and_then(WeakEntity::upgrade))
            .and_then(|workspace| workspace.read(cx).services().cloned());
        let ready = services.map(|services| {
            cx.observe_in(&services, window, |this, _, window, cx| {
                if this.asked.is_some() && this.server_ready(cx) {
                    this.ask_again(window, cx);
                }
            })
        });
        if let Some(asked) = &mut self.asked {
            asked.waiting = true;
            asked._slow = Task::ready(());
            asked._ready = ready;
        }
    }

    pub(super) fn server_ready(&self, cx: &App) -> bool {
        (self.file().and_then(|file| file.read(cx).service()))
            .is_some_and(|service| matches!(service.status().state, State::Ready(_)))
    }

    /// The question at the caret goes again, and keeps its hint.
    fn ask_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else {
            return;
        };
        let (question, offset, waiting) = (asked.question, asked.offset, asked.waiting);
        self.ask(question, offset, window, cx);
        if let Some(asked) = &mut self.asked {
            asked.retried = true;
            asked.waiting = waiting;
        }
    }

    /// The hint of the question at the caret closed. A question that waits until the server is ready goes with it,
    /// so that the window does not jump later without a sign (2.2).
    pub(super) fn hint_closed(&mut self) {
        if self.asked.as_ref().is_some_and(|asked| asked.waiting) {
            self.asked = None;
        }
    }

    /// Makes the rows of the places in the background, then the chooser opens. On the UI thread only the work for
    /// each file: the text of an open document, the library, the path. No hint shows while the files are read.
    fn read_rows(
        &mut self,
        question: Question,
        offset: usize,
        name: String,
        places: Vec<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(documents), Some(file)) = (self.documents.clone(), self.file()) else {
            return;
        };
        let service = file.read(cx).service();
        let root = (self.workspace.as_ref().and_then(WeakEntity::upgrade))
            .and_then(|workspace| workspace.read(cx).root().map(ToOwned::to_owned));
        let files = navigate::files_of(
            &places,
            documents.read(cx),
            service.as_deref(),
            root.as_deref(),
            cx,
        );
        let read = cx.spawn_in(window, async move |this, cx| {
            let targets = cx
                .background_spawn(async move { navigate::rows(places, &files) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.choose(question, offset, &name, targets, window, cx)
            })
            .ok();
        });
        if let Some(asked) = &mut self.asked {
            asked._slow = Task::ready(());
            asked._answer = read;
        }
    }

    fn choose(
        &mut self,
        question: Question,
        offset: usize,
        name: &str,
        targets: Vec<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(version) = self.version(cx) else {
            return;
        };
        self.asked = None;
        let targets = Rc::new(targets);
        let title = navigate::title(question, name, targets.len());
        let noun = navigate::noun(question);
        let rows = targets.clone();
        // The file icons once, not for each key.
        let pictures: Vec<_> = (targets.iter())
            .map(|target| icons::of_path(&target.place.path))
            .collect();
        // 10,000 rows: each key matches the line texts, and each path once.
        let fill = move |typed: &str| {
            let terms: Vec<Matcher> = typed.split_whitespace().map(Matcher::new).collect();
            let mut path: Option<(&SharedString, Vec<bool>)> = None;
            let rows = (rows.iter().enumerate())
                .filter(|(_, target)| {
                    if path
                        .as_ref()
                        .is_none_or(|(detail, _)| *detail != &target.detail)
                    {
                        let matched = terms
                            .iter()
                            .map(|term| term.way(&target.detail).is_some())
                            .collect();
                        path = Some((&target.detail, matched));
                    }
                    let in_path = path.as_ref().map(|(_, matched)| matched);
                    (terms.iter().enumerate()).all(|(ix, term)| {
                        in_path.is_some_and(|matched| matched[ix])
                            || term.way(&target.text).is_some()
                    })
                })
                .map(|(ix, target)| Row {
                    value: ix,
                    picture: Some(pictures[ix]),
                    text: target.text.clone(),
                    marks: vec![target.name.clone()],
                    note: None,
                    detail: target.detail.clone(),
                    right: target.number.clone(),
                    keys: Vec::new(),
                    grey: false,
                })
                .collect();
            let empty = format!("No {noun} match “{typed}”.").into();
            (vec![Section { title: None, rows }], empty)
        };
        let chooser = cx.new(|cx| Chooser::new("", &title, fill, window, cx));
        let field = chooser.read(cx).field_focus(cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &chooser,
                window,
                |this, _, event: &ChooserEvent<usize>, window, cx| {
                    let chosen = match event {
                        ChooserEvent::Chosen(ix) => (this.choosing.as_ref())
                            .and_then(|choosing| choosing.targets.get(*ix))
                            .map(|target| target.place.clone()),
                        ChooserEvent::Dismissed => None,
                    };
                    this.choosing = None;
                    this.focus(window, cx);
                    if let Some(place) = chosen {
                        cx.emit(OpenPlace(place));
                    }
                    cx.notify();
                },
            ),
            // A change of the tab or a click elsewhere takes the focus: the chooser closes. A click on a row gives the
            // focus to the rows for a moment.
            cx.on_focus_out(&field, window, |_, _, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    if !this.chooser_focused(window, cx) {
                        this.choosing = None;
                        cx.notify();
                    }
                });
            }),
        ];
        chooser.update(cx, |chooser, cx| chooser.focus(window, cx));
        self.choosing = Some(Choosing {
            chooser,
            targets,
            anchor: offset,
            version,
            below: None,
            bounds: None,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    /// A move of the caret, an edit, or a loss of focus in the view cancels the question at the caret. A scroll does
    /// not.
    pub(super) fn check_asked(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else {
            return;
        };
        let (offset, version) = (asked.offset, asked.version);
        let focused = self
            .editor()
            .is_some_and(|editor| editor.read(cx).focus_handle(cx).is_focused(window));
        if !focused || self.version(cx) != Some(version) || self.caret(cx) != Some(offset) {
            self.asked = None;
        }
    }

    /// ⎋ cancels the question at the caret. Gives `false` without one.
    pub(super) fn cancel_asked(&mut self, cx: &mut Context<Self>) -> bool {
        if self.asked.take().is_none() {
            return false;
        }
        self.close_popup(cx);
        true
    }

    /// The mouse with the keys of a link over the text: the question for the word under it, once for each word.
    pub(super) fn link_hover(&mut self, at: Option<(usize, Modifiers)>, cx: &mut Context<Self>) {
        let Some((offset, modifiers)) = at else {
            self.linking = None;
            return;
        };
        let Content::File { file, editor } = &self.content else {
            return;
        };
        let snapshot = file.read(cx).buffer().read(cx).snapshot();
        let version = snapshot.version();
        // The offset comes from the last frame, which can show an older text.
        let offset = snapshot.clip(offset.min(snapshot.len()));
        if (self.linking.as_ref()).is_some_and(|linking| {
            linking.version == version
                && linking.modifiers == modifiers
                && linking.word.contains(&offset)
        }) {
            return;
        }
        let question = question_of(modifiers);
        let Some(service) = file
            .read(cx)
            .service()
            .filter(|service| service.can(question) == Can::Yes)
        else {
            self.linking = None;
            return;
        };
        let ask = service.targets(file.read(cx).real(), &snapshot, offset, question);
        let editor = editor.downgrade();
        let answer = cx.spawn(async move |_, cx| {
            let Ok(answer) = ask.await else {
                return;
            };
            if let (true, false, Some(range)) = (
                answer.complete,
                answer.value.places.is_empty(),
                answer.value.asked,
            ) {
                editor
                    .update(cx, |editor, cx| {
                        editor.set_link(range, answer.version, modifiers, cx)
                    })
                    .ok();
            }
        });
        self.linking = Some(Linking {
            word: snapshot.run_at(offset),
            modifiers,
            version,
            _answer: answer,
        });
    }

    /// A click on the link, or a middle click: the caret is there now.
    pub(super) fn follow(
        &mut self,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.linking = None;
        if self.navigates(cx) {
            self.navigate(question_of(modifiers), window, cx);
        }
    }

    /// The text of `range`, or of the name at `offset` without it, in the current text: for titles and hints.
    fn word(&self, offset: usize, range: Option<Range<usize>>, cx: &App) -> String {
        let Some(file) = self.file() else {
            return String::new();
        };
        let snapshot = file.read(cx).buffer().read(cx).snapshot();
        let range = range.filter(|range| range.end <= snapshot.len());
        let range = range.unwrap_or_else(|| navigate::name_at(&snapshot, offset));
        snapshot.text(range).into_owned()
    }

    /// The chooser closes when the text has a new version: its rows are old then.
    pub(super) fn drop_old_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let version = self.version(cx);
        if self
            .choosing
            .as_ref()
            .is_some_and(|choosing| Some(choosing.version) != version)
        {
            self.choosing = None;
            cx.defer_in(window, |this, window, cx| {
                this.focus(window, cx);
            });
        }
    }

    /// Whether the chooser has the focus.
    pub(super) fn chooser_focused(&self, window: &Window, cx: &App) -> bool {
        (self.choosing.as_ref())
            .is_some_and(|choosing| choosing.chooser.read(cx).has_focus(window, cx))
    }

    /// The chooser below the line of the caret, or above it if there is more room. It never covers the line.
    pub(super) fn chooser_element(
        &mut self,
        editor: &Entity<verstack_editor::Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let choosing = self.choosing.as_mut()?;
        if let Some(bounds) = editor.read(cx).bounds_of(choosing.anchor, window, cx) {
            choosing.bounds = Some(bounds);
        }
        let bounds = choosing.bounds?;
        let viewport = window.viewport_size();
        let rows = choosing.targets.len().min(12) as f32;
        let (above, below) = (bounds.top(), viewport.height - bounds.bottom());
        let below = *choosing
            .below
            .get_or_insert(below >= ROW * rows + FRAME || below >= above);
        let room = if below {
            viewport.height - bounds.bottom()
        } else {
            bounds.top()
        } - px(8.);
        let (y, anchor) = match below {
            true => (bounds.bottom(), Anchor::TopLeft),
            false => (bounds.top(), Anchor::BottomLeft),
        };
        let element = v_flex()
            .occlude()
            .popover_style(cx)
            .w(WIDTH.min(viewport.width - px(16.)))
            .max_h(room)
            .overflow_hidden()
            .text_color(Theme::global(cx).foreground)
            .child(choosing.chooser.clone());
        Some(
            deferred(
                anchored()
                    .position(point(bounds.left(), y))
                    .anchor(anchor)
                    .snap_to_window_with_margin(px(8.))
                    .child(element),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
