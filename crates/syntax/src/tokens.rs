//! What the tokens around an offset tell: the context, the brackets and the indent. The rules are in
//! `docs/specs/editing.md`, sections 2 to 6.
//!
//! Each answer reads the nodes on the path from the offset to the root, a few children of each, and at most [`SCAN`]
//! other nodes. A wide error node can have 100,000 children in one array, and there each walk to the child at an
//! offset reads all children before it, about 12 ns for each. So an answer walks to an offset only a few times.

use std::{collections::VecDeque, ops::Range};

use tree_sitter::{Node, Tree};
use verstack_text::Snapshot;

use crate::{Language, highlight::is_wide, select, tags};

/// The tokens of a language that the editor needs without a tree. The table is in `docs/specs/languages.md`,
/// section 5.
#[derive(Debug)]
pub struct Tokens {
    /// `None`: ⌘/ does nothing.
    pub line_comment: Option<&'static str>,
    /// The start and the end of a block comment. Only the languages of group 2 have them now.
    pub block_comment: Option<(&'static str, &'static str)>,
    /// The start and the end of a comment between the tags of a JSX element, where `//` is text.
    /// [`Syntax::in_jsx_children`](crate::Syntax::in_jsx_children) tells where.
    pub jsx_comment: Option<(&'static str, &'static str)>,
    /// A longer run of `/` than in these markers makes a normal comment.
    pub doc_comments: &'static [&'static str],
    /// Each opener with its closer.
    pub brackets: &'static [(char, char)],
    /// The quotes that pair and surround a selection.
    pub quotes: &'static [char],
    /// The characters that only surround a selection, as `*` in Markdown.
    pub surround: &'static [char],
    /// The words that can come right before the `"` of a string, as in `br"…"`.
    pub string_prefixes: &'static [&'static str],
    /// `'` also starts a lifetime or a label, so it pairs only after `(`, `[`, `{`, `=` or `|`. Else it pairs by the
    /// rule of `"`.
    pub lifetimes: bool,
}

const BRACKETS: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}')];

pub(crate) static RUST: Tokens = Tokens {
    line_comment: Some("//"),
    block_comment: None,
    jsx_comment: None,
    doc_comments: &["///", "//!"],
    brackets: BRACKETS,
    quotes: &['"', '\''],
    surround: &[],
    string_prefixes: &["r", "b", "br", "c", "cr"],
    lifetimes: true,
};

pub(crate) static JSON: Tokens = PLAIN;

/// Brackets and `"`, as in JSON.
const PLAIN: Tokens = Tokens {
    line_comment: None,
    block_comment: None,
    jsx_comment: None,
    doc_comments: &[],
    brackets: BRACKETS,
    quotes: &['"'],
    surround: &[],
    string_prefixes: &[],
    lifetimes: false,
};

pub(crate) static JSON_WITH_COMMENTS: Tokens = Tokens {
    line_comment: Some("//"),
    ..PLAIN
};

pub(crate) static TOML_AND_YAML: Tokens = Tokens {
    line_comment: Some("#"),
    quotes: &['"', '\''],
    ..PLAIN
};

/// Prose has apostrophes, so no quote pairs.
pub(crate) static MARKDOWN: Tokens = Tokens {
    quotes: &[],
    surround: &['"', '\'', '`', '*', '_'],
    ..PLAIN
};

/// The languages of group 2: `//` and `/* */`, and `'` pairs by the rule of `"`.
const C_LIKE: Tokens = Tokens {
    line_comment: Some("//"),
    block_comment: Some(("/*", "*/")),
    quotes: &['"', '\''],
    ..PLAIN
};

pub(crate) static JAVASCRIPT_AND_GO: Tokens = Tokens {
    quotes: &['"', '\'', '`'],
    ..C_LIKE
};

pub(crate) static JSX: Tokens = Tokens {
    jsx_comment: Some(("{/*", "*/}")),
    ..JAVASCRIPT_AND_GO
};

pub(crate) static SCSS_AND_PROTOBUF: Tokens = C_LIKE;

