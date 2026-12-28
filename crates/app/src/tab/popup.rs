//! The problem popup, Error Description (⌘F1), Quick Documentation (F1) and the messages of a mark of the error
//! stripe: sections 2, 3 and 9 of `docs/specs/diagnostics.md`. The view tells where the mouse is; the tab keeps the
//! popups and draws them over it.

use std::{ops::Range, sync::Arc, time::Duration};

use gpui_kit::component::text::TextView;
use gpui_kit::component::{Theme, ThemeStyled as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_editor::{Editor, Hover};
use verstack_language::{Answer, At, Diagnostic, Documentation, Unavailable};
use verstack_text::Version;

use super::{Content, OpenPlace, Tab};
use crate::services::Services;
use crate::theme;

/// After the mouse leaves the problem and the popup, the popup waits this long before it closes.
const LEAVE: Duration = Duration::from_millis(300);
/// The most problems that a popup or the messages of a mark show.
const MOST: usize = 5;
/// The most lines of a full text that the popup shows.
const FULL_LINES: usize = 200;
/// The links of a problem to its related places and to its full text, with the indexes after them.
const RELATED: &str = "verstack:related/";
const FULL: &str = "verstack:full/";
/// Quick Documentation that comes sooner opens without the loading text.
const LOADING: Duration = Duration::from_millis(300);

pub(super) struct Popup {
    body: Body,
    /// The text that the offsets belong to. A reload or an edit in another view gives the text a new version without
    /// a close of the popup, so each frame compares it first.
    version: Version,
    /// The character that the popup belongs to.
    anchor: usize,
    /// The ranges in the text of the view that keep the popup while the mouse is over them.
    ranges: Vec<Range<usize>>,
    /// The window x where the popup starts: the mouse. `None`: the caret at `anchor`.
    x: Option<Pixels>,
    /// Below the line or above it: chosen at the first frame, and it does not change while the popup is open.
    below: Option<bool>,
    /// The mouse is over the popup, or over its ranges in the view. A popup that a key opens waits for the first
    /// move of the mouse.
    hovered: bool,
    over: bool,
    /// The close that waits after the mouse left the ranges and the popup.
    leaving: Option<Task<()>>,
}

enum Body {
    /// The problems at the place, the highest kind first, and the labels of their related places, "lib.rs:12". A
    /// place that contains the problem has no label. `full`: the problem whose full text shows in place of the list.
    Problems {
        items: Vec<Diagnostic>,
        labels: Vec<Vec<Option<String>>>,
        full: Option<usize>,
    },
    /// Quick Documentation as Markdown, or a note as plain text.
    Documentation { text: SharedString, note: bool },
}

/// A question for Quick Documentation on its way. A drop cancels it.
pub(super) struct Asking {
    anchor: usize,
    version: Version,
    /// F1 or ⌃J, not the mouse.
    keyboard: bool,
    _answer: Task<()>,
    _loading: Task<()>,
}

impl Popup {
    /// Whether the mouse over this character is still at the popup.
    fn covers(&self, offset: usize) -> bool {
        self.anchor == offset || self.ranges.iter().any(|range| range.contains(&offset))
    }

    fn mouse_changed(&mut self, cx: &mut Context<Tab>) {
        if self.hovered || self.over {
            self.leaving = None;
        } else if self.leaving.is_none() {
            self.leaving = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LEAVE).await;
                this.update(cx, |this, cx| this.close_popup(cx)).ok();
            }));
        }
    }
}

