//! What the mouse does over a view, for the popups of its owner: the problem popup, the messages of a stripe mark and
//! Quick Documentation (sections 2, 3 and 9 of `docs/specs/diagnostics.md`), and the link under the mouse while ⌘ is
//! held (2.5 of `docs/specs/navigation.md`).

use std::ops::Range;
use std::time::Duration;

use gpui_kit::{
    App, Bounds, Context, EventEmitter, Modifiers, Pixels, Point, Task, Window, px, size,
};
use verstack_language::Diagnostic;
use verstack_text::Version;

use super::Editor;
use crate::problems::MARK_HEIGHT;

/// How long the mouse rests before a popup opens: our choice in section 3.
const REST: Duration = Duration::from_millis(500);

/// The owner of a view shows popups over it. The view tells it where the mouse is and when the popups close.
#[derive(Clone, Debug, PartialEq)]
pub enum Hover {
    /// The mouse moved. `Some`: the offset of the character under it, while it is over the text.
    Moved(Option<usize>),
    /// The mouse rested over the character at this offset.
    Rested(usize),
    /// The mouse rested over a mark of the error stripe: the problems of the mark in the order of the text, and the
    /// window position of the middle of the left end of the mark.
    Mark {
        problems: Vec<Diagnostic>,
        at: Point<Pixels>,
    },
    /// F2 or ⇧F2 put the caret at the start of a problem, and its line is on the screen now.
    Visited(usize),
    /// An edit, a move of the carets, a scroll, a press of the mouse or a loss of focus.
    Close,
    /// ⌘, ⇧⌘ or ⌥⌘ is held while the mouse is over the character at this offset. `None`: not any more. The owner
    /// asks where the name goes, and calls [`Editor::set_link`] if it goes somewhere.
    Link(Option<(usize, Modifiers)>),
    /// A click on the link with these keys, or a middle click, which gives ⌘. The caret is at the click now.
    Follow(Modifiers),
}

/// The underlined name under the mouse.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    pub range: Range<usize>,
    pub version: Version,
    pub modifiers: Modifiers,
}

/// ⌘ alone, ⇧⌘ or ⌥⌘: the keys of the three questions of 2.1.
fn asks(modifiers: Modifiers) -> bool {
    modifiers.platform
        && !modifiers.control
        && !modifiers.function
        && !(modifiers.alt && modifiers.shift)
}

impl EventEmitter<Hover> for Editor {}

/// What the mouse is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// The character at this offset of the current text.
    Text(usize),
    /// The mark of the error stripe with this index in the last frame.
    Mark(usize),
}

impl Editor {
    /// Whether the mouse was over the text or a mark at its last move.
    pub(crate) fn hovering(&self) -> bool {
        self.hover.is_some()
    }