/// CSS has no line comment. There ⌘/ is to put the block markers around a line: planned in
/// `docs/specs/languages-2.md`, section 5.
pub(crate) static CSS: Tokens = Tokens {
    line_comment: None,
    ..C_LIKE
};

/// HTML and XML: ⌘/ puts `<!-- -->` around a line. Quotes pair only in tags: `docs/specs/languages-3.md`, section 5.
pub(crate) static MARKUP: Tokens = Tokens {
    block_comment: Some(("<!--", "-->")),
    quotes: &['"', '\''],
    ..PLAIN
};

/// The kind of text at an offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Code,
    /// In a string literal, also a raw one or one with a prefix.
    String,
    /// In a character literal.
    Char,
    /// In a line comment or at the end of its line, with its marker: `//`, `///`, `//!` or `#`.
    LineComment(&'static str),
    BlockComment,
}

/// Error regions further from the offset than this many nodes do not count for the opener. A scan of so many
/// nodes takes about 0.1 ms.
pub(crate) const SCAN: usize = 1_000;

/// The bytes before an offset that the first walk forward through a wide node reads: 4 KiB of brackets take about
/// 0.1 ms.
const WINDOW: usize = 4_096;

/// The whitespace that one level of indent adds, if the line of the opener does not end its whitespace with a tab.
const UNIT: &str = "    ";

/// Columns between tab stops, as in the editor.
const TAB_WIDTH: usize = 4;

pub(crate) fn context(
    language: Language,
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
) -> Context {
    use Language::*;
    let Some(before) = offset.checked_sub(1) else {
        return Context::Code;
    };
    // The smallest node is at most two levels below its literal or comment: `/` in the marker of a doc comment.
    for &n in select::path(tree, &(before..offset)).iter().rev().take(3) {
        let inside = n.start_byte() < offset && offset < n.end_byte();
        // A doc comment has its line break, and a plain one does not.
        let in_line = || {
            n.start_byte() < offset
                && offset <= snapshot.line_range(snapshot.point(n.start_byte()).line).end
        };
        let found = match (language, n.kind()) {
            // TypeScript and protobuf also have a keyword `string`, which is not named.
            (Rust, "string_literal" | "raw_string_literal")
            | (Json | JsonWithComments | Toml | Protobuf, "string")
            | (Yaml, "double_quote_scalar" | "single_quote_scalar" | "block_scalar")
            | (JavaScript | TypeScript | Tsx, "string" | "template_string")
            | (Css | Scss, "string_value")
            | (Go, "interpreted_string_literal" | "raw_string_literal")
            | (Html, "quoted_attribute_value")
            | (
                Xml,
                "AttValue" | "EntityValue" | "PubidLiteral" | "SystemLiteral" | "PseudoAttValue",
            ) if inside && n.is_named() => Some(Context::String),
            (JavaScript | TypeScript | Tsx, "template_substitution") if inside => {
                Some(Context::Code)
            }
            (Rust, "char_literal") | (Go, "rune_literal") if inside => Some(Context::Char),
            (Rust, "block_comment") | (Html, "comment") | (Xml, "Comment") if inside => {
                Some(Context::BlockComment)
            }
            (Rust, "line_comment") if in_line() => Some(Context::LineComment(marker(n))),
            (Css | Scss, "js_comment") if in_line() => Some(Context::LineComment("//")),
            (
                Json | JsonWithComments | JavaScript | TypeScript | Tsx | Css | Scss | Go
                | Protobuf,
                "comment",
            ) => {
                let start = n.start_byte();
                match snapshot.text(start..snapshot.clip(start + 2)) == "//" {
                    true if in_line() => Some(Context::LineComment("//")),
                    false if inside => Some(Context::BlockComment),
                    _ => None,
                }
            }
            (Toml | Yaml, "comment") if in_line() => Some(Context::LineComment("#")),
            _ => None,
        };
        if let Some(context) = found {
            return context;
        }
    }
    Context::Code
}

