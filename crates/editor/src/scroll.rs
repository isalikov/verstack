//! Where a view is scrolled. The view keeps the text at its top edge when the text above it changes: section 8 of
//! `docs/specs/editor.md`.

use std::sync::Arc;

use verstack_text::{Patch, Side, Snapshot};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scroll {
    /// The start of the first line that the view shows, maybe only in part. An offset and not a line number, so that
    /// it stays with its text.
    pub top: usize,
    /// The part of the first line above the top edge, in pixels, from 0 to the line height.
    pub top_offset: f32,
    /// The pixels of the text on the left of the left edge.
    pub left: f32,
}

impl Scroll {
    /// The first line that the view shows.
    pub fn top_line(&self, snapshot: &Snapshot) -> usize {
        snapshot.point(snapshot.clip(self.top)).line
    }

    /// The pixels of all lines above the top edge.
    pub fn y(&self, snapshot: &Snapshot, line_height: f32) -> f64 {
        self.top_line(snapshot) as f64 * line_height as f64 + self.top_offset as f64
    }

    /// The largest `y`: the last line can come up to the top edge. A text that fits into the view does not scroll.
    pub fn max_y(snapshot: &Snapshot, line_height: f32, view_height: f32) -> f64 {
        Self::max_y_of(snapshot.line_count(), line_height, view_height)
    }

    /// [`Self::max_y`] for a text of `lines` lines.
    pub fn max_y_of(lines: usize, line_height: f32, view_height: f32) -> f64 {
        let lines = lines as f64;
        if lines * line_height as f64 <= view_height as f64 {
            0.
        } else {
            (lines - 1.) * line_height as f64
        }
    }

    /// Scrolls so that `y` pixels of lines are above the top edge, and not more than the text allows.
    pub fn set_y(&mut self, y: f64, snapshot: &Snapshot, line_height: f32, view_height: f32) {
        let lines = snapshot.line_count();
        let y = y.clamp(0., Self::max_y(snapshot, line_height, view_height));
        let line = ((y / line_height as f64) as usize).min(lines - 1);
        self.top = snapshot.line_range(line).start;
        self.top_offset = (y - line as f64 * line_height as f64) as f32;
    }

    /// Moves the top through changes. `snapshot` is the text after all of them.
    pub fn move_through(&mut self, patches: &[Arc<Patch>], snapshot: &Snapshot) {
        let top = patches
            .iter()
            .fold(self.top, |top, patch| patch.move_offset(top, Side::Before));
        self.top = snapshot
            .line_range(snapshot.point(snapshot.clip(top)).line)
            .start;
    }
}