    /// A move of the mouse without a button. `hovered`: the view is under the mouse, and no popup covers it.
    pub(crate) fn mouse_move(
        &mut self,
        position: Point<Pixels>,
        modifiers: Modifiers,
        hovered: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let target = hovered
            .then(|| self.target_at(position, window, cx))
            .flatten();
        if target != self.hover {
            self.hover = target;
            let offset = match target {
                Some(Target::Text(offset)) => Some(offset),
                _ => None,
            };
            cx.emit(Hover::Moved(offset));
        }
        self.link_keys(modifiers, cx);
        // Each move starts the wait again: the mouse rests only when it stops.
        let version = self.buffer.read(cx).document().version();
        self.rest = match target {
            Some(target) => cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REST).await;
                this.update(cx, |this, cx| this.rested(target, version, cx))
                    .ok();
            }),
            None => Task::ready(()),
        };
    }

    /// `version`: the text of the move. The offset of a character is only true in it.
    fn rested(&mut self, target: Target, version: Version, cx: &mut Context<Self>) {
        if self.hover != Some(target) {
            return;
        }
        match target {
            // While the keys of a link are held, the rest gives no documentation (2.5).
            Target::Text(_) if self.link_at.is_some() => {}
            Target::Text(offset) => {
                if version == self.buffer.read(cx).document().version() {
                    cx.emit(Hover::Rested(offset));
                }
            }
            Target::Mark(index) => {
                let Some(frame) = self.frame.clone() else {
                    return;
                };
                let Some(mark) = frame.stripe.get(index) else {
                    return;
                };
                let first = self.since_frame(&frame, mark.offset, cx);
                let last = self.since_frame(&frame, mark.last, cx);
                let problems = self.buffer.read(cx).problems_starting(first..=last);
                let at = Point::new(
                    frame.track.left(),
                    frame.track.top() + px(mark.top + MARK_HEIGHT / 2.),
                );
                if !problems.is_empty() {
                    cx.emit(Hover::Mark { problems, at });
                }
            }
        }
    }

    /// The character or the stripe mark under a point of the window. Below the last line, and right of the end of a
    /// line by more than one cell, there is no character.
    fn target_at(&self, position: Point<Pixels>, window: &Window, cx: &App) -> Option<Target> {
        let frame = self.frame.as_ref()?;
        if frame.track.contains(&position) {
            return frame.mark_at(position).map(Target::Mark);
        }
        if !frame.text_bounds.contains(&position) {
            return None;
        }
        let snapshot = &frame.snapshot;
        let line = frame.line_at(position.y);
        let end = snapshot.line_range(line).end;
        let end_x = self.with_shape(frame, snapshot, line, window, cx, |shape, columns| {
            shape.x(end, snapshot, columns, frame.cell)
        });
        let x = position.x - frame.line_left();
        if position.y >= frame.line_top(line) + frame.line_height || x > end_x + frame.cell {
            return None;
        }
        Some(Target::Text(self.cluster_at(position, window, cx)))
    }

    /// The window bounds of the character at `offset` of the current text, one cell wide, while its line is on the
    /// screen: the place of a popup.
    pub fn bounds_of(&self, offset: usize, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
        let frame = self.frame.as_ref()?;
        let line = self.snapshot(cx).point(offset).line;
        if !(frame.first_line..frame.first_line + frame.lines.len()).contains(&line) {
            return None;
        }
        let origin = self.position_of(offset, window, cx)?;
        Some(Bounds::new(origin, size(frame.cell, frame.line_height)))
    }

    /// The primary caret in the current text.
    pub fn caret(&mut self, cx: &App) -> usize {
        self.sync(cx);
        self.selections.primary().caret
    }

    /// The popups of the owner close. A mouse that rests must move before one opens again.
    pub(super) fn close_popups(&mut self, cx: &mut Context<Self>) {
        self.rest = Task::ready(());
        // The next move asks for the link again, also over the same character.
        self.link_at = None;
        if self.link.take().is_some() {
            cx.notify();
        }
        cx.emit(Hover::Close);
    }

    /// Tells the owner where the mouse is while the keys of a link are held: after a move or a change of the keys.
    pub(crate) fn link_keys(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        let at = match self.hover {
            Some(Target::Text(offset)) if asks(modifiers) => Some((offset, modifiers)),
            _ => None,
        };
        if at == self.link_at {
            return;
        }
        self.link_at = at;
        let keep = |link: &Link| {
            at.is_some_and(|(offset, keys)| keys == link.modifiers && link.range.contains(&offset))
        };
        if self.link.as_ref().is_some_and(|link| !keep(link)) {
            self.link = None;
            cx.notify();
        }
        cx.emit(Hover::Link(at));
    }

    /// Underlines `range` of the text at `version`: the name under the mouse goes somewhere with the question of
    /// `modifiers`. Nothing changes if the mouse or the keys moved on since the question.
    pub fn set_link(
        &mut self,
        range: Range<usize>,
        version: Version,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.sync(cx);
        let now = self
            .link_at
            .is_some_and(|(offset, keys)| keys == modifiers && range.contains(&offset));
        if now && version == self.buffer.read(cx).document().version() {
            self.link = Some(Link {
                range,
                version,
                modifiers,
            });
            cx.notify();
        }
    }

    /// The link under a click with these keys, if the click is on it.
    pub(super) fn link_under(&self, offset: usize, modifiers: Modifiers, cx: &App) -> bool {
        self.link.as_ref().is_some_and(|link| {
            link.modifiers == modifiers
                && link.version == self.buffer.read(cx).document().version()
                && link.range.contains(&offset)
        })
    }
}