/// Whether `offset` is in the children of a JSX element: in its text, or at the start of an element or `{…}` between
/// its tags.
pub(crate) fn in_jsx_children(tree: &Tree, offset: usize) -> bool {
    let Some(mut node) = tree
        .root_node()
        .descendant_for_byte_range(offset, offset + 1)
    else {
        return false;
    };
    fn tag<'t>(element: Node<'t>, field: &str) -> Option<Node<'t>> {
        element.child_by_field_name(field)
    }
    if node.kind() == "jsx_element" && node.start_byte() < offset {
        // In the whitespace between the children.
        return tag(node, "open_tag").is_some_and(|open| open.end_byte() <= offset)
            && tag(node, "close_tag").is_none_or(|close| offset <= close.start_byte());
    }
    // From the first token of an element to the element.
    while let Some(parent) = node.parent()
        && parent.start_byte() == offset
    {
        node = parent;
    }
    node.parent().is_some_and(|parent| {
        parent.kind() == "jsx_element"
            && tag(parent, "open_tag") != Some(node)
            && tag(parent, "close_tag") != Some(node)
    })
}

/// Whether `offset` is in the text of a template string, not in a `${…}` of it.
pub(crate) fn in_template(tree: &Tree, offset: usize) -> bool {
    let path = select::path(tree, &(offset.saturating_sub(1)..offset));
    for node in path.iter().rev().take(3) {
        match node.kind() {
            "template_string" => return node.start_byte() < offset && offset < node.end_byte(),
            "template_substitution" => return false,
            _ => {}
        }
    }
    false
}

/// For `/*` at `start`: whether the block comment that it starts has no end of its own. Then the tree has no comment
/// there, or the comment takes the `*/` of a later comment.
pub(crate) fn comment_unclosed(
    language: Language,
    tree: &Tree,
    snapshot: &Snapshot,
    start: usize,
) -> bool {
    if language.tokens().block_comment != Some(("/*", "*/"))
        || snapshot.text(start..snapshot.clip(start + 2)) != "/*"
    {
        return false;
    }
    match tree.root_node().descendant_for_byte_range(start, start + 2) {
        Some(comment) if comment.kind() == "comment" && comment.start_byte() == start => {
            snapshot.text(start + 2..comment.end_byte()).contains("/*")
        }
        _ => context(language, tree, snapshot, start) == Context::Code,
    }
}

fn marker(comment: Node) -> &'static str {
    if comment.child_by_field_name("outer").is_some() {
        "///"
    } else if comment.child_by_field_name("inner").is_some() {
        "//!"
    } else {
        "//"
    }
}

/// The innermost opener before `offset` without a closer between them. Only real bracket tokens count, also those
/// in error nodes. A subtree without errors has balanced brackets, so only subtrees with errors are read token by
/// token. If they have more than [`SCAN`] nodes, only the brackets of the nodes around `offset` count.
pub(crate) fn opener(tree: &Tree, offset: usize) -> Option<Node<'_>> {
    let path = path(tree, offset);
    let mut depth = 0;
    let mut budget = SCAN;
    for &node in path.iter().rev() {
        // The nodes below one without errors have none either, so no scan ran before it, and `depth` is 0.
        if !node.has_error() {
            match own_opener(node, offset) {
                Some(open) => return Some(open),
                None => continue,
            }
        }
        match scan(node, offset, &mut depth, &mut budget) {
            Some(Some(open)) => return Some(open),
            Some(None) => {}
            None => return path.iter().rev().find_map(|&node| own_opener(node, offset)),
        }
    }
    None
}

/// The root and the nodes that have `offset` inside them, not at an end, the root first.
fn path(tree: &Tree, offset: usize) -> Vec<Node<'_>> {
    let mut path = vec![tree.root_node()];
    let mut cursor = tree.walk();
    while cursor.goto_first_child_for_byte(offset).is_some() && cursor.node().start_byte() < offset
    {
        path.push(cursor.node());
    }
    path
}

