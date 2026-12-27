//! What the shape of code tells without a language server: highlighting and Extend Selection.
//!
//! A [`Parser`] works on a background thread. It makes a [`Syntax`] for one version of the text. The receiver
//! uses the old one, moved through the edits, until the new one comes.

mod highlight;
mod parse;
mod select;

#[cfg(test)]
mod tests;

use std::{ops::Range, path::Path, sync::Arc};

use verstack_text::{Patch, Snapshot, Version};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
}

impl Language {
    /// `None`: Verstack does not know this language, and the file is plain text.
    pub fn of_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "rs" => Some(Language::Rust),
            _ => None,
        }
    }

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
        }
    }
}

/// Makes the syntax of one document. It keeps the last tree, so the next one needs only the changed parts.
pub struct Parser {
    language: Language,
    parser: tree_sitter::Parser,
    last: Option<Syntax>,
}

impl Parser {
    pub fn new(language: Language) -> Self {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&language.grammar())
            .expect("the grammar fits this version of tree-sitter");
        Self {
            language,
            parser,
            last: None,
        }
    }

    /// `patches` are all changes from the last parsed version to `snapshot`, the oldest first.
    /// If they do not start at the last version or do not end at this one, parses the text from the start.
    pub fn parse(&mut self, snapshot: &Snapshot, patches: &[Arc<Patch>]) -> Syntax {
        // The query compiles here, on the thread of the parser, and not in the first frame that highlights.
        highlight::rules(self.language);
        if let Some(last) = &self.last
            && patches.is_empty()
            && last.version() == snapshot.version()
        {
            return last.clone();
        }
        let old = self
            .last
            .as_ref()
            .and_then(|last| parse::edited_tree(&last.0.tree, &last.0.snapshot, snapshot, patches));
        let tree = self
            .parser
            .parse_with_options(
                &mut |offset, _| parse::read(snapshot, offset),
                old.as_ref(),
                None,
            )
            .expect("the parser has a language and no limits");
        let syntax = Syntax(Arc::new(Parsed {
            language: self.language,
            tree,
            snapshot: snapshot.clone(),
        }));
        self.last = Some(syntax.clone());
        syntax
    }
}

/// The syntax of one version of a document. A clone is cheap, and other threads can use it.
#[derive(Clone)]
pub struct Syntax(Arc<Parsed>);

struct Parsed {
    language: Language,
    tree: tree_sitter::Tree,
    snapshot: Snapshot,
}

// The parser works on its own thread. The editor reads the syntax in each frame.
const _: () = {
    const fn send<T: Send>() {}
    const fn send_and_sync<T: Send + Sync>() {}
    send::<Parser>();
    send_and_sync::<Syntax>();
};

impl Syntax {
    pub fn version(&self) -> Version {
        self.0.snapshot.version()
    }

    /// The parts of `range` that have a kind, sorted. They do not overlap and do not go outside `range`.
    /// Fast enough for each frame if `range` is one screen.
    pub fn highlights(&self, range: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
        let end = range.end.min(self.0.snapshot.len());
        highlight::rules(self.0.language).highlights(
            &self.0.tree,
            &self.0.snapshot,
            range.start.min(end)..end,
        )
    }

    /// What Extend Selection selects, step by step: each range contains `selection` and the range before it, and is
    /// larger. The last one is the whole text. The rules are in `docs/specs/editor.md`, "Extend Selection".
    pub fn selection_steps(&self, selection: Range<usize>) -> Vec<Range<usize>> {
        select::steps(&self.0.tree, &self.0.snapshot, selection)
    }
}

/// The same as [`Syntax::selection_steps`] for a text without syntax: word, line, block between empty lines, all.
pub fn plain_selection_steps(snapshot: &Snapshot, selection: Range<usize>) -> Vec<Range<usize>> {
    select::plain_steps(snapshot, selection)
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
