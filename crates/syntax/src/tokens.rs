//! What the tokens around an offset tell: the context, the brackets and the indent. The rules are in
//! `docs/specs/editing.md`, sections 2 to 6.
//!
//! Each answer reads the nodes on the path from the offset to the root, a few children of each, and at most [`SCAN`]
//! other nodes. A node can have 100,000 children, and there one step to the next child costs about 100 ns, so no
//! answer goes through all children of a node.

use std::ops::Range;

use tree_sitter::{Node, Tree};
use verstack_text::Snapshot;

/// The tokens of a language that the editor needs without a tree.
#[derive(Debug)]
pub struct Tokens {
    pub line_comment: &'static str,
    /// A longer run of `/` than in these markers makes a normal comment.
    pub doc_comments: &'static [&'static str],
    /// Each opener with its closer.
    pub brackets: &'static [(char, char)],
    pub quotes: &'static [char],
    /// The words that can come right before the `"` of a string, as in `br"…"`.
    pub string_prefixes: &'static [&'static str],
}

pub(crate) static RUST: Tokens = Tokens {
    line_comment: "//",
    doc_comments: &["///", "//!"],
    brackets: &[('(', ')'), ('[', ']'), ('{', '}')],
    quotes: &['"', '\''],
    string_prefixes: &["r", "b", "br", "c", "cr"],
};

/// The kind of text at an offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Code,
    /// In a string literal, also a raw one or one with a prefix.
    String,
    /// In a character literal.
    Char,
    /// In a line comment or at the end of its line, with its marker: `//`, `///` or `//!`.
    LineComment(&'static str),
    BlockComment,
}

/// Error regions further from the offset than this many nodes do not count for the opener. A scan of so many
/// nodes takes about 0.1 ms.
const SCAN: usize = 1_000;

/// The whitespace that one level of indent adds, if the line of the opener does not end its whitespace with a tab.
const UNIT: &str = "    ";

/// Columns between tab stops, as in the editor.
const TAB_WIDTH: usize = 4;

pub(crate) fn context(tree: &Tree, snapshot: &Snapshot, offset: usize) -> Context {
    let Some(before) = offset.checked_sub(1) else {
        return Context::Code;
    };
    let mut node = tree.root_node().descendant_for_byte_range(before, offset);
    // The smallest node is at most two levels below its literal or comment: `/` in the marker of a doc comment.
    for _ in 0..3 {
        let Some(n) = node else { break };
        let inside = n.start_byte() < offset && offset < n.end_byte();
        match n.kind() {
            "string_literal" | "raw_string_literal" if inside => return Context::String,
            "char_literal" if inside => return Context::Char,
            "block_comment" if inside => return Context::BlockComment,
            // A doc comment has its line break, and a plain one does not.
            "line_comment"
                if n.start_byte() < offset
                    && offset <= snapshot.line_range(snapshot.point(n.start_byte()).line).end =>
            {
                return Context::LineComment(marker(n));
            }
            _ => {}
        }
        node = n.parent();
    }
    Context::Code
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
    let mut cursor = node.walk();
    let started = match cursor.goto_first_child_for_byte(offset) {
        Some(_) => cursor.goto_previous_sibling(),
        None => cursor.goto_last_child(),
    };
    if !started {
        return Some(None);
    }
    loop {
        *budget = budget.checked_sub(1)?;
        let child = cursor.node();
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
        if !cursor.goto_previous_sibling() {
            return Some(None);
        }
    }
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
    let mut cursor = parent.walk();
    cursor.goto_first_child_for_byte(offset);
    let mut depth = 0;
    for _ in 0..SCAN {
        let moved = if opens {
            cursor.goto_next_sibling()
        } else {
            cursor.goto_previous_sibling()
        };
        if !moved {
            return None;
        }
        match bracket(cursor.node()) {
            Some((_, o)) if o == opens => depth += 1,
            Some((k, _)) if depth == 0 => return (k == kind).then(|| cursor.node()),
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
    let opener = opener(tree, offset);
    let (base, unit) = match opener {
        Some(open) => {
            let whitespace = whitespace(snapshot, open.start_byte());
            let closer = match open.kind() {
                "(" => ')',
                "[" => ']',
                _ => '}',
            };
            if first == Some(closer) {
                return whitespace;
            }
            let unit = if whitespace.ends_with('\t') {
                "\t"
            } else {
                UNIT
            };
            (whitespace + unit, unit)
        }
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