/// The opener of `node` itself, if it is before `offset` and its closer is not.
fn own_opener(node: Node<'_>, offset: usize) -> Option<Node<'_>> {
    let (open, close) = pair(node)?;
    let closed = !close.is_missing() && close.end_byte() <= offset;
    (open.end_byte() <= offset && !closed).then_some(open)
}

/// The brackets of a node that is not an error. The opener is one of the first four children, as in
/// `macro_rules! name {` or `#![`, and the closer one of the last four, as in `$( … ),*`. The closer can be missing.
fn pair(node: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    if node.is_error() {
        return None;
    }
    let mut cursor = node.walk();
    let mut open = None;
    let mut more = cursor.goto_first_child();
    for _ in 0..4 {
        if !more {
            break;
        }
        if bracket(cursor.node()).is_some_and(|(_, opens)| opens) {
            open = Some(cursor.node());
            break;
        }
        more = cursor.goto_next_sibling();
    }
    let open = open?;
    // A TOML table holds its pairs after the `]` of its header.
    if node.kind() == "table" {
        for _ in 0..3 {
            if !cursor.goto_next_sibling() {
                break;
            }
            if bracket(cursor.node()).is_some_and(|(_, opens)| !opens) {
                return Some((open, cursor.node()));
            }
        }
    }
    cursor.reset(node);
    cursor.goto_last_child();
    for _ in 0..4 {
        let child = cursor.node();
        if child == open {
            return None;
        }
        if bracket(child).is_some_and(|(_, opens)| !opens) {
            return Some((open, child));
        }
        if !cursor.goto_previous_sibling() {
            return None;
        }
    }
    None
}

/// Goes back through the children of `node` that end at or before `offset`, the last first, and into those with
/// errors. Returns the first opener without a closer, counted with `depth`, the closers without an opener so far.
/// `None` if the budget ends.
fn scan<'t>(
    node: Node<'t>,
    offset: usize,
    depth: &mut usize,
    budget: &mut usize,
) -> Option<Option<Node<'t>>> {
    for child in before(node, offset, *budget + 1) {
        *budget = budget.checked_sub(1)?;
        match bracket(child) {
            Some((_, false)) => *depth += 1,
            Some((_, true)) if *depth == 0 => return Some(Some(child)),
            Some((_, true)) => *depth -= 1,
            None if child.has_error() => {
                if let Some(open) = scan(child, child.end_byte(), depth, budget)? {
                    return Some(Some(open));
                }
            }
            None => {}
        }
    }
    Some(None)
}

/// The children of `node` that end at or before `offset`, the last first, at most `count` of them. In a wide node a
/// step back to a child on another line counts all children before it, so there walks go forward: one from
/// [`WINDOW`] bytes before `offset`, and if more children are necessary, one from the first child to the first child
/// of the walk before.
pub(crate) fn before<'t>(
    node: Node<'t>,
    offset: usize,
    count: usize,
) -> impl Iterator<Item = Node<'t>> {
    let wide = is_wide(node);
    let mut cursor = node.walk();
    let mut more = !wide
        && match cursor.goto_first_child_for_byte(offset) {
            Some(_) => cursor.goto_previous_sibling(),
            None => cursor.goto_last_child(),
        };
    let mut first = true;
    // In a wide node: the children read and not given yet, the last at the end, and the first child read.
    let mut read = VecDeque::new();
    let mut edge = None;
    let mut walks = 0;
    let back = std::iter::from_fn(move || {
        if !wide {
            more = more && (std::mem::take(&mut first) || cursor.goto_previous_sibling());
            return more.then(|| cursor.node());
        }
        // The first walk finds nothing if one child spans the start of the window and `offset`.
        while read.is_empty() && walks < 2 {
            walks += 1;
            cursor.reset(node);
            let mut more = if walks == 1 {
                (cursor.goto_first_child_for_byte(offset.saturating_sub(WINDOW))).is_some()
            } else {
                cursor.goto_first_child()
            };
            while more && Some(cursor.node()) != edge && cursor.node().end_byte() <= offset {
                if read.len() == count {
                    read.pop_front();
                }
                read.push_back(cursor.node());
                more = cursor.goto_next_sibling();
            }
            edge = read.front().copied().or(edge);
        }
        read.pop_back()
    });
    back.take(count)
}

