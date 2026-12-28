//! The usages of the name at the caret in one view: section 6 of `docs/specs/navigation.md`. The owner of the view
//! asks the language service when the caret rests. The view keeps the ranges for one version of the text, draws them
//! and moves none of them: an edit drops them.

use std::ops::Range;
use std::time::Duration;

use gpui_kit::{App, Context, EventEmitter, FocusHandle, Global, Task, WeakFocusHandle, Window};
use verstack_text::{Selection, Selections, Snapshot, Version};

use super::{Editor, range};
use crate::problems::Rows;

/// How long the primary caret rests before the view asks: our choice in section 6.
const REST: Duration = Duration::from_millis(100);
/// The rest after an edit. It is longer, so that the ranges do not come and go at each name that a person types.
const REST_AFTER_EDIT: Duration = Duration::from_millis(500);

/// One usage of the name, in the text of one version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub range: Range<usize>,
    /// A write, such as a `let` binding or an assignment. Else a read, or a usage without a kind.
    pub write: bool,
}

/// The primary caret of the view with the focus rested at `offset` of the text at `version`, alone and without a
/// selection. The owner asks for the usages there and gives them to [`Editor::show_usages`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskUsages {
    pub offset: usize,
    pub version: Version,
}

impl EventEmitter<AskUsages> for Editor {}

/// The focus of each view, so that a view knows when another view has the focus.
#[derive(Default)]
struct Views(Vec<WeakFocusHandle>);

impl Global for Views {}

/// A new view with this focus.
pub(super) fn add_view(focus: &FocusHandle, cx: &mut App) {
    let views = &mut cx.default_global::<Views>().0;
    views.retain(|view| view.upgrade().is_some());
    views.push(focus.downgrade());
}

/// The usage ranges of a view.
pub(crate) struct Usages {
    pub version: Version,
    /// The place of the caret at the question. On `fn` or `return` the ranges can leave it out.
    pub at: usize,
    /// Sorted by start, without overlaps.
    pub list: Vec<Usage>,
    /// Highlight Usages in File: the ranges stay until ⎋ or an edit.
    pub kept: bool,
    /// A new number for each list, for the marks on the scrollbar.
    pub id: u64,
}

impl Usages {
    /// Whether the ranges stay in the text at `version`, with the primary caret at `caret`, alone and without a
    /// selection (`None`: more carets or a selection). Kept ranges stay. Other ranges stay while the caret is at the
    /// place of the question or in a range.
    pub fn stay(&self, caret: Option<usize>, version: Version) -> bool {
        version == self.version
            && (self.kept || caret.is_some_and(|caret| caret == self.at || self.contains(caret)))
    }

    /// Whether `offset` is in a range or at one of its ends: the caret after `v` is on `v`.
    pub fn contains(&self, offset: usize) -> bool {
        let i = self.list.partition_point(|usage| usage.range.end < offset);
        (self.list.get(i)).is_some_and(|usage| usage.range.start <= offset)
    }

    /// The usages that touch `range`.
    pub fn touching(&self, range: Range<usize>) -> &[Usage] {
        let first = (self.list).partition_point(|usage| usage.range.end < range.start);
        let last = (self.list).partition_point(|usage| usage.range.start <= range.end);
        &self.list[first..last.max(first)]
    }
}

/// A mark of usages on the scrollbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UsageMark {
    /// From the top of the stripe, in pixels.
    pub top: f32,
    /// A usage on the pixel row writes.
    pub write: bool,
}

/// The marks of `usages` on a stripe of `height` pixels, where a line takes `line_scale` pixels: one for each pixel
/// row, as for problems. A write wins over a read.
pub(crate) fn stripe(
    usages: &[Usage],
    snapshot: &Snapshot,
    height: f32,
    line_scale: f32,
) -> Vec<UsageMark> {
    let mut rows = Rows::new(snapshot, height, line_scale);
    let mut marks: Vec<UsageMark> = Vec::new();
    for usage in usages {
        let top = rows.top(usage.range.start);
        match marks.last_mut() {
            Some(mark) if mark.top == top => mark.write |= usage.write,
            _ => marks.push(UsageMark {
                top,
                write: usage.write,
            }),
        }
    }
    marks
}

impl Editor {
    /// The primary caret, if it is the only one and has no selection.
    fn caret_alone(&self) -> Option<usize> {
        let primary = self.selections.primary();
        (self.selections.all().len() == 1 && primary.tail == primary.caret).then_some(primary.caret)
    }

