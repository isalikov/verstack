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
mod tags;
mod tokens;

#[cfg(test)]
mod tests;

use std::{
    ops::{ControlFlow, Range},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use verstack_text::{Hunk, Patch, Snapshot, Version};

use inner::Inner;
use tags::Dialect;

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
    /// Also JSX: the grammar accepts it in each file.
    JavaScript,
    TypeScript,
    /// TypeScript with JSX. It has its own grammar, because in it `<T>value` is a tag and not a type assertion.
    Tsx,
    Css,
    Scss,
    Go,
    Protobuf,
    Html,
    /// Also SVG.
    Xml,
}

/// A parse that takes longer stops, and the document gets no more trees: section 6 of `docs/specs/languages-3.md`.
/// A paste of broken text can make a parse quadratic, and then each key would cost as much again.
const BUDGET: Duration = Duration::from_secs(5);

/// Makes the syntax of one document. It keeps the last tree, so the next one needs only the changed parts.
pub struct Parser {
    language: Language,
    parser: tree_sitter::Parser,
    last: Option<Syntax>,
    /// The last tree without a large new error, edited to the text of `last`, and the changes from the text that it
    /// parsed to that text.
    good: Option<(tree_sitter::Tree, Vec<Hunk>)>,
    /// One for all versions, so a version keeps the inner trees of the text that did not change.
    inner: Option<Arc<Inner>>,
    budget: Duration,
    /// A parse took longer than `budget`.
    stopped: bool,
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
            good: None,
            inner: language.inner().map(|(kinds, grammar, rules)| {
                Arc::new(Inner::new(&language.grammar(), kinds, &grammar, rules))
            }),
            budget: BUDGET,
            stopped: false,
        }
    }

    /// `patches` are all changes from the last parsed version to `snapshot`, the oldest first.
    /// If they do not start at the last version or do not end at this one, parses the text from the start.
    /// `None` if this parse or an earlier one took longer than 5 s: then the document has no tree until it opens
    /// again.
    pub fn parse(&mut self, snapshot: &Snapshot, patches: &[Arc<Patch>]) -> Option<Syntax> {
        if self.stopped {
            return None;
        }
        // The query compiles here, on the thread of the parser, and not in the first frame that highlights.
        highlight::rules(self.language);
        if let Some(last) = &self.last
            && patches.is_empty()
            && last.version() == snapshot.version()
        {
            return Some(last.clone());
        }
        // The last tree and the good one, edited to this text.
        let going = self
            .last
            .as_ref()
            .is_some_and(|last| last.0.older.is_some());
        let good = &mut self.good;
        let moved = self.last.as_ref().and_then(|last| {
            let last = &last.0;
            let hunks = parse::hunks(&last.snapshot, snapshot, patches)?;
            let edit =
                |tree: &tree_sitter::Tree| parse::edited(tree, &last.snapshot, snapshot, &hunks);
            let good = (good.take())
                .map(|(good, changes)| (edit(&good), parse::compose(&changes, &hunks)));
            Some((edit(&last.tree), good, hunks))
        });
        let (start, budget) = (Instant::now(), self.budget);
        let mut progress = |_: &tree_sitter::ParseState| match start.elapsed() > budget {
            true => ControlFlow::Break(()),
            false => ControlFlow::Continue(()),
        };
        let Some(tree) = self.parser.parse_with_options(
            &mut |offset, _| parse::read(snapshot, offset),
            moved.as_ref().map(|(old, ..)| old),
            Some(tree_sitter::ParseOptions::new().progress_callback(&mut progress)),
        ) else {
            self.parser.reset();
            self.stopped = true;
            self.last = None;
            self.good = None;
            return None;
        };
        let good = moved.and_then(|(_, good, hunks)| {
            let (good, changes) = good?;
            parse::large_error(&good, &tree, snapshot, &hunks, &changes, going)
                .then_some((good, changes))
        });
        let older = (good.as_ref()).map(|(good, changes)| Older {
            tree: good.clone(),
            changed: parse::lines(snapshot, changes),
        });
        self.good = Some(good.unwrap_or_else(|| (tree.clone(), Vec::new())));
        let syntax = Syntax(Arc::new(Parsed {
            language: self.language,
            tree,
            snapshot: snapshot.clone(),
            inner: self.inner.clone(),
            unit: OnceLock::new(),
            older,
        }));
        self.last = Some(syntax.clone());
        Some(syntax)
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
    older: Option<Older>,
}

