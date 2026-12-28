//! The places of Back and Forward: section 4 of `docs/specs/navigation.md`. The workspace owns one history for its
//! window. It has no GPUI types, so its test needs no window.
//!
//! A place keeps a line and a column, not an anchor into a document. So a closed document does not stay in memory,
//! and its places keep their line and column until it opens again. While it is open, each of its edits moves them.

use std::path::{Path, PathBuf};

use verstack_text::{Patch, Point, Side, Snapshot};

use crate::layout::SplitId;

/// The most places, as in JetBrains. The oldest place goes first.
const MOST: usize = 150;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// The real path.
    pub path: PathBuf,
    /// A line and a byte column.
    pub point: Point,
    pub split: SplitId,
    /// How far the line is below the top edge of the view, in pixels.
    pub height: f32,
}

#[derive(Default)]
pub struct History {
    places: Vec<Place>,
    /// The place where the person is. It is an index of `places`, or 0 while `places` is empty.
    current: usize,
    /// The number of the last go to a place: a jump, Back or Forward.
    going: u64,
    /// The go whose place still opens. The person is at the current place then, not in the view of the last focus.
    opening: Option<u64>,
}

impl History {
    /// The person goes from `from`, with its newest caret, to `to`. A jump on the same line of the same document
    /// records nothing.
    pub fn jump(&mut self, from: Option<Place>, to: Place) {
        self.leave(from);
        if (self.places.get(self.current))
            .is_some_and(|here| here.path == to.path && here.point.line == to.point.line)
        {
            return;
        }
        self.places.truncate(self.current + 1);
        self.places.push(to);
        if self.places.len() > MOST {
            self.places.remove(0);
        }
        self.current = self.places.len() - 1;
    }

    /// The person leaves the current place: it gets the newest caret and scroll. While a place opens, the view of
    /// the last focus is an old place, and it changes nothing.
    pub fn leave(&mut self, here: Option<Place>) {
        let Some(here) = here.filter(|_| self.opening.is_none()) else {
            return;
        };
        match self.places.get_mut(self.current) {
            Some(current) => *current = here,
            None => self.places.push(here),
        }
    }

    /// Saves `here` and gives the place before it.
    pub fn back(&mut self, here: Option<Place>) -> Option<&Place> {
        self.leave(here);
        self.current = self.current.checked_sub(1)?;
        self.places.get(self.current)
    }

    /// Saves `here` and gives the place after it.
    pub fn forward(&mut self, here: Option<Place>) -> Option<&Place> {
        self.leave(here);
        if !self.can_forward() {
            return None;
        }
        self.current += 1;
        self.places.get(self.current)
    }

    /// A go starts whose place opens later. Gives its number for [`History::opened`].
    pub fn opening(&mut self) -> u64 {
        self.going += 1;
        self.opening = Some(self.going);
        self.going
    }

    /// The place of the go `going` opened. `false`: a newer go came first, and this place must not show.
    pub fn opened(&mut self, going: u64) -> bool {
        if going != self.going {
            return false;
        }
        self.opening = None;
        true
    }

    /// A go reached its place at once. A place that still opens loses.
    pub fn arrived(&mut self) {
        self.going += 1;
        self.opening = None;
    }

    pub fn can_back(&self) -> bool {
        self.current > 0
    }

    pub fn can_forward(&self) -> bool {
        self.current + 1 < self.places.len()
    }

    pub fn current(&self) -> Option<&Place> {
        self.places.get(self.current)
    }

    /// Removes the current place, which Back (`back`) or Forward reached and which cannot open: its file is gone. The
    /// next Back or Forward goes on from the place where the person is.
    pub fn remove_current(&mut self, back: bool) {
        if self.current >= self.places.len() {
            return;
        }
        self.places.remove(self.current);
        if !back || self.current == self.places.len() {
            self.current = self.current.saturating_sub(1);
        }
    }

