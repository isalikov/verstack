//! The code editor: a GPUI view of a document of `verstack-text`. The behaviour is in `docs/specs/editor.md`.
//!
//! - A [`Buffer`] is one for each open file. It owns the document and its syntax, and all changes of the text go
//!   through it. It gives each change to all views, and emits an `Edited` event for each transaction.
//! - An [`Editor`] is one view of a buffer. It owns the carets, the scroll and the focus.
//! - Each function that a person can call is an action in [`actions`]. `app` binds the keys.

pub mod actions;
mod buffer;
mod clipboard;
mod columns;
mod commands;
mod comment;
mod editor;
mod element;
mod indent;
mod lines;
mod minimap;
mod motion;
mod pairs;
mod problems;
mod scroll;
mod style;
mod tags;

#[cfg(test)]
mod tests;

pub use buffer::{Buffer, offset_in};
pub use editor::{
    AskUndoReload, AskUsages, CloseFind, Editor, FindState, Hover, Notice, Seed, Usage,
};
pub use minimap::{minimap_shown, show_minimap};
pub use style::{EditorStyle, KindStyle};

/// The key context of an editor, for key bindings.
pub const KEY_CONTEXT: &str = "Editor";
