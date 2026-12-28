//! Extend Selection: ranges around a selection, from small to large.
//!
//! Steps from the tree, for each named node that contains the selection, or the code next to the spaces at a caret:
//! - the node;
//! - the content of a string or a character, without quotes;
//! - the ranges of inner trees that the caller gives, as Markdown bold text without its `**` and with it;
//! - the content of a group in brackets, without them and without whitespace at its ends, then the group;
//! - a line comment with the line comments directly above and below it;
//! - an item with its attributes and doc comments directly above it.
//!
//! Each of these that covers whole lines also gives those lines with the last line break. The first step is the word
//! or the spaces at the caret, the last one is the file.
//!
//! Some nodes give no step that a person can use, so they are not in the list: anonymous nodes (a keyword is also
//! a word, and one bracket or operator alone is not useful), nodes of error recovery, and the root, because the file
//! is the last step. A step that does not grow the selection is left out.

use std::ops::Range;

use tree_sitter::{Node, Tree, TreeCursor};
use verstack_text::Snapshot;

/// A plain block search stops after this many lines in each direction, so that a file without empty lines does not
/// stop the UI thread.
const BLOCK_LINES: usize = 1_000;

/// After an error, tree-sitter can nest the rest of the file 5,000 levels deep. Nobody extends a selection so many
/// times, so only this many of the innermost nodes give steps.
const LEVELS: usize = 200;

pub(crate) fn steps(
    tree: &Tree,
    snapshot: &Snapshot,
    selection: Range<usize>,
    inner: Vec<Range<usize>>,
) -> Vec<Range<usize>> {
    let mut candidates = inner;
    let first = word(snapshot, &selection);
    let mut seeds = vec![first.clone().unwrap_or(selection.clone())];
    // Spaces at the start or the end of a line belong to the lines of the code after or before them.
    if let Some(spaces) = &first
        && char_after(snapshot, spaces.start).is_some_and(is_space)
    {
        seeds.push(spaces.end..spaces.end);
        seeds.push(spaces.start.saturating_sub(1)..spaces.start);
    }
    let mut cursor = tree.walk();
    for seed in seeds {
        let path = path(tree, &seed);
        // Without the root, which is the file.
        for pair in path[path.len().saturating_sub(LEVELS + 1)..].windows(2) {
            let [parent, n] = [pair[0], pair[1]];
            if n.is_named() && !n.is_error() && !n.is_missing() {
                candidates.push(n.byte_range());
                content(n, snapshot, &mut candidates);
                let siblings = Siblings {
                    cursor: &mut cursor,
                    parent,
                    snapshot,
                };
                neighbours(siblings, n, snapshot, &mut candidates);
            }
        }
    }
    candidates.push(0..snapshot.len());
    let lines: Vec<_> = candidates
        .iter()
        .filter_map(|range| whole_lines(snapshot, range))
        .collect();
    candidates.extend(lines);
    chain(selection, first, candidates)
}

/// The root and the nodes down to the smallest one that contains `range`, by the rule of
/// [`Node::descendant_for_byte_range`]. One walk down: [`Node::parent`] walks down from the root at each call, and
/// after an error the tree can be 10,000 levels deep.
pub(crate) fn path<'t>(tree: &'t Tree, range: &Range<usize>) -> Vec<Node<'t>> {
    let mut cursor = tree.walk();
    let mut path = vec![cursor.node()];
    // A long list of children is a balanced tree of hidden nodes, and this skips the children that end before the
    // range in it. tree-sitter 0.27.3 gives no child if it goes into a hidden node whose visible children all end
    // before the goal, and does not try the next one, as in a TOML table with a comment. Then the walk goes from the
    // first child.
    'down: while cursor
        .goto_first_child_for_byte(range.start.saturating_sub(1))
        .is_some()
        || cursor.goto_first_child()
    {
        loop {
            let node = cursor.node();
            let (start, end) = (node.start_byte(), node.end_byte());
            // The node reaches the end of the range, and goes past its start; an empty node may end at the start.
            let reaches =
                end >= range.end && (end > range.start || start == end && end == range.start);
            if reaches {
                if range.start < start {
                    break 'down;
                }
                path.push(node);
                continue 'down;
            }
            if !cursor.goto_next_sibling() {
                break 'down;
            }
        }
    }
    path
}

