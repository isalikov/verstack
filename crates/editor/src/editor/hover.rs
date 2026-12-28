//! What the mouse does over a view, for the popups of its owner: the problem popup, the messages of a stripe mark and
//! Quick Documentation. Sections 2, 3 and 9 of `docs/specs/diagnostics.md`.

use std::time::Duration;

use gpui_kit::{App, Bounds, Context, EventEmitter, Pixels, Point, Task, Window, px, size};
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
        cx.emit(Hover::Close);
    }
}