impl Tab {
    pub(super) fn hover(&mut self, hover: &Hover, window: &mut Window, cx: &mut Context<Self>) {
        match hover {
            Hover::Moved(offset) => {
                if self.tip.take().is_some() {
                    cx.notify();
                }
                // The mouse left the character of its question.
                if (self.asking.as_ref())
                    .is_some_and(|asking| !asking.keyboard && Some(asking.anchor) != *offset)
                {
                    self.asking = None;
                }
                if let Some(popup) = &mut self.popup {
                    popup.over = offset.is_some_and(|offset| popup.covers(offset));
                    popup.mouse_changed(cx);
                }
            }
            Hover::Rested(offset) => {
                let x = Some(window.mouse_position().x);
                if !self
                    .popup
                    .as_ref()
                    .is_some_and(|popup| popup.covers(*offset))
                    && !self.open_problems(*offset, x, cx)
                {
                    self.ask_documentation(*offset, x, false, cx);
                }
            }
            Hover::Mark { problems, at } => {
                self.tip = Some((problems.clone(), *at));
                cx.notify();
            }
            Hover::Visited(offset) => {
                self.open_problems(*offset, None, cx);
            }
            Hover::Close => {
                // A move of the caret or an edit cancels a question on its way.
                self.asking = None;
                self.linking = None;
                self.check_asked(window, cx);
                // A press in the popup takes the focus from the view: the popup stays for a selection and ⌘C.
                if !self.popup_focus.contains_focused(window, cx) {
                    self.close_popup(cx);
                }
                if self.tip.take().is_some() {
                    cx.notify();
                }
            }
            Hover::Link(at) => self.link_hover(*at, cx),
            Hover::Follow(modifiers) => self.follow(*modifiers, window, cx),
        }
    }

    /// The next key closes a hint: a one-line note at the caret.
    pub(super) fn close_hint(&mut self, cx: &mut Context<Self>) {
        if let Some(Popup {
            body: Body::Documentation { note: true, .. },
            ..
        }) = &self.popup
        {
            self.close_popup(cx);
        }
    }

    /// ⌘F1: the popup at the caret. With the popup open, the full text of its first problem that has one.
    pub(super) fn error_description(&mut self, cx: &mut Context<Self>) {
        if let Some(Popup {
            body: Body::Problems { items, full, .. },
            ..
        }) = &mut self.popup
            && full.is_none()
            && let Some(index) = items.iter().position(|item| item.full_text.is_some())
        {
            *full = Some(index);
            cx.notify();
            return;
        }
        if let Some(caret) = self.caret(cx) {
            self.open_problems(caret, None, cx);
        }
    }

    /// F1, ⌃J: Quick Documentation at the caret (section 9).
    pub(super) fn quick_documentation(&mut self, cx: &mut Context<Self>) {
        if let Some(caret) = self.caret(cx) {
            self.ask_documentation(caret, None, true, cx);
        }
    }

    pub(super) fn caret(&self, cx: &mut Context<Self>) -> Option<usize> {
        let editor = self.editor()?.clone();
        Some(editor.update(cx, |editor, cx| editor.caret(cx)))
    }

    pub(super) fn version(&self, cx: &App) -> Option<Version> {
        let Content::File { file, .. } = &self.content else {
            return None;
        };
        Some(file.read(cx).buffer().read(cx).document().version())
    }