pub(crate) fn plain_steps(snapshot: &Snapshot, selection: Range<usize>) -> Vec<Range<usize>> {
    let mut candidates = Vec::new();
    let first = snapshot.point(selection.start).line;
    let last = last_line(snapshot, &selection);
    candidates.push(lines(snapshot, first, last));
    let blank = |line| is_blank(snapshot, snapshot.line_range(line));
    if !blank(first) {
        let count = snapshot.line_count();
        let top = (first.saturating_sub(BLOCK_LINES)..first)
            .rev()
            .find(|&line| blank(line))
            .map(|line| line + 1)
            .or((first <= BLOCK_LINES).then_some(0));
        let end = (last + 1 + BLOCK_LINES).min(count);
        let bottom = (last + 1..end)
            .find(|&line| blank(line))
            .map(|line| line - 1)
            .or((end == count).then_some(count - 1));
        // Without an empty line within the limit, the block is too large to be a useful step.
        if let (Some(top), Some(bottom)) = (top, bottom) {
            candidates.push(lines(snapshot, top, bottom));
        }
    }
    candidates.push(0..snapshot.len());
    let word = word(snapshot, &selection);
    chain(selection, word, candidates)
}

/// The word or the spaces first, if there are, and then each next step is the smallest candidate that contains the
/// step before it and is larger.
fn chain(
    selection: Range<usize>,
    first: Option<Range<usize>>,
    mut candidates: Vec<Range<usize>>,
) -> Vec<Range<usize>> {
    candidates.sort_by_key(|range| (range.len(), range.start));
    let mut steps: Vec<Range<usize>> = first
        .filter(|first| first.len() > selection.len())
        .into_iter()
        .collect();
    for range in candidates {
        let current = steps.last().unwrap_or(&selection);
        if range.start <= current.start && current.end <= range.end && range.len() > current.len() {
            steps.push(range);
        }
    }
    steps
}

/// The word at a caret, or the spaces and tabs around it. A caret at the end of a word takes this word. For a
/// selection in one word, this word.
fn word(snapshot: &Snapshot, selection: &Range<usize>) -> Option<Range<usize>> {
    let at = selection.start;
    let after = char_after(snapshot, at);
    let before = char_before(snapshot, at).filter(|_| selection.is_empty());
    let run = if after.is_some_and(is_word) {
        snapshot.run_at(at)
    } else if before.is_some_and(is_word) {
        snapshot.run_at(snapshot.previous_caret(at))
    } else if after.is_some_and(is_space) {
        snapshot.run_at(at)
    } else if before.is_some_and(is_space) {
        snapshot.run_at(snapshot.previous_caret(at))
    } else {
        return None;
    };
    (run.end >= selection.end).then_some(run)
}

/// For a string or a character: its content. For a group in brackets: its content and the group.
fn content(node: Node, snapshot: &Snapshot, found: &mut Vec<Range<usize>>) {
    match node.kind() {
        // A raw string has its content as a node. These are the strings of Rust, JSON, TOML and YAML, and of the
        // languages of group 2.
        "string_literal"
        | "string"
        | "double_quote_scalar"
        | "single_quote_scalar"
        | "template_string"
        | "string_value"
        | "interpreted_string_literal" => {
            let mut cursor = node.walk();
            cursor.goto_first_child();
            let open = cursor.node();
            cursor.reset(node);
            cursor.goto_last_child();
            let close = cursor.node();
            if open != close && !close.is_missing() {
                found.push(open.end_byte()..close.start_byte());
            }
        }
        "char_literal" | "rune_literal" => {
            let range = node.byte_range();
            let prefix = usize::from(snapshot.chunk_at(range.start).starts_with('b'));
            if range.len() >= prefix + 2 {
                found.push(range.start + prefix + 1..range.end - 1);
            }
        }
        _ => {
            if let Some((content, group)) = group(node, snapshot) {
                found.extend([content, group]);
            }
        }
    }
}

