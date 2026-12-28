//! What the shape of code tells without a language server: highlighting, Extend Selection, the context of an
//! offset, brackets and the indent.
//!
//! A [`Parser`] works on a background thread. It makes a [`Syntax`] for one version of the text. The receiver
//! uses the old one, moved through the edits, until the new one comes.

mod highlight;
mod inner;
mod languages;
mod layout;
mod parse;
mod select;
mod tokens;

#[cfg(test)]
mod tests;

use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};

use verstack_text::{Patch, Snapshot, Version};

use inner::Inner;

pub use layout::Item;
pub use tokens::{Context, Tokens};

/// The table of what each language has is in `languages.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    Json,
    /// JSON that allows comments, as `tsconfig.json`. It has the grammar and the colours of JSON.
    JsonWithComments,
    Toml,
    Yaml,
    Markdown,
}

/// Makes the syntax of one document. It keeps the last tree, so the next one needs only the changed parts.
pub struct Parser {
    language: Language,
    parser: tree_sitter::Parser,
    last: Option<Syntax>,
    /// One for all versions, so a version keeps the inner trees of the text that did not change.
    inner: Option<Arc<Inner>>,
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
            inner: language.inner().map(|(kinds, grammar, rules)| {
                Arc::new(Inner::new(&language.grammar(), kinds, &grammar, rules))
            }),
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
            inner: self.inner.clone(),
            unit: OnceLock::new(),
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
    inner: Option<Arc<Inner>>,
    /// Read from the text on the first ⏎ that needs it.
    unit: OnceLock<&'static str>,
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
    /// Fast enough for each frame if `range` is one screen. In Markdown it parses the text of the paragraphs in
    /// `range` that changed since the last call.
    pub fn highlights(&self, range: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
        let end = range.end.min(self.0.snapshot.len());
        let range = range.start.min(end)..end;
        let (tree, snapshot) = (&self.0.tree, &self.0.snapshot);
        let outer = highlight::rules(self.0.language).highlights(tree, snapshot, range.clone());
        match &self.0.inner {
            Some(inner) => inner.highlights(tree, snapshot, range, outer),
            None => outer,
        }
    }

    /// What Extend Selection selects, step by step: each range contains `selection` and the range before it, and is
    /// larger. The last one is the whole text. The rules are in `docs/specs/editor.md`, "Extend Selection".
    pub fn selection_steps(&self, selection: Range<usize>) -> Vec<Range<usize>> {
        let Parsed {
            tree,
            snapshot,
            inner,
            ..
        } = &*self.0;
        let inner = inner
            .as_ref()
            .map_or_else(Vec::new, |inner| inner.ranges(tree, snapshot, &selection));
        select::steps(tree, snapshot, selection, inner)
    }

    /// The kind of text at `offset`. The start and the end of a literal or a block comment are in code. The end of
    /// the line of a line comment is in the comment.
    pub fn context(&self, offset: usize) -> Context {
        let Parsed {
            language,
            tree,
            snapshot,
            ..
        } = &*self.0;
        tokens::context(*language, tree, snapshot, self.clip(offset))
    }

    /// The offset of the innermost `{`, `(` or `[` before `offset` that has no closer between them. Markdown has
    /// none: its brackets are text.
    pub fn opener(&self, offset: usize) -> Option<usize> {
        self.brackets()?;
        tokens::opener(&self.0.tree, self.clip(offset)).map(|open| open.start_byte())
    }

    /// For a bracket token at `offset`: the offset of its pair, if it has one.
    pub fn matching(&self, offset: usize) -> Option<usize> {
        self.brackets()?;
        tokens::matching(&self.0.tree, self.clip(offset)).map(|other| other.start_byte())
    }

    fn brackets(&self) -> Option<()> {
        (self.0.language != Language::Markdown).then_some(())
    }

    /// The range of the last token that starts before the end of `range` and ends after its start. Comments do not
    /// count, and a string literal is one token.
    pub fn last_token(&self, range: Range<usize>) -> Option<Range<usize>> {
        let end = self.clip(range.end);
        tokens::last_token(&self.0.tree, range.start.min(end)..end).map(|token| token.byte_range())
    }

    /// The whitespace for a new line at `offset`. `first` is the first character of the new line after its
    /// whitespace: the closer of the opener gives the whitespace of the line of the opener. The rules are in
    /// `docs/specs/editing.md`, section 5.
    /// In other languages the rules are in `docs/specs/languages.md`, section 5. A Markdown line keeps the indent of
    /// the line above.
    pub fn indent(&self, offset: usize, first: Option<char>) -> String {
        let offset = self.clip(offset);
        let Parsed {
            language,
            tree,
            snapshot,
            ..
        } = &*self.0;
        let unit = self.indent_unit();
        match language {
            Language::Rust => tokens::indent(tree, snapshot, offset, first),
            Language::Json | Language::JsonWithComments | Language::Toml => {
                tokens::bracket_indent(*language, tree, snapshot, offset, first, unit)
            }
            Language::Yaml => layout::yaml_indent(tree, snapshot, offset, first, unit),
            Language::Markdown => tokens::line_whitespace(snapshot, offset),
        }
    }

    /// One unit of indent, as [`Language::indent_unit`] gives it for this text.
    pub fn indent_unit(&self) -> &'static str {
        self.0
            .unit
            .get_or_init(|| self.0.language.indent_unit(&self.0.snapshot))
    }

    /// The innermost list item of YAML or Markdown whose marker is on the line of `offset` and starts before it.
    pub fn item(&self, offset: usize) -> Option<Item> {
        let Parsed {
            language,
            tree,
            snapshot,
            ..
        } = &*self.0;
        matches!(language, Language::Yaml | Language::Markdown)
            .then(|| layout::item(*language, tree, snapshot, self.clip(offset)))?
    }

    fn clip(&self, offset: usize) -> usize {
        self.0.snapshot.clip(offset)
    }
}

/// The same as [`Syntax::selection_steps`] for a text without syntax: word, line, block between empty lines, all.
pub fn plain_selection_steps(snapshot: &Snapshot, selection: Range<usize>) -> Vec<Range<usize>> {
    select::plain_steps(snapshot, selection)
}

/// What a piece of code is. The theme gives the colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Highlight {
    /// Also `crate`, `super` and `mut`.
    Keyword,
    String,
    /// `\n` in a string.
    Escape,
    Number,
    /// `true` and `false`.
    Boolean,
    Comment,
    DocComment,
    /// The name of a function where it is declared.
    FunctionDeclaration,
    FunctionCall,
    Macro,
    /// Also `Self` and the primitive types.
    Type,
    TypeParameter,
    /// `foo` in `foo::bar`, and the name of a `mod`.
    Module,
    Constant,
    /// `None`, `Ordering::Less`.
    Variant,
    Field,
    Parameter,
    /// A name that has no other kind: mostly a variable.
    Variable,
    /// `self`.
    Receiver,
    Lifetime,
    Attribute,
    Operator,
    Punctuation,
    /// A Markdown heading with its `#` or its underline.
    Heading,
    /// Markdown italic text with its signs.
    Emphasis,
    /// Markdown bold text with its signs.
    Strong,
    /// The text of a Markdown link or image.
    LinkText,
    /// The URL of a Markdown link, image or autolink.
    LinkUrl,
    /// Markdown inline code without its backticks.
    Code,
    /// The backticks of Markdown inline code, and list markers.
    Marker,
    /// A Markdown block quote with its `>`.
    Quote,
}