/// For a real bracket token: its opener, and whether it is the opener.
fn bracket(node: Node) -> Option<(char, bool)> {
    if node.is_named() || node.is_missing() {
        return None;
    }
    match node.kind() {
        "(" => Some(('(', true)),
        "[" => Some(('[', true)),
        "{" => Some(('{', true)),
        ")" => Some(('(', false)),
        "]" => Some(('[', false)),
        "}" => Some(('{', false)),
        _ => None,
    }
}

/// The bracket token that matches the one at `offset`: the other bracket of its node. In an error node, the
/// brackets next to each other in it pair up.
pub(crate) fn matching(tree: &Tree, offset: usize) -> Option<Node<'_>> {
    let token = tree
        .root_node()
        .descendant_for_byte_range(offset, offset + 1)?;
    let (kind, opens) = bracket(token)?;
    if token.start_byte() != offset {
        return None;
    }
    let parent = token.parent()?;
    if !parent.is_error() {
        let (open, close) = pair(parent)?;
        let other = if token == open {
            close
        } else if token == close {
            open
        } else {
            return None;
        };
        return (!other.is_missing()).then_some(other);
    }
    let siblings: Box<dyn Iterator<Item = Node>> = if opens {
        let mut cursor = parent.walk();
        cursor.goto_first_child_for_byte(offset);
        let after = std::iter::from_fn(move || cursor.goto_next_sibling().then(|| cursor.node()));
        Box::new(after.take(SCAN))
    } else {
        Box::new(before(parent, offset, SCAN))
    };
    let mut depth = 0;
    for sibling in siblings {
        match bracket(sibling) {
            Some((_, o)) if o == opens => depth += 1,
            Some((k, _)) if depth == 0 => return (k == kind).then_some(sibling),
            Some(_) => depth -= 1,
            None => {}
        }
    }
    None
}

/// The last token that starts before `range.end` and ends after `range.start`. Comments and missing tokens, which
/// are empty, do not count. A string literal is one token.
pub(crate) fn last_token(tree: &Tree, range: Range<usize>) -> Option<Node<'_>> {
    let root = tree.root_node();
    if root.start_byte() >= range.end {
        return None;
    }
    let mut cursor = root.walk();
    // Down to the last token that starts before the end. Each node on the way starts before it, so its first child
    // does too.
    while !is_token(cursor.node()) {
        match cursor.goto_first_child_for_byte(range.end) {
            Some(_) if cursor.node().start_byte() >= range.end => {
                cursor.goto_previous_sibling();
            }
            Some(_) => {}
            None => {
                if !cursor.goto_last_child() {
                    break;
                }
            }
        }
    }
    loop {
        let node = cursor.node();
        if node.end_byte() <= range.start {
            return None;
        }
        let comment = matches!(node.kind(), "line_comment" | "block_comment");
        if !comment && node.start_byte() < node.end_byte().min(range.end) {
            return Some(node);
        }
        // To the token before.
        while !cursor.goto_previous_sibling() {
            if !cursor.goto_parent() {
                return None;
            }
        }
        while !is_token(cursor.node()) && cursor.goto_last_child() {}
    }
}

/// A node that counts as one token: a leaf, a literal with its quotes, or a comment.
fn is_token(node: Node) -> bool {
    node.child_count() == 0
        || matches!(
            node.kind(),
            "string_literal" | "raw_string_literal" | "line_comment" | "block_comment"
        )
}