    /// Call it before each use of the offsets of the popup: the popup and a question on its way go away when the
    /// text has a new version. A focus in the popup goes back to the view.
    pub(super) fn drop_old_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let version = self.version(cx);
        if self
            .asking
            .as_ref()
            .is_some_and(|asking| Some(asking.version) != version)
        {
            self.asking = None;
        }
        if self
            .popup
            .as_ref()
            .is_none_or(|popup| Some(popup.version) == version)
        {
            return;
        }
        self.popup = None;
        if self.popup_focus.contains_focused(window, cx) {
            cx.defer_in(window, |this, window, cx| {
                this.focus(window, cx);
            });
        }
    }

    /// Asks the service of the file. If the answer takes longer than [`LOADING`], F1 shows a loading text in its
    /// place. The mouse shows only documentation, no notes.
    fn ask_documentation(
        &mut self,
        anchor: usize,
        x: Option<Pixels>,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) {
        let Content::File { file, .. } = &self.content else {
            return;
        };
        let Some(ask) = file.read(cx).documentation(anchor, cx) else {
            if keyboard {
                let text = self.not_running(cx);
                self.show_note(anchor, x, text, cx);
            }
            return;
        };
        let Some(version) = self.version(cx) else {
            return;
        };
        // With another version of the text, the answer and the loading text show nothing.
        let answer = cx.spawn(async move |this, cx| {
            let answer = ask.await;
            this.update(cx, |this, cx| {
                if this.version(cx) == Some(version) {
                    this.documentation_answer(anchor, x, keyboard, answer, cx)
                }
            })
            .ok();
        });
        let loading = match keyboard {
            true => cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOADING).await;
                this.update(cx, |this, cx| {
                    if this.version(cx) == Some(version) {
                        this.show_note(anchor, x, "Loading documentation…".into(), cx)
                    }
                })
                .ok();
            }),
            false => Task::ready(()),
        };
        self.asking = Some(Asking {
            anchor,
            version,
            keyboard,
            _answer: answer,
            _loading: loading,
        });
    }

    fn documentation_answer(
        &mut self,
        anchor: usize,
        x: Option<Pixels>,
        keyboard: bool,
        answer: Result<Answer<Option<Documentation>>, Unavailable>,
        cx: &mut Context<Self>,
    ) {
        self.asking = None;
        let note: String = match answer {
            Ok(Answer {
                value: Some(documentation),
                ..
            }) => {
                // The range of the name keeps the popup while the mouse is over it.
                let text = documentation.markdown.to_string().into();
                let body = Body::Documentation { text, note: false };
                self.show(body, anchor, vec![documentation.range], x, cx);
                return;
            }
            Ok(Answer {
                complete: false, ..
            })
            | Err(Unavailable::NotReady) => {
                "Documentation is available after rust-analyzer loads the project.".into()
            }
            Ok(_) | Err(Unavailable::NotSupported | Unavailable::Outdated) => {
                "No documentation here.".into()
            }
            Err(Unavailable::Stopped) => self.not_running(cx),
            Err(Unavailable::Failed(reason)) => format!("rust-analyzer could not answer: {reason}"),
        };
        if keyboard {
            self.show_note(anchor, x, note, cx);
        }
    }

    /// The text of section 7 when no service answers for the file.
    pub(super) fn not_running(&self, cx: &App) -> String {
        let workspace = self.workspace.as_ref().and_then(WeakEntity::upgrade);
        let services = (workspace.as_ref())
            .and_then(|workspace| workspace.read(cx).services())
            .map(|services| services.read(cx));
        Services::not_running(services)
            .unwrap_or("No language service for this file.")
            .into()
    }

    pub(super) fn show_note(
        &mut self,
        anchor: usize,
        x: Option<Pixels>,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let body = Body::Documentation {
            text: text.into(),
            note: true,
        };
        self.show(body, anchor, Vec::new(), x, cx);
    }

    /// A new popup in the current text. In place of a popup at the same character it keeps the side and the state of
    /// the mouse: the answer replaces the loading text in place.
    fn show(
        &mut self,
        body: Body,
        anchor: usize,
        ranges: Vec<Range<usize>>,
        x: Option<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(version) = self.version(cx) else {
            return;
        };
        let old = (self.popup.take()).filter(|old| old.anchor == anchor && old.version == version);
        self.popup = Some(Popup {
            body,
            version,
            anchor,
            ranges,
            x: old.as_ref().map_or(x, |old| old.x),
            below: old.as_ref().and_then(|old| old.below),
            hovered: old.as_ref().is_some_and(|old| old.hovered),
            over: old.as_ref().map_or(x.is_some(), |old| old.over),
            leaving: None,
        });
        cx.notify();
    }

    /// The focus left the popup and did not go back to the view: for example ⌘1 after a selection in the popup.
    pub(super) fn popup_focus_out(&mut self, window: &Window, cx: &mut Context<Self>) {
        let editor = self.editor().map(|editor| editor.read(cx).focus_handle(cx));
        if !editor.is_some_and(|editor| editor.is_focused(window)) {
            self.close_popup(cx);
        }
    }

    /// Opens the popup at the problems at the character at `anchor`. Without a problem there, nothing opens, and
    /// the result is `false`.
    fn open_problems(&mut self, anchor: usize, x: Option<Pixels>, cx: &mut Context<Self>) -> bool {
        let Content::File { file, .. } = &self.content else {
            return false;
        };
        let file = file.read(cx);
        let mut items = file.buffer().read(cx).problems_at(anchor);
        if items.is_empty() {
            return false;
        }
        items.truncate(MOST);
        let Some(documents) = &self.documents else {
            return false;
        };
        let documents = documents.read(cx);
        let labels = items
            .iter()
            .map(|(_, item)| {
                item.related
                    .iter()
                    .map(|related| {
                        let place = &related.place;
                        // For a mistake in a macro call, rust-analyzer names the call too.
                        let own = place.path == file.real()
                            && matches!(&place.at, At::Open { range, .. }
                                if range.start <= item.range.start && item.range.end <= range.end);
                        let name = place.path.file_name()?.to_string_lossy();
                        let line = documents.line_of(place, cx)?;
                        (!own).then(|| format!("{name}:{}", line + 1))
                    })
                    .collect()
            })
            .collect();
        let (ranges, items) = items.into_iter().unzip();
        let body = Body::Problems {
            items,
            labels,
            full: None,
        };
        self.popup = None;
        self.show(body, anchor, ranges, x, cx);
        true
    }

    /// ⎋ with a popup open closes only the popup.
    pub(super) fn escape_popup(&mut self, cx: &mut Context<Self>) -> bool {
        if self.popup.is_none() {
            return false;
        }
        self.close_popup(cx);
        true
    }

    pub(super) fn close_popup(&mut self, cx: &mut Context<Self>) {
        self.asking = None;
        if self.popup.take().is_some() {
            self.hint_closed();
            cx.notify();
        }
    }

    fn popup_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let Some(popup) = &mut self.popup else {
            return;
        };
        popup.hovered = hovered;
        popup.mouse_changed(cx);
    }

    /// A click on a link of the popup: a related place, the full text, or the page of a code in the browser.
    fn link(&mut self, url: &str, cx: &mut Context<Self>) {
        let Some(Popup {
            body: Body::Problems { items, full, .. },
            ..
        }) = &mut self.popup
        else {
            open_link(url, cx);
            return;
        };
        let indexes =
            |rest: &str| -> Vec<usize> { rest.split('/').filter_map(|i| i.parse().ok()).collect() };
        if let Some(rest) = url.strip_prefix(FULL) {
            *full = indexes(rest).first().copied();
            cx.notify();
        } else if let Some(rest) = url.strip_prefix(RELATED) {
            if let [item, place] = indexes(rest)[..]
                && let Some(related) = items.get(item).and_then(|item| item.related.get(place))
            {
                let place = related.place.clone();
                self.close_popup(cx);
                cx.emit(OpenPlace(place));
            }
        } else {
            open_link(url, cx);
        }
    }

    /// The popup over the view, while its character is on the screen.
    pub(super) fn popup_element(
        &mut self,
        editor: &Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = cx.entity();
        let popup = self.popup.as_mut()?;
        let bounds = editor.read(cx).bounds_of(popup.anchor, window, cx)?;
        let height = window.viewport_size().height;
        let (above, below) = (bounds.top(), height - bounds.bottom());
        let below = *popup
            .below
            .get_or_insert(below >= px(200.) || below >= above);
        let room = if below {
            height - bounds.bottom()
        } else {
            bounds.top()
        } - px(8.);
        let x = popup.x.unwrap_or(bounds.left());
        let y = if below { bounds.bottom() } else { bounds.top() };
        let muted = Theme::global(cx).muted_foreground;
        let (content, width, height): (Vec<AnyElement>, _, _) = match &popup.body {
            Body::Documentation { text, note: true } => (
                vec![
                    div()
                        .text_color(muted)
                        .child(text.clone())
                        .into_any_element(),
                ],
                px(600.),
                px(400.),
            ),
            Body::Documentation { text, note: false } => (
                vec![
                    TextView::markdown("documentation", text.clone())
                        .selectable(true)
                        // Section 9: documentation sends no requests to the network.
                        .image_source(|_| {
                            ImageSource::Custom(Arc::new(|_, _| {
                                Some(Err(ImageCacheError::Asset("images do not load".into())))
                            }))
                        })
                        .on_link_click(|url, _, _, cx| open_link(url, cx))
                        // In place of the name of the language at the corner of each code block.
                        .code_block_actions(|_, _, _| div())
                        .into_any_element(),
                ],
                px(600.),
                px(400.),
            ),
            Body::Problems {
                items,
                full: Some(index),
                ..
            } => (
                (items.get(*index))
                    .and_then(|item| item.full_text.clone())
                    .map(|text| {
                        TextView::markdown("full-text", code_block(&text))
                            .selectable(true)
                            .into_any_element()
                    })
                    .into_iter()
                    .collect(),
                px(640.),
                Pixels::MAX,
            ),
            Body::Problems {
                items,
                labels,
                full: None,
            } => (
                items
                    .iter()
                    .zip(labels)
                    .enumerate()
                    .map(|(index, (item, labels))| {
                        let tab = tab.clone();
                        h_flex()
                            .items_start()
                            .gap_2()
                            .child(theme::severity_icon(item.severity).mt(px(2.)))
                            .child(
                                div().flex_1().min_w_0().child(
                                    TextView::markdown(
                                        ("problem", index),
                                        markdown(index, item, labels),
                                    )
                                    .selectable(true)
                                    .on_link_click(
                                        move |url, _, _, cx| {
                                            tab.update(cx, |tab, cx| tab.link(url, cx))
                                        },
                                    ),
                                ),
                            )
                            .into_any_element()
                    })
                    .collect(),
                px(640.),
                Pixels::MAX,
            ),
        };
        let element = v_flex()
            .id("problem-popup")
            .track_focus(&self.popup_focus)
            .occlude()
            .popover_style(cx)
            .max_w(width)
            .max_h(room.min(height))
            .overflow_y_scroll()
            .p_2()
            .gap_2()
            .text_sm()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.popup_hovered(*hovered, cx)))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_popup(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_popup(cx);
                    this.focus(window, cx);
                }
            }))
            .children(content);
        let anchor = if below {
            Anchor::TopLeft
        } else {
            Anchor::BottomLeft
        };
        Some(
            deferred(
                anchored()
                    .position(point(x, y))
                    .anchor(anchor)
                    .snap_to_window_with_margin(px(8.))
                    .child(element),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// The messages of the mark under the mouse, left of the mark.
    pub(super) fn tip_element(&self, cx: &App) -> Option<AnyElement> {
        let (problems, at) = self.tip.as_ref()?;
        let muted = Theme::global(cx).muted_foreground;
        let rows = problems.iter().take(MOST).map(|item| {
            let first = item.message.lines().next().unwrap_or_default().to_owned();
            h_flex()
                .gap_2()
                .child(theme::severity_icon(item.severity))
                .child(div().truncate().child(first))
        });
        let more = problems.len().saturating_sub(MOST);
        let element = v_flex()
            .popover_style(cx)
            .max_w(px(560.))
            .p_2()
            .gap_1()
            .text_sm()
            .children(rows)
            .when(more > 0, |tip| {
                tip.child(div().text_color(muted).child(format!("and {more} more")))
            });
        Some(
            deferred(
                anchored()
                    .position(point(at.x - px(4.), at.y))
                    .anchor(Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(element),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// Opens a link of a popup in the browser. Only a web link: `open_url` starts the program of any scheme, for example
/// `file://`, and the documentation of any crate can hold any link.
fn open_link(url: &str, cx: &mut App) {
    let web = ["https://", "http://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    if web {
        cx.open_url(url);
    }
}

/// One problem as Markdown: the message as plain text, the code as a link, the related places and the link to the
/// full text.
fn markdown(index: usize, item: &Diagnostic, labels: &[Option<String>]) -> String {
    let mut text = plain(&item.message);
    if let Some(code) = &item.code {
        text += "\n\n";
        text += &match &code.url {
            Some(url) => format!("[{}](<{url}>)", plain(&code.name)),
            None => plain(&code.name),
        };
    }
    let places: Vec<String> = item
        .related
        .iter()
        .zip(labels)
        .enumerate()
        .filter_map(|(place, (related, label))| {
            let label = label.as_ref()?;
            Some(format!(
                "[{label}]({RELATED}{index}/{place}): {}",
                plain(&related.message)
            ))
        })
        .collect();
    if !places.is_empty() {
        text += "\n\n";
        text += &places.join("  \n");
    }
    if item.full_text.is_some() {
        text += &format!("\n\n[Show full text]({FULL}{index})");
    }
    text
}

/// Text that Markdown shows as it is: each ASCII punctuation character escaped, and each line break kept.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("  \n"),
            c if c.is_ascii_punctuation() => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// A full text as a block of code, at most [`FULL_LINES`] lines. The fence is longer than each run of backticks in it.
fn code_block(text: &str) -> String {
    let text: Vec<&str> = text.lines().take(FULL_LINES).collect();
    let text = text.join("\n");
    let run = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(run.max(2) + 1);
    format!("{fence}\n{text}\n{fence}")
}
