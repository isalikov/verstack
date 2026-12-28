//! The find bar of a tab: section 1.2 of `docs/specs/editing.md`. The editor owns the search. The bar has the fields
//! and the toggles, and draws the state that the editor gives.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    Disableable as _, Icon, Selectable as _, Sizable as _, Theme, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::{CloseFind, Editor, Seed};
use verstack_text::{Query, Search};

actions!(
    find,
    [
        /// ⌘F: opens the bar in find mode.
        Find,
        /// ⌘R: opens the bar in replace mode.
        Replace,
        /// ⌘G, and ⏎ or ↓ in the find field.
        FindNext,
        /// ⌘⇧G, and ⇧⏎ or ↑ in the find field.
        FindPrevious,
        /// ⏎ in the replace field.
        ReplaceMatch,
        ReplaceAll,
        ToggleMatchCase,
        ToggleWords,
        ToggleRegex,
        ToggleInSelection,
        /// ⇥ between the find field and the replace field.
        NextField,
        /// ⎋ in the bar.
        Close,
    ]
);

/// The key context of the bar.
pub const KEY_CONTEXT: &str = "FindBar";
pub const FIND_FIELD: &str = "FindField";
pub const REPLACE_FIELD: &str = "ReplaceField";

/// The last search of a window. A bar that opens starts with it, and ⌘G uses it while the bar is closed.
#[derive(Clone, Default)]
pub struct Memory(Rc<RefCell<Last>>);

#[derive(Clone, Default)]
struct Last {
    query: Query,
    replace: String,
}

impl Memory {
    /// The last search, if it has a text.
    pub fn query(&self) -> Option<Query> {
        let query = self.0.borrow().query.clone();
        (!query.text.is_empty()).then_some(query)
    }
}

pub struct FindBar {
    editor: Entity<Editor>,
    memory: Memory,
    find: Entity<InputState>,
    replace: Entity<InputState>,
    replace_mode: bool,
    query: Query,
    in_selection: bool,
    _subscriptions: Vec<Subscription>,
}

impl FindBar {
    pub fn new(
        editor: Entity<Editor>,
        memory: Memory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let last = memory.0.borrow().clone();
        let field = |placeholder: &'static str,
                     value: String,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
        let find = field("Find", last.query.text.clone(), window, cx);
        let replace = field("Replace", last.replace, window, cx);
        let subscriptions = vec![
            cx.subscribe(&find, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query.text = input.read(cx).value().to_string();
                    this.search(cx);
                }
            }),
            cx.subscribe(&replace, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.memory.0.borrow_mut().replace = text.clone();
                    this.editor
                        .update(cx, |editor, cx| editor.set_replacement(text, cx));
                }
            }),
            // The counter follows the selection and the matches of the view.
            cx.observe(&editor, |_, _, cx| cx.notify()),
        ];
        Self {
            editor,
            memory,
            find,
            replace,
            replace_mode: false,
            query: last.query,
            in_selection: false,
            _subscriptions: subscriptions,
        }
    }

    /// ⌘F or ⌘R, also on an open bar: the seed goes into the field, the search starts from the selection of now, and
    /// the find field gets the focus with all its text selected.
    pub fn open(&mut self, seed: Seed, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_mode = replace;
        match seed {
            Seed::Text(text) => {
                let text = if self.query.regex {
                    Search::escape(&text)
                } else {
                    text
                };
                self.query.text = text.clone();
                self.find
                    .update(cx, |input, cx| input.set_value(text, window, cx));
                // A scope of the seed alone has nothing to find.
                self.in_selection = false;
            }
            Seed::InSelection => self.in_selection = true,
            Seed::Keep => {}
        }
        self.memory.0.borrow_mut().query = self.query.clone();
        let query = self.query.clone();
        let replace = self.replace.read(cx).value().to_string();
        let in_selection = self.in_selection;
        self.editor.update(cx, |editor, cx| {
            editor.open_find(query, in_selection, replace, cx)
        });
        self.focus(window, cx);
        cx.notify();
    }

    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        [&self.find, &self.replace]
            .iter()
            .any(|input| input.read(cx).focus_handle(cx).contains_focused(window, cx))
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.find.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn step(&mut self, next: bool, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            if next {
                editor.find_next(None, cx)
            } else {
                editor.find_previous(None, cx)
            }
        });
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.memory.0.borrow_mut().query = self.query.clone();
        let query = self.query.clone();
        self.editor
            .update(cx, |editor, cx| editor.set_find_query(query, cx));
        cx.notify();
    }

    fn toggle_match_case(&mut self, _: &ToggleMatchCase, _: &mut Window, cx: &mut Context<Self>) {
        self.query.match_case = !self.query.match_case;
        self.search(cx);
    }

    fn toggle_words(&mut self, _: &ToggleWords, _: &mut Window, cx: &mut Context<Self>) {
        self.query.words = !self.query.words;
        self.search(cx);
    }

    fn toggle_regex(&mut self, _: &ToggleRegex, _: &mut Window, cx: &mut Context<Self>) {
        self.query.regex = !self.query.regex;
        self.search(cx);
    }

    fn toggle_in_selection(
        &mut self,
        _: &ToggleInSelection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_selection = !self.in_selection;
        let on = self.in_selection;
        self.editor
            .update(cx, |editor, cx| editor.set_in_selection(on, cx));
        cx.notify();
    }

    fn replace_match(&mut self, _: &ReplaceMatch, _: &mut Window, cx: &mut Context<Self>) {
        if self.replace_mode {
            self.editor.update(cx, |editor, cx| editor.replace(cx));
        }
    }

    fn replace_all(&mut self, _: &ReplaceAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.replace_mode {
            self.editor.update(cx, |editor, cx| editor.replace_all(cx));
        }
    }

    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replace_mode {
            return;
        }
        let to = if self.find.read(cx).focus_handle(cx).is_focused(window) {
            &self.replace
        } else {
            &self.find
        };
        to.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }
}