/// The content of a group in brackets, without whitespace at its ends, and the group with the brackets.
fn group(node: Node, snapshot: &Snapshot) -> Option<(Range<usize>, Range<usize>)> {
    let mut cursor = node.walk();
    if !cursor.goto_last_child() {
        return None;
    }
    let close = cursor.node();
    let open_kind = match close.kind() {
        ")" => "(",
        "]" => "[",
        "}" => "{",
        _ => return None,
    };
    if close.is_missing() {
        return None;
    }
    // The opening bracket is near the start: after a label of a block, or after `#` and `!` of an attribute.
    cursor.reset(node);
    cursor.goto_first_child();
    for _ in 0..3 {
        let open = cursor.node();
        if open == close {
            return None;
        }
        if open.kind() == open_kind {
            let content = trim(snapshot, open.end_byte()..close.start_byte());
            return Some((content, open.start_byte()..close.end_byte()));
        }
        if !cursor.goto_next_sibling() {
            return None;
        }
    }
    None
}

/// For a line comment: the line comments directly above and below it, of the same kind. For an item: the item with
/// its attributes and doc comments directly above it. For an attribute or a doc comment: the same for the item below.
fn neighbours<'t>(
    mut siblings: Siblings<'_, 't>,
    node: Node<'t>,
    snapshot: &Snapshot,
    found: &mut Vec<Range<usize>>,
) {
    let adjacent = |upper: &Node, lower: &Node| {
        let last = snapshot.clip(upper.end_byte().saturating_sub(1));
        snapshot.point(lower.start_byte()).line <= snapshot.point(last).line + 1
    };
    if node.kind() == "line_comment" {
        let doc = is_doc(node);
        let same = |n: &Node| {
            n.kind() == "line_comment"
                && is_doc(*n) == doc
                && is_blank(
                    snapshot,
                    line_start(snapshot, n.start_byte())..n.start_byte(),
                )
        };
        if same(&node) {
            let mut first = node;
            while let Some(n) = siblings
                .next(first, false, false)
                .filter(|n| same(n) && adjacent(n, &first))
            {
                first = n;
            }
            let mut last = node;
            while let Some(n) = siblings
                .next(last, true, false)
                .filter(|n| same(n) && adjacent(&last, n))
            {
                last = n;
            }
            found.push(first.start_byte()..last.end_byte());
        }
    }
    let mut item = node;
    while is_attached(item) {
        match siblings
            .next(item, true, true)
            .filter(|n| adjacent(&item, n))
        {
            // A plain comment is not an item.
            Some(n) if is_attached(n) || !n.is_extra() => item = n,
            _ => return,
        }
    }
    let mut first = item;
    while let Some(n) = siblings
        .next(first, false, true)
        .filter(|n| is_attached(*n) && adjacent(n, &first))
    {
        first = n;
    }
    if first != item {
        found.push(first.start_byte()..item.end_byte());
    }
}

/// The siblings of the children of `parent`. [`Node::prev_sibling`] and the like find the parent with a walk down from
/// the root, and after an error the tree can be 5,000 levels deep.
struct Siblings<'a, 't> {
    cursor: &'a mut TreeCursor<'t>,
    parent: Node<'t>,
    snapshot: &'a Snapshot,
}

