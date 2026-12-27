//! What the shape of code tells without a language server: highlighting and Extend Selection.
//!
//! A [`Parser`] works on a background thread. It makes a [`Syntax`] for one version of the text. The receiver
//! uses the old one, moved through the edits, until the new one comes.

// The contract, without the code. Remove this line when the last `todo!` is gone.
#![expect(clippy::todo, unused_variables)]

use std::{ops::Range, path::Path, sync::Arc};

use verstack_text::{Patch, Snapshot, Version};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
}

impl Language {
    /// `None`: Verstack does not know this language, and the file is plain text.
    pub fn of_path(path: &Path) -> Option<Self> {
        todo!()
    }
}

/// Makes the syntax of one document. It keeps the last tree, so the next one needs only the changed parts.
pub struct Parser {}

impl Parser {
    pub fn new(language: Language) -> Self {
        todo!()
    }

    /// `patches` are all changes from the last parsed version to `snapshot`, the oldest first.
    /// If they do not start at the last version or do not end at this one, parses the text from the start.
    pub fn parse(&mut self, snapshot: &Snapshot, patches: &[Arc<Patch>]) -> Syntax {
        todo!()
    }
}

/// The syntax of one version of a document. A clone is cheap, and other threads can use it.
#[derive(Clone)]
pub struct Syntax {}

impl Syntax {
    pub fn version(&self) -> Version {
        todo!()
    }

    /// The parts of `range` that have a kind, sorted. They do not overlap and do not go outside `range`.
    /// Fast enough for each frame if `range` is one screen.
    pub fn highlights(&self, range: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
        todo!()
    }

    /// What Extend Selection selects, step by step: each range contains `selection` and the range before it, and is
    /// larger. The last one is the whole text. The rules are in `docs/specs/editor.md`, "Extend Selection".
    pub fn selection_steps(&self, selection: Range<usize>) -> Vec<Range<usize>> {
        todo!()
    }
}

/// The same as [`Syntax::selection_steps`] for a text without syntax: word, line, block between empty lines, all.
pub fn plain_selection_steps(snapshot: &Snapshot, selection: Range<usize>) -> Vec<Range<usize>> {
    todo!()
}

/// What a piece of code is. The theme gives the colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Highlight {
    Keyword,
    String,
    /// `\n` in a string.
    Escape,
    Number,
    Comment,
    DocComment,
    /// The name of a function where it is declared.
    FunctionDeclaration,
    FunctionCall,
    Macro,
    Type,
    TypeParameter,
    Constant,
    Field,
    Parameter,
    Lifetime,
    Attribute,
    Punctuation,
}