    /// Moves the places of the document at `path` through one of its edits. A place in removed text goes to the start
    /// of the removal.
    pub fn edit(&mut self, path: &Path, before: &Snapshot, patch: &Patch, after: &Snapshot) {
        for place in self.places.iter_mut().filter(|place| place.path == path) {
            let offset = offset(before, place.point);
            place.point = after.point(patch.move_offset(offset, Side::Before));
        }
    }
}

/// The offset of a line and a column, clipped to the text: a line after the end goes to the end.
pub fn offset(snapshot: &Snapshot, point: Point) -> usize {
    if point.line >= snapshot.line_count() {
        return snapshot.len();
    }
    let line = snapshot.line_range(point.line);
    snapshot.clip((line.start + point.column).min(line.end))
}

#[cfg(test)]
mod tests {
    use verstack_text::{Document, Edit, StepId};

    use super::*;

    fn place(path: &str, line: usize) -> Place {
        Place {
            path: PathBuf::from(path),
            point: Point { line, column: 0 },
            split: 0,
            height: 0.,
        }
    }

    /// Mistakes: Back goes to an older caret and not to the caret before the jump; a jump on the same line records a
    /// useless place; a jump after Back keeps the old places after it; places do not move with the lines that an
    /// edit adds above them; a place of a deleted file makes Back stop or skip a place.
    #[test]
    fn back_and_forward_go_through_the_places_of_the_person() {
        let mut history = History::default();
        history.jump(Some(place("a", 1)), place("b", 5));
        assert!(!history.can_forward());
        // The caret moved on line 5 to line 9 before the next jump: Back returns to line 9.
        history.jump(Some(place("b", 9)), place("b", 30));
        history.jump(Some(place("b", 30)), place("b", 30));
        assert_eq!(history.back(Some(place("b", 31))), Some(&place("b", 9)));
        assert_eq!(history.back(None), Some(&place("a", 1)));
        assert_eq!(history.back(None), None);
        assert_eq!(history.forward(None), Some(&place("b", 9)));
        assert_eq!(history.forward(None), Some(&place("b", 31)));
        assert_eq!(history.forward(None), None);

        // A jump after Back removes the places after the current one.
        history.back(None);
        history.jump(None, place("c", 0));
        assert_eq!(history.forward(None), None);
        assert_eq!(history.back(None), Some(&place("b", 9)));

        // Three lines added above line 9 of "b": the place moves to line 12.
        let mut document = Document::new(&"x\n".repeat(20));
        let before = document.snapshot();
        let edit = Edit {
            range: 0..0,
            text: "new\n".repeat(3),
        };
        let patch = document.apply(vec![edit], StepId::new(), None);
        history.edit(Path::new("b"), &before, &patch, &document.snapshot());
        assert_eq!(history.current(), Some(&place("b", 12)));

        // Forward reaches "c", but the file is deleted: the person stays in "b", and Back skips no place.
        history.forward(None);
        history.remove_current(false);
        assert_eq!(history.current(), Some(&place("b", 12)));
        assert_eq!(history.forward(None), None);
        assert_eq!(history.back(None), Some(&place("a", 1)));
    }

    /// Mistakes of two quick Backs: the view that the person leaves writes itself into the place that still opens;
    /// the open of that place ends late and takes the window from the newer Back.
    #[test]
    fn a_place_that_still_opens_keeps_its_caret_and_loses_to_a_newer_go() {
        let mut history = History::default();
        history.jump(Some(place("main", 1)), place("b", 2));
        history.jump(Some(place("b", 2)), place("c", 3));
        assert_eq!(history.back(Some(place("c", 4))), Some(&place("b", 2)));
        let b = history.opening();
        // The view of "c" still has the focus.
        assert_eq!(history.back(Some(place("c", 4))), Some(&place("main", 1)));
        history.arrived();
        assert!(!history.opened(b));
        assert_eq!(
            history.forward(Some(place("main", 5))),
            Some(&place("b", 2))
        );
        assert_eq!(history.forward(None), Some(&place("c", 4)));
        assert_eq!(history.back(None), Some(&place("b", 2)));
        assert_eq!(history.back(None), Some(&place("main", 5)));
    }
}