/// The whitespace for a new line at `offset`, by section 5. `first` is the first character of the new line after
/// its whitespace.
pub(crate) fn indent(
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
    first: Option<char>,
) -> String {
    let (base, unit) = match inside(tree, snapshot, offset, first, UNIT) {
        Some(Inside::Closer(whitespace)) => return whitespace,
        Some(Inside::Line(base, unit)) => (base, unit),
        None => (String::new(), UNIT),
    };
    // A `{` on a line of its own ends a header of many lines, as in `if a\n    && b\n{`.
    if first == Some('{') {
        return base;
    }
    let line_start = snapshot.line_range(snapshot.point(offset).line).start;
    let Some(last) = last_token(tree, line_start..offset) else {
        return base;
    };
    let before = whitespace(snapshot, line_start);
    // By the text, because in a macro such as `proptest!` an attribute is only tokens.
    let code = line_start + before.len();
    let attribute = last.kind() == "]"
        && ["#[", "#!["]
            .iter()
            .any(|marker| snapshot.text(code..snapshot.clip(code + marker.len())) == *marker);
    if attribute || matches!(last.kind(), ";" | "," | "{" | "(" | "[" | "}") {
        return base;
    }
    let before = before[..before.len().min(offset - line_start)].to_owned();
    // A line that starts with a closer ends a group of many lines, and the code after it goes on at the indent of
    // the line that opened the group, as in `})` and then `.detach();`.
    let closes = matches!(
        snapshot.chunk_at(code).chars().next(),
        Some(')' | ']' | '}')
    );
    if columns(&before) > columns(&base) || closes && columns(&before) == columns(&base) {
        before
    } else {
        base + unit
    }
}

