//! The chooser: section 3 of `docs/specs/actions.md`. It has two layers, so that each later use takes what it needs:
//!
//! - [`Rows`]: the rows with their selection, keys, marks, grey rows and mouse, without a field and without a frame.
//!   Completion can take this layer alone: the editor is its field.
//! - [`Chooser`]: a field above the rows. The use puts it into its frame: Find Action into a dialog.

use std::ops::Range;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::{IndexPath, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::{icons, keymap};

gpui_kit::actions!(
    chooser,
    [
        SelectPrevious,
        SelectNext,
        PageUp,
        PageDown,
        Choose,
        Dismiss
    ]
);

/// The key context of the chooser, for the keys in `keymap.rs`.
pub const KEY_CONTEXT: &str = "Chooser";

/// The most rows that show; more rows scroll (2.6). ⇞ and ⇟ move by this many.
const PAGE: usize = 12;

/// The height of a row.
const ROW: Pixels = px(26.);

/// One row: a main text with marks, a muted note and detail, a muted text and keys at the right edge.
pub struct Row<T> {
    /// What the use gets when the person chooses the row.
    pub value: T,
    /// The file icon of a row that points into a file. An action has none.
    pub picture: Option<&'static str>,
    pub text: SharedString,
    /// Byte ranges of `text` in the highlight colour of lists.
    pub marks: Vec<Range<usize>>,
    /// A muted text after the main text, with its own marks: for example a search word that matched.
    pub note: Option<(SharedString, Vec<Range<usize>>)>,
    /// A muted text after the note: a group or a path.
    pub detail: SharedString,
    /// A muted text at the right edge: a line number.
    pub right: SharedString,
    /// The keys at the right edge. A key of more strokes shows its first stroke.
    pub keys: Vec<Keystroke>,
    /// Keys skip a grey row, and a click on it does nothing.
    pub grey: bool,
}

pub struct Section<T> {
    pub title: Option<SharedString>,
    pub rows: Vec<Row<T>>,
}

/// The first layer: the rows of a kit list. Its keys come from the owner, through [`Rows::step`] and
/// [`Rows::chosen`].
pub struct Rows<T> {
    sections: Vec<Section<T>>,
    selected: Option<IndexPath>,
    /// The text when no row is there.
    empty: SharedString,
}

impl<T: 'static> Rows<T> {
    pub fn new() -> Self {
        Rows {
            sections: Vec::new(),
            selected: None,
            empty: SharedString::default(),
        }
    }

    /// Puts new rows in the list, and selects the first row that is not grey.
    pub fn set(
        list: &mut ListState<Self>,
        sections: Vec<Section<T>>,
        empty: SharedString,
        window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        let rows = list.delegate_mut();
        rows.sections = sections;
        rows.empty = empty;
        let first = rows.enabled().next();
        list.set_selected_index(first, window, cx);
        list.scroll_to_item(IndexPath::default(), ScrollStrategy::Top, window, cx);
        cx.notify();
    }

    /// Moves the selection over the rows that are not grey. After the last row comes the first. A step of more than
    /// one row stops at the last row before it goes around.
    pub fn step(
        list: &mut ListState<Self>,
        step: isize,
        window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        let rows = list.delegate();
        let enabled: Vec<_> = rows.enabled().collect();
        let Some(last) = enabled.len().checked_sub(1) else {
            return;
        };
        let at = (rows.selected).and_then(|selected| enabled.iter().position(|&ix| ix == selected));
        let next = match at {
            None if step > 0 => 0,
            None => last,
            Some(at) if step > 0 && at == last => 0,
            Some(0) if step < 0 => last,
            Some(at) => at.saturating_add_signed(step).min(last),
        };
        let ix = enabled[next];
        list.set_selected_index(Some(ix), window, cx);
        list.scroll_to_item(ix, ScrollStrategy::Nearest, window, cx);
        cx.notify();
    }

    /// The value of the selected row, if it is not grey.
    pub fn chosen(&self) -> Option<&T> {
        let row = self.row(self.selected?)?;
        (!row.grey).then_some(&row.value)
    }

    fn row(&self, ix: IndexPath) -> Option<&Row<T>> {
        self.sections.get(ix.section)?.rows.get(ix.row)
    }

    /// The rows that are not grey, in order.
    fn enabled(&self) -> impl Iterator<Item = IndexPath> + '_ {
        self.sections
            .iter()
            .enumerate()
            .flat_map(|(section, rows)| {
                (rows.rows.iter().enumerate())
                    .filter(|(_, row)| !row.grey)
                    .map(move |(row, _)| IndexPath::default().section(section).row(row))
            })
    }
}