impl<'t> Siblings<'_, 't> {
    /// The sibling after `node` or before it, only a named one if `named`, on the line next to `node` or nearer.
    /// Only such a sibling is a neighbour. An error node can have 100,000 brackets without a name, and in it a step
    /// back to another line counts all children before it.
    fn next(&mut self, node: Node<'t>, after: bool, named: bool) -> Option<Node<'t>> {
        let line = |offset: usize| self.snapshot.point(self.snapshot.clip(offset)).line;
        let top = line(node.start_byte());
        let bottom = line(node.end_byte().saturating_sub(1));
        let cursor = &mut *self.cursor;
        cursor.reset(self.parent);
        cursor.goto_first_child_for_byte(node.start_byte())?;
        while cursor.node() != node {
            if !cursor.goto_next_sibling() {
                return None;
            }
        }
        loop {
            let moved = if after {
                cursor.goto_next_sibling()
            } else {
                cursor.goto_previous_sibling()
            };
            if !moved {
                return None;
            }
            let sibling = cursor.node();
            let far = if after {
                line(sibling.start_byte()) > bottom + 1
            } else {
                line(sibling.end_byte().saturating_sub(1)) + 1 < top
            };
            if far {
                return None;
            }
            if !named || sibling.is_named() {
                return Some(sibling);
            }
        }
    }
}

/// An outer attribute or an outer doc comment: a part of the item below it.
fn is_attached(node: Node) -> bool {
    match node.kind() {
        "attribute_item" => true,
        "line_comment" | "block_comment" => node.child_by_field_name("outer").is_some(),
        _ => false,
    }
}

fn is_doc(comment: Node) -> bool {
    comment.child_by_field_name("outer").is_some() || comment.child_by_field_name("inner").is_some()
}

/// If `range` has only spaces and tabs before it and after it on its lines: these lines with the last line break.
fn whole_lines(snapshot: &Snapshot, range: &Range<usize>) -> Option<Range<usize>> {
    if range.is_empty() {
        return None;
    }
    let start = line_start(snapshot, range.start);
    if !is_blank(snapshot, start..range.start) {
        return None;
    }
    let last = last_line(snapshot, range);
    let end = snapshot.line_range(last).end;
    // A doc comment ends after its line break.
    if range.end <= end && !is_blank(snapshot, range.end..end) {
        return None;
    }
    Some(lines(snapshot, snapshot.point(start).line, last))
}

/// The lines from `first` to `last` with the line break after `last`.
fn lines(snapshot: &Snapshot, first: usize, last: usize) -> Range<usize> {
    let start = snapshot.line_range(first).start;
    let end = snapshot.line_range(last).end;
    start..(end + 1).min(snapshot.len())
}

/// The line of the last character of a range that ends with a line break, else the line of its end.
fn last_line(snapshot: &Snapshot, range: &Range<usize>) -> usize {
    if !range.is_empty() && char_before(snapshot, range.end) == Some('\n') {
        snapshot.point(range.end - 1).line
    } else {
        snapshot.point(range.end).line
    }
}

fn line_start(snapshot: &Snapshot, offset: usize) -> usize {
    snapshot.line_range(snapshot.point(offset).line).start
}

/// Whether the range has only spaces and tabs. Stops at the first other character.
fn is_blank(snapshot: &Snapshot, range: Range<usize>) -> bool {
    snapshot
        .chunks(range)
        .all(|chunk| chunk.chars().all(is_space))
}

/// The range without whitespace at its ends.
fn trim(snapshot: &Snapshot, range: Range<usize>) -> Range<usize> {
    let mut start = range.start;
    'chunks: for chunk in snapshot.chunks(range.clone()) {
        for c in chunk.chars() {
            if !c.is_whitespace() {
                break 'chunks;
            }
            start += c.len_utf8();
        }
    }
    let mut end = range.end;
    while end > start && char_before(snapshot, end).is_some_and(char::is_whitespace) {
        end = snapshot.clip(end - 1);
    }
    start..end
}

fn char_after(snapshot: &Snapshot, offset: usize) -> Option<char> {
    snapshot.chunk_at(offset).chars().next()
}

fn char_before(snapshot: &Snapshot, offset: usize) -> Option<char> {
    let previous = snapshot.clip(offset.checked_sub(1)?);
    char_after(snapshot, previous)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t'
}