/// Where a new line goes in the innermost opener before it.
pub(crate) enum Inside {
    /// The new line starts with the closer of the opener: the whitespace of the line of the opener.
    Closer(String),
    /// Else that whitespace and one unit, and the unit: a tab if that whitespace ends with one.
    Line(String, &'static str),
}

/// For a new line at `offset`: the place in the innermost opener before it, `None` without one. `first` is the first
/// character of the new line after its whitespace.
pub(crate) fn inside(
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
    first: Option<char>,
    unit: &'static str,
) -> Option<Inside> {
    let open = opener(tree, offset)?;
    let whitespace = whitespace(snapshot, open.start_byte());
    let closer = match open.kind() {
        "(" => ')',
        "[" => ']',
        _ => '}',
    };
    if first == Some(closer) {
        return Some(Inside::Closer(whitespace));
    }
    let unit = if whitespace.ends_with('\t') {
        "\t"
    } else {
        unit
    };
    Some(Inside::Line(whitespace + unit, unit))
}

/// The whitespace for a new line at `offset` in JSON, TOML and the languages of group 2: the opener rules without the
/// steps for a continuation. A line of JavaScript or Go often ends without `;`, and the steps would add a unit after
/// it. Outside brackets a JSON line has no indent, and a line of another language keeps the indent of the line above.
pub(crate) fn bracket_indent(
    language: Language,
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
    first: Option<char>,
    unit: &'static str,
) -> String {
    // The nearest place wins: a bracket in a clause, or a clause in a bracket.
    if let Some((start, closes)) = clause(language, tree, snapshot, offset, first)
        && opener(tree, offset).is_none_or(|open| open.start_byte() < start)
    {
        let whitespace = whitespace(snapshot, start);
        if closes {
            return whitespace;
        }
        let unit = if whitespace.ends_with('\t') {
            "\t"
        } else {
            unit
        };
        return whitespace + unit;
    }
    match inside(tree, snapshot, offset, first, unit) {
        Some(Inside::Closer(whitespace) | Inside::Line(whitespace, _)) => whitespace,
        None if matches!(language, Language::Json | Language::JsonWithComments) => String::new(),
        None => line_whitespace(snapshot, offset),
    }
}

/// For a new line at `offset` after the `:` of a `case` clause, or in the children of an element of JSX, HTML or XML:
/// the start of the clause or of the open tag of the element. The new line goes one unit deeper than its line. If it
/// starts with the closing tag of the element (`true`), it goes to the level of the open tag.
fn clause(
    language: Language,
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
    first: Option<char>,
) -> Option<(usize, bool)> {
    use Language::*;
    let cases: &[&str] = match language {
        JavaScript | TypeScript | Tsx => &["switch_case", "switch_default"],
        Go => &[
            "expression_case",
            "default_case",
            "type_case",
            "communication_case",
        ],
        _ => &[],
    };
    let path = select::path(tree, &(offset.saturating_sub(1)..offset));
    let case = path.iter().rev().find(|node| {
        let mut cursor = node.walk();
        cases.contains(&node.kind())
            && (node.children(&mut cursor))
                .any(|child| child.kind() == ":" && child.end_byte() <= offset)
    });
    let case = case.map(|case| (case.start_byte(), false));
    let tag = tags::dialect(language)
        .and_then(|dialect| tags::open_tag(&path, offset, snapshot, dialect))
        .map(|(open, _)| {
            let next = (snapshot.chunks(offset..snapshot.len()))
                .flat_map(str::chars)
                .skip_while(|c| c.is_whitespace())
                .take(2);
            let closes = first == Some('<') && next.eq("</".chars());
            (open.start_byte(), closes)
        });
    [case, tag]
        .into_iter()
        .flatten()
        .max_by_key(|&(start, _)| start)
}

/// The whitespace at the start of the line of `offset`, but not after `offset`.
pub(crate) fn line_whitespace(snapshot: &Snapshot, offset: usize) -> String {
    let mut whitespace = whitespace(snapshot, offset);
    let line_start = snapshot.line_range(snapshot.point(offset).line).start;
    whitespace.truncate(offset - line_start);
    whitespace
}

/// Spaces for each unit of indent that a file can have.
const SPACES: &str = "        ";

/// How many lines at the start of a file show its indent unit.
const UNIT_LINES: usize = 1_000;

/// The most bytes that the unit reads, so that a minified JSON of 20 MB on one line costs nothing.
const UNIT_BYTES: usize = 256 * 1024;

/// The unit of indent of a file that is not Rust: the smallest step of 2 or more spaces from a line to a deeper next
/// line, in the first [`UNIT_LINES`] lines. Blank lines and lines that start with a tab do not count. If `tabs`, the
/// unit is a tab when more indented lines start with a tab than with a space. `None`: the file has no such step.
pub(crate) fn unit_of(snapshot: &Snapshot, tabs: bool) -> Option<&'static str> {
    let lines = snapshot.line_count().min(UNIT_LINES);
    let end = snapshot.line_range(lines - 1).end.min(UNIT_BYTES);
    let text = snapshot.text(0..snapshot.clip(end));
    let mut above: Option<usize> = None;
    let mut step: Option<usize> = None;
    let (mut tabbed, mut spaced) = (0, 0);
    for line in text.split('\n') {
        let spaces = line.len() - line.trim_start_matches(' ').len();
        match line[spaces..].chars().next() {
            None | Some('\r') => continue,
            Some('\t') => {
                tabbed += 1;
                above = None;
                continue;
            }
            Some(_) => {}
        }
        if spaces > 0 {
            spaced += 1;
        }
        if let Some(above) = above
            && spaces >= above + 2
        {
            step = Some(step.map_or(spaces - above, |step| step.min(spaces - above)));
        }
        above = Some(spaces);
    }
    if tabs && tabbed > spaced {
        return Some("\t");
    }
    step.map(|step| &SPACES[..step.min(SPACES.len())])
}

/// The spaces and tabs at the start of the line of `offset`.
fn whitespace(snapshot: &Snapshot, offset: usize) -> String {
    let line = snapshot.line_range(snapshot.point(offset).line);
    let mut whitespace = String::new();
    for chunk in snapshot.chunks(line) {
        let end = chunk.find(|c| c != ' ' && c != '\t').unwrap_or(chunk.len());
        whitespace.push_str(&chunk[..end]);
        if end < chunk.len() {
            break;
        }
    }
    whitespace
}

fn columns(whitespace: &str) -> usize {
    whitespace.chars().fold(0, |column, c| match c {
        '\t' => column + TAB_WIDTH - column % TAB_WIDTH,
        _ => column + 1,
    })
}