impl<T: 'static> ListDelegate for Rows<T> {
    type Item = ListItem;

    fn sections_count(&self, _: &App) -> usize {
        self.sections.len().max(1)
    }

    fn items_count(&self, section: usize, _: &App) -> usize {
        self.sections
            .get(section)
            .map_or(0, |section| section.rows.len())
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let row = self.row(ix)?;
        let theme = Theme::global(cx);
        let marked = |text: &SharedString, marks: &[Range<usize>]| {
            let mark = HighlightStyle {
                color: Some(theme.list_highlight_foreground),
                ..Default::default()
            };
            StyledText::new(text.clone())
                .with_highlights(marks.iter().map(|range| (range.clone(), mark)))
        };
        let muted = theme.muted_foreground;
        let item = ListItem::new(("chooser-row", ix.section * 100_000 + ix.row))
            .h(ROW)
            .py_0()
            .disabled(row.grey)
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .children(row.picture.map(icons::image))
                    // A long line of code gives the detail some room.
                    .child(
                        div()
                            .flex_none()
                            .max_w(relative(0.75))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(marked(&row.text, &row.marks)),
                    )
                    .children((row.note.as_ref()).map(|(note, marks)| {
                        div()
                            .flex_none()
                            .text_color(muted)
                            .child(marked(note, marks))
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(muted)
                            .child(row.detail.clone()),
                    )
                    .when(!row.right.is_empty(), |line| {
                        line.child(div().flex_none().text_color(muted).child(row.right.clone()))
                    })
                    .children(row.keys.iter().map(|key| Kbd::new(key.clone()))),
            );
        Some(item)
    }

    fn is_item_disabled(&self, ix: IndexPath, _: &App) -> bool {
        self.row(ix).is_some_and(|row| row.grey)
    }

    fn render_section_header(
        &mut self,
        section: usize,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<impl IntoElement> {
        let title = self.sections.get(section)?.title.clone()?;
        Some(
            div()
                .px_3()
                .pt_1()
                .text_xs()
                .text_color(Theme::global(cx).muted_foreground)
                .child(title),
        )
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        div()
            .h(ROW)
            .px_3()
            .flex()
            .items_center()
            .text_color(Theme::global(cx).muted_foreground)
            .child(self.empty.clone())
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        // The list selects a grey row on a click; the selection stays where it was.
        if !ix.is_some_and(|ix| self.row(ix).is_some_and(|row| row.grey)) {
            self.selected = ix;
        }
    }
}

pub enum ChooserEvent<T> {
    /// ⏎ or a click on a row that is not grey.
    Chosen(T),
    /// ⎋, or a click outside the chooser.
    Dismissed,
}

/// The rows and the empty text for a typed text.
type Fill<T> = Box<dyn FnMut(&str) -> (Vec<Section<T>>, SharedString)>;

/// The second layer: a field above the rows. The rows follow the text in the same frame.
pub struct Chooser<T: 'static> {
    field: Entity<InputState>,
    rows: Entity<ListState<Rows<T>>>,
    fill: Fill<T>,
    _subscriptions: Vec<Subscription>,
}

impl<T: Clone + 'static> EventEmitter<ChooserEvent<T>> for Chooser<T> {}

impl<T: Clone + 'static> Chooser<T> {
    /// `placeholder`: the text of the empty field, for example what the list is.
    pub fn new(
        text: &str,
        placeholder: &str,
        fill: impl FnMut(&str) -> (Vec<Section<T>>, SharedString) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder(placeholder.to_owned());
            field.set_value(text.to_owned(), window, cx);
            field
        });
        let rows = cx.new(|cx| ListState::new(Rows::new(), window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.fill(window, cx);
                }
            }),
            cx.subscribe_in(&rows, window, |this, _, event: &ListEvent, window, cx| {
                if let ListEvent::Confirm(_) = event {
                    this.rows.update(cx, |list, cx| {
                        let selected = list.delegate().selected;
                        list.set_selected_index(selected, window, cx)
                    });
                    this.choose(cx);
                }
            }),
            // A click on the rows gives the list the focus. The typing stays in the field.
            cx.on_focus(&rows.focus_handle(cx), window, |this, window, cx| {
                this.focus(window, cx)
            }),
        ];
        let mut chooser = Chooser {
            field,
            rows,
            fill: Box::new(fill),
            _subscriptions: subscriptions,
        };
        chooser.fill(window, cx);
        chooser
    }

    pub fn text(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// The focus of the field, where the typing goes.
    pub fn field_focus(&self, cx: &App) -> FocusHandle {
        self.field.read(cx).focus_handle(cx)
    }

    /// The field or the rows have the focus: a click on a row gives it to the rows for a moment.
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.field_focus(cx).is_focused(window) || self.rows.focus_handle(cx).is_focused(window)
    }

    /// Selects the text of the field, so that typing replaces it.
    pub fn select_text(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }

    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let (sections, empty) = (self.fill)(&text);
        self.rows
            .update(cx, |list, cx| Rows::set(list, sections, empty, window, cx));
    }

    fn step(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.rows
            .update(cx, |list, cx| Rows::step(list, step, window, cx));
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        let chosen = self.rows.read(cx).delegate().chosen().cloned();
        if let Some(value) = chosen {
            cx.emit(ChooserEvent::Chosen(value));
        }
    }
}

impl<T: Clone + 'static> Render for Chooser<T> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = PAGE as isize;
        keymap::edit_in_field(
            v_flex()
                .key_context(KEY_CONTEXT)
                .on_action(
                    cx.listener(|this, _: &SelectPrevious, window, cx| this.step(-1, window, cx)),
                )
                .on_action(cx.listener(|this, _: &SelectNext, window, cx| this.step(1, window, cx)))
                .on_action(
                    cx.listener(move |this, _: &PageUp, window, cx| this.step(-page, window, cx)),
                )
                .on_action(
                    cx.listener(move |this, _: &PageDown, window, cx| this.step(page, window, cx)),
                )
                .on_action(cx.listener(|this, _: &Choose, _, cx| this.choose(cx)))
                .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(ChooserEvent::Dismissed)))
                .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(ChooserEvent::Dismissed)))
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(Theme::global(cx).border)
                        .child(Input::new(&self.field).appearance(false)),
                )
                // The padding is inside the height.
                .child(
                    List::new(&self.rows)
                        .max_h(ROW * PAGE as f32 + px(8.))
                        .py_1(),
                ),
        )
    }
}