    /// Each frame calls it. It drops the ranges that do not stay. While another view has the focus, the ranges go as
    /// if the caret left them, and kept ranges stay. While the focus is outside all views, for example in a tool
    /// window, the tree or a bar, all ranges stay. If the caret moved, the text changed or the view got the focus, it
    /// starts the wait for a rest of the caret, a longer one after an edit. Inside the ranges the caret asks nothing:
    /// the name is the same.
    pub(crate) fn watch_caret(&mut self, window: &Window, cx: &mut Context<Self>) {
        let focused = self.focus.is_focused(window);
        // Each view adds itself at its start.
        let views = &cx.global::<Views>().0;
        let elsewhere = !focused
            && (window.focused(cx)).is_some_and(|focus| views.iter().any(|view| *view == focus));
        let alone = self.caret_alone().filter(|_| !elsewhere);
        let version = self.version;
        if (self.usages.as_ref()).is_some_and(|usages| !usages.stay(alone, version)) {
            self.usages = None;
        }
        let place = (alone, version, focused);
        if self.caret_place == Some(place) {
            return;
        }
        let gained = focused && !self.caret_place.is_some_and(|(_, _, focused)| focused);
        let edited = self.caret_place.is_some_and(|(_, old, _)| old != version);
        let rest = if edited { REST_AFTER_EDIT } else { REST };
        self.caret_place = Some(place);
        let quiet = self.usages.as_ref().is_some_and(|usages| {
            usages.kept || (!gained && alone.is_some_and(|caret| usages.contains(caret)))
        });
        self.usage_rest = match alone {
            Some(offset) if focused && !quiet => cx.spawn(async move |this, cx| {
                cx.background_executor().timer(rest).await;
                this.update(cx, |this, cx| {
                    let now = this.buffer.read(cx).document().version();
                    if this.caret_alone() == Some(offset) && now == version {
                        cx.emit(AskUsages { offset, version });
                    }
                })
                .ok();
            }),
            _ => Task::ready(()),
        };
    }

    /// The answer to [`AskUsages`]. Nothing changes if the caret moved since the question, the text changed, or kept
    /// ranges stay.
    pub fn show_usages(
        &mut self,
        offset: usize,
        version: Version,
        list: Vec<Usage>,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        if self.caret_alone() != Some(offset)
            || version != self.version
            || self.usages.as_ref().is_some_and(|usages| usages.kept)
        {
            return;
        }
        self.set_usages(offset, list, false, cx);
    }

    /// Highlight Usages in File: the usages of the name at `offset` of the text at `version` stay until ⎋ or an edit.
    /// `select_first`: Find Usages in File, which also selects the first range of the file.
    pub fn keep_usages(
        &mut self,
        offset: usize,
        version: Version,
        list: Vec<Usage>,
        select_first: bool,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        if version != self.version {
            return;
        }
        self.set_usages(offset, list, true, cx);
        let first = self
            .usages
            .as_ref()
            .map(|usages| usages.list[0].range.clone());
        if select_first && let Some(first) = first {
            self.select_usage(first, cx);
        }
    }

    fn set_usages(&mut self, at: usize, mut list: Vec<Usage>, kept: bool, cx: &mut Context<Self>) {
        list.sort_unstable_by_key(|usage| (usage.range.start, usage.range.end));
        list.dedup_by(|next, kept| next.range.start < kept.range.end);
        self.usage_lists += 1;
        self.usages = (!list.is_empty()).then_some(Usages {
            version: self.version,
            at,
            list,
            kept,
            id: self.usage_lists,
        });
        cx.notify();
    }

    /// ⌘G and ⇧⌘G while kept ranges stay: selects the next or the previous range, around the ends of the text.
    /// `false` without kept ranges.
    pub fn step_usage(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        self.sync(cx);
        let Some(usages) =
            (self.usages.as_ref()).filter(|usages| usages.kept && usages.version == self.version)
        else {
            return false;
        };
        let list = &usages.list;
        let start = range(self.selections.primary()).start;
        let i = if forward {
            Some(list.partition_point(|usage| usage.range.start <= start))
                .filter(|&i| i < list.len())
                .unwrap_or(0)
        } else {
            (list.partition_point(|usage| usage.range.start < start))
                .checked_sub(1)
                .unwrap_or(list.len() - 1)
        };
        let next = list[i].range.clone();
        self.select_usage(next, cx);
        true
    }

    fn select_usage(&mut self, usage: Range<usize>, cx: &mut Context<Self>) {
        let selection = Selection {
            tail: usage.start,
            caret: usage.end,
            goal: None,
        };
        self.select(Selections::new(vec![selection], 0), cx);
    }

    /// ⎋ in the text: kept ranges go before the selection and the carets.
    pub(super) fn escape_usages(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.usages.as_ref().is_some_and(|usages| usages.kept) {
            return false;
        }
        self.usages = None;
        cx.notify();
        true
    }
}
