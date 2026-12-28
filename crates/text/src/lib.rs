//! The text of one file in memory: versions, edits, undo, anchors and selections. Also the match of a typed text
//! with names, for lists that filter as the person types.
//!
//! - A position is an offset in UTF-8 bytes, always between two characters (`char`).
//! - The only line break is `\n`. A `\r` is an ordinary character: `project` converts the line ends of files.
//! - A [`Document`] stays on one thread. A [`Snapshot`] does not change, and other threads can read it.
//! - An offset outside the text or inside a character is a mistake of the caller, and the function panics.
//!   For offsets from outside, use [`Snapshot::clip`] first.

mod anchors;
mod change;
mod clusters;
mod diff;
mod document;
mod matcher;
mod patch;
mod reader;
mod search;
mod selections;
mod snapshot;

#[cfg(test)]
mod tests;

pub use anchors::Anchors;
pub use document::{Document, NextUndo, Reverted, StepId, Version};
pub use matcher::{Matcher, Way};
pub use patch::{Edit, Hunk, Patch, Side};
pub use search::{Matches, Query, Replacement, Search, SearchError};
pub use selections::{Selection, Selections};
pub use snapshot::{Point, Snapshot};