/// The colours of the last tree without a large new error, for the text that it parsed. The rule is in
/// `docs/specs/languages.md`, section 7.
struct Older {
    /// Edited to the text of this version.
    tree: tree_sitter::Tree,
    /// The lines that changed since the text of `tree`, sorted. They take the colours of the newest tree.
    changed: Vec<Range<usize>>,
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
        self.parts(range, true)
    }

    /// As [`Self::highlights`], but without the inner trees of Markdown: emphasis and links there have no kind.
    /// For the minimap, which asks for many lines on another thread: it parses nothing and does not push the inner
    /// trees of the screen out of their cache.
    pub fn outer_highlights(&self, range: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
        self.parts(range, false)
    }

    fn parts(&self, range: Range<usize>, inner: bool) -> Vec<(Range<usize>, Highlight)> {
        let end = range.end.min(self.0.snapshot.len());
        let range = range.start.min(end)..end;
        let Some(older) = &self.0.older else {
            return self.highlights_of(&self.0.tree, range, inner);
        };
        // The parts of `range` before and in each range of changed lines, in order.
        let mut all = Vec::new();
        let mut at = range.start;
        let first = older
            .changed
            .partition_point(|lines| lines.end <= range.start);
        for lines in older.changed[first..]
            .iter()
            .take_while(|lines| lines.start < range.end)
        {
            let lines = lines.start.max(at)..lines.end.min(range.end);
            all.extend(self.highlights_of(&older.tree, at..lines.start, inner));
            all.extend(self.highlights_of(&self.0.tree, lines.clone(), inner));
            at = lines.end;
        }
        all.extend(self.highlights_of(&older.tree, at..range.end, inner));
        all
    }

    fn highlights_of(
        &self,
        tree: &tree_sitter::Tree,
        range: Range<usize>,
        inner: bool,
    ) -> Vec<(Range<usize>, Highlight)> {
        if range.is_empty() {
            return Vec::new();
        }
        let snapshot = &self.0.snapshot;
        let outer = highlight::rules(self.0.language).highlights(tree, snapshot, range.clone());
        match &self.0.inner {
            Some(trees) if inner => trees.highlights(tree, snapshot, range, outer),
            _ => outer,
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
    /// In other languages the rules are in section 5 of `docs/specs/languages.md` and `docs/specs/languages-2.md`. A
    /// Markdown line keeps the indent of the line above.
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
            Language::Yaml => layout::yaml_indent(tree, snapshot, offset, first, unit),
            Language::Markdown => tokens::line_whitespace(snapshot, offset),
            // The text of `<script>` and `<style>` has no tree of its own yet.
            Language::Html if tags::raw_text(tree, offset).is_some() => {
                tokens::line_whitespace(snapshot, offset)
            }
            _ => tokens::bracket_indent(*language, tree, snapshot, offset, first, unit),
        }
    }

    /// One unit of indent, as [`Language::indent_unit`] gives it for this text.
    pub fn indent_unit(&self) -> &'static str {
        self.0
            .unit
            .get_or_init(|| self.0.language.indent_unit(&self.0.snapshot))
    }

    /// Whether `offset` is in the children of a JSX element: in its text, or at the start of an element or `{…}`
    /// between its tags. There `//` and quotes are text.
    pub fn in_jsx_children(&self, offset: usize) -> bool {
        matches!(self.0.language, Language::JavaScript | Language::Tsx)
            && tokens::in_jsx_children(&self.0.tree, self.clip(offset))
    }

    /// Whether a quote at `offset` is only text, as in `Don't`: in the children of an element of JSX, or outside the
    /// tags of HTML and XML.
    pub fn in_text(&self, offset: usize) -> bool {
        let offset = self.clip(offset);
        match tags::dialect(self.0.language) {
            Some(Dialect::Jsx) => tokens::in_jsx_children(&self.0.tree, offset),
            Some(_) => !tags::in_tag(&self.0.tree, offset),
            None => false,
        }
    }

    /// The language of the text of a `<script>` or `<style>` element of HTML at `offset`. That text has no tree
    /// yet, so only ⌘/ takes the comment markers of the language.
    pub fn inner_language(&self, offset: usize) -> Option<Language> {
        (self.0.language == Language::Html)
            .then(|| tags::raw_text(&self.0.tree, self.clip(offset)))
            .flatten()
    }

    /// Whether an attribute name of HTML or XML without a value ends at `offset`, so that `=` there gets `""`.
    pub fn needs_value(&self, offset: usize) -> bool {
        tags::dialect(self.0.language)
            .is_some_and(|dialect| tags::needs_value(&self.0.tree, self.clip(offset), dialect))
    }

    /// Whether `offset` is in the text of a template string of JavaScript or TypeScript, where `${` starts code.
    pub fn in_template(&self, offset: usize) -> bool {
        matches!(
            self.0.language,
            Language::JavaScript | Language::TypeScript | Language::Tsx
        ) && tokens::in_template(&self.0.tree, self.clip(offset))
    }

    /// For `/*` at `start`: whether the block comment that it starts has no end of its own. Then ⏎ after it adds the
    /// end.
    pub fn comment_unclosed(&self, start: usize) -> bool {
        let Parsed {
            language,
            tree,
            snapshot,
            ..
        } = &*self.0;
        tokens::comment_unclosed(*language, tree, snapshot, self.clip(start))
    }

    /// For `>` typed at `offset` in JavaScript, TSX, HTML or XML: the name of the open tag that it ends, if the last
    /// tree shows a new tag without a closing tag. The name is empty for `<>` of JSX. The rules are in section 5 of
    /// `docs/specs/languages-2.md` and `docs/specs/languages-3.md`.
    pub fn tag_to_close(&self, offset: usize) -> Option<String> {
        let dialect = tags::dialect(self.0.language)?;
        tags::tag_to_close(&self.0.tree, &self.0.snapshot, self.clip(offset), dialect)
    }

    /// For `/` typed at `offset` right after `<` in JavaScript, TSX, HTML or XML: the name of the nearest open tag
    /// without a closing tag, and the start of that tag. The name is empty for `<>` of JSX.
    pub fn tag_to_end(&self, offset: usize) -> Option<(String, usize)> {
        let dialect = tags::dialect(self.0.language)?;
        let (open, name) =
            tags::tag_to_end(&self.0.tree, &self.0.snapshot, self.clip(offset), dialect)?;
        Some((name, open.start_byte()))
    }

    /// For a closing tag of JSX, HTML or XML that starts at `offset`: the start of the open tag of its element.
    pub fn opening_tag(&self, offset: usize) -> Option<usize> {
        let dialect = tags::dialect(self.0.language)?;
        tags::opening_of(&self.0.tree, self.clip(offset), dialect)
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