fn button(id: &'static str) -> Button {
    Button::new(id).ghost().xsmall()
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx);
        let state = self.editor.read(cx).find_state(cx);
        let toggle = |id: &'static str, icon: IconName, tooltip: &'static str, on: bool| {
            button(id)
                .icon(Icon::new(icon))
                .selected(on)
                .tooltip(tooltip)
        };
        let error_field = |field: Input, error: bool| {
            field.when(error, |field| {
                field
                    .border_color(theme.danger)
                    .bg(theme.danger.opacity(0.1))
            })
        };
        let query = &self.query;
        let toggles = h_flex()
            .gap_0p5()
            .child(
                toggle(
                    "match-case",
                    IconName::CaseSensitive,
                    "Match Case  ⌃⌥C",
                    query.match_case,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_match_case(&ToggleMatchCase, window, cx)
                })),
            )
            .child(
                toggle("words", IconName::WholeWord, "Words  ⌃⌥W", query.words).on_click(
                    cx.listener(|this, _, window, cx| this.toggle_words(&ToggleWords, window, cx)),
                ),
            )
            .child(
                toggle("regex", IconName::Regex, "Regex  ⌃⌥X", query.regex).on_click(
                    cx.listener(|this, _, window, cx| this.toggle_regex(&ToggleRegex, window, cx)),
                ),
            );
        let counter = div()
            .id("find-counter")
            .flex_none()
            .min_w(px(72.))
            .text_xs()
            .text_color(if state.error {
                theme.danger
            } else {
                theme.muted_foreground
            })
            .child(state.counter.clone())
            .when_some(state.pattern_error.clone(), |counter, error| {
                counter.tooltip(move |window, cx| Tooltip::new(error.clone()).build(window, cx))
            });
        let find_row = h_flex()
            .gap_1()
            .items_center()
            .child(
                div()
                    .key_context(FIND_FIELD)
                    .flex_1()
                    .min_w(px(140.))
                    .max_w(px(480.))
                    .child(error_field(
                        Input::new(&self.find).small().suffix(toggles),
                        state.error,
                    )),
            )
            .child(counter)
            .child(
                button("previous")
                    .icon(Icon::new(IconName::ChevronUp))
                    .tooltip("Previous Occurrence  ⇧⏎")
                    .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(
                button("next")
                    .icon(Icon::new(IconName::ChevronDown))
                    .tooltip("Next Occurrence  ⏎")
                    .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
            .child(
                toggle(
                    "in-selection",
                    IconName::SquareDashedText,
                    "In Selection",
                    self.in_selection,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_in_selection(&ToggleInSelection, window, cx)
                })),
            )
            .child(
                // The field takes the free space first, up to its width, and the button goes to the right edge.
                div().ml_auto().child(
                    button("close")
                        .icon(Icon::new(IconName::Close))
                        .tooltip("Close  ⎋")
                        // The tab owns the bar and closes it on this event of the editor, as for ⎋ in the text.
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.editor.update(cx, |_, cx| cx.emit(CloseFind))
                        })),
                ),
            );
        let read_only = "The file is read-only.";
        let replace_row = || {
            let disabled = state.read_only || state.replace_error.is_some();
            let tooltip = |text: &'static str| if state.read_only { read_only } else { text };
            h_flex()
                .gap_1()
                .items_center()
                .child(
                    div()
                        .id("replace-field")
                        .key_context(REPLACE_FIELD)
                        .flex_1()
                        .min_w(px(140.))
                        .max_w(px(480.))
                        .child(error_field(
                            Input::new(&self.replace).small(),
                            state.replace_error.is_some(),
                        ))
                        .when_some(state.replace_error.clone(), |field, error| {
                            field.tooltip(move |window, cx| {
                                Tooltip::new(error.clone()).build(window, cx)
                            })
                        }),
                )
                .child(
                    button("replace")
                        .label("Replace")
                        .disabled(disabled)
                        .tooltip(tooltip("Replace  ⏎"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.replace_match(&ReplaceMatch, window, cx)
                        })),
                )
                .child(
                    button("replace-all")
                        .label("Replace All")
                        .disabled(disabled)
                        .tooltip(tooltip("Replace All  ⌘⌥⏎"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.replace_all(&ReplaceAll, window, cx)
                        })),
                )
        };
        v_flex()
            .map(crate::keymap::edit_in_field)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::toggle_match_case))
            .on_action(cx.listener(Self::toggle_words))
            .on_action(cx.listener(Self::toggle_regex))
            .on_action(cx.listener(Self::toggle_in_selection))
            .on_action(cx.listener(Self::replace_match))
            .on_action(cx.listener(Self::replace_all))
            .on_action(cx.listener(Self::next_field))
            .w_full()
            .flex_none()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .child(find_row)
            .when(self.replace_mode, |bar| bar.child(replace_row()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gpui_kit::{AppContext as _, ClipboardItem, TestAppContext, VisualTestContext, base};
    use verstack_editor::actions as editor;

    use super::Find;
    use crate::workspace::{Start, Workspace};

    /// Mistake: an item of the Edit menu acts on the text behind the find field. The menu sends the actions of the
    /// editor, so the field must take them.
    #[test]
    fn the_edit_menu_acts_on_the_find_field() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        fs::write(&path, "text\n").unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let window = app.add_window(move |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(Start::Path(path), window, cx));
            base::Root::new(workspace, window, cx)
        });
        let workspace = window
            .read_with(&app, |root, _| root.view().clone().downcast::<Workspace>())
            .unwrap()
            .unwrap();
        app.run_until_parked();
        let cx = &mut VisualTestContext::from_window(window.into(), &app);
        cx.dispatch_action(Find);
        cx.run_until_parked();
        cx.simulate_input("abc");

        cx.dispatch_action(editor::SelectAll);
        cx.dispatch_action(editor::Cut);
        cx.run_until_parked();
        let clipboard =
            |cx: &mut VisualTestContext| cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(clipboard(cx).as_deref(), Some("abc"));
        cx.dispatch_action(editor::Undo);
        cx.write_to_clipboard(ClipboardItem::new_string("x".into()));
        cx.dispatch_action(editor::SelectAll);
        cx.dispatch_action(editor::Copy);
        cx.run_until_parked();
        assert_eq!(clipboard(cx).as_deref(), Some("abc"));

        let text = workspace.read_with(cx, |workspace, cx| {
            let file = workspace.active().unwrap().read(cx).file().unwrap();
            let snapshot = file.read(cx).buffer().read(cx).snapshot();
            snapshot.text(0..snapshot.len()).into_owned()
        });
        assert_eq!(text, "text\n");
    }
}
