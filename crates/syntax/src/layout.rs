//! The indent and the list items of the languages where the indent is a part of the meaning: YAML and Markdown. The
//! rules are in `docs/specs/languages.md`, section 5.

use std::ops::Range;

use tree_sitter::{Node, Tree};
use verstack_text::Snapshot;

use crate::{
    Context, Language,
    tokens::{self, Inside},
};

/// A list item whose marker is on a line: a YAML item, or a Markdown item outside a quote.
#[derive(Debug, PartialEq, Eq)]
pub struct Item {
    /// The marker and one space after it, in Markdown with all its spaces and a task box: `- `, `1. `, `- [x] `.
    pub marker: Range<usize>,
    /// The start of a new line after this item, with its indent: `  - `, `2. `, `- [ ] `. `None` for a YAML item
    /// that holds a mapping or a block scalar, and for a Markdown item after other text than whitespace: the new line
    /// gets the indent of [`crate::Syntax::indent`], without a marker.
    pub next: Option<String>,
    /// The start of the line when ⏎ removes the marker of an empty item: in YAML the whitespace of the level of the
    /// parent, in Markdown the whitespace before the marker.
    pub outer: String,
}

/// The innermost item whose marker is on the line of `offset` and starts before it.
pub(crate) fn item(
    language: Language,
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
) -> Option<Item> {
    let line = snapshot.line_range(snapshot.point(offset).line);
    let text = snapshot.text(line.clone());
    let mut at = line.start + text.len() - text.trim_start_matches([' ', '\t']).len();
    let mut found = None;
    // `- - a` has two markers on one line.
    while at < offset {
        let Some(marker) = tree.root_node().descendant_for_byte_range(at, at + 1) else {
            break;
        };
        let item = marker.parent().filter(|_| marker.start_byte() == at);
        let Some(item) = item.filter(|item| match language {
            Language::Yaml => marker.kind() == "-" && item.kind() == "block_sequence_item",
            _ => marker.kind().starts_with("list_marker_"),
        }) else {
            break;
        };
        let mut end = marker.end_byte();
        if language == Language::Yaml && snapshot.chunk_at(end).starts_with(' ') {
            end += 1;
        }
        at = end + text[end - line.start..].len() - text[end - line.start..].trim_start().len();
        found = Some((marker, item, end));
    }
    let (marker, item, end) = found?;
    let column = marker.start_byte() - line.start;
    Some(match language {
        Language::Yaml => {
            let block = item
                .child(1)
                .is_some_and(|value| value.kind() == "block_node");
            // The level of the parent: its key, or the marker of the item that holds this list.
            let parent = item
                .parent()
                .and_then(|list| list.parent())
                .and_then(|node| node.parent())
                .filter(|parent| {
                    matches!(parent.kind(), "block_mapping_pair" | "block_sequence_item")
                })
                .map_or(0, |parent| column_of(snapshot, parent));
            Item {
                marker: marker.start_byte()..end,
                next: (!block).then(|| format!("{}- ", " ".repeat(column))),
                outer: " ".repeat(parent),
            }
        }
        _ => {
            let before = &text[..column];
            let sign = snapshot.text(marker.byte_range());
            let sign = sign.trim_end();
            let gap = match &text[column + sign.len()..end - line.start] {
                "" => " ",
                gap => gap,
            };
            let rest = &text[end - line.start..];
            let task = ["[ ]", "[x]", "[X]"].iter().any(|task| {
                rest.strip_prefix(task)
                    .is_some_and(|after| after.is_empty() || after.starts_with(' '))
            });
            let end = match task {
                true => end + 3 + usize::from(rest[3..].starts_with(' ')),
                false => end,
            };
            // `3.` gives `4.`, `9)` gives `10)`.
            let sign = match sign.find(['.', ')']) {
                Some(dot) => match sign[..dot].parse::<u64>() {
                    Ok(number) => format!("{}{}", number + 1, &sign[dot..]),
                    Err(_) => sign.to_owned(),
                },
                None => sign.to_owned(),
            };
            let task = if task { "[ ] " } else { "" };
            Item {
                marker: marker.start_byte()..end,
                next: before
                    .chars()
                    .all(|c| c == ' ' || c == '\t')
                    .then(|| format!("{before}{sign}{gap}{task}")),
                outer: before.to_owned(),
            }
        }
    })
}

/// The whitespace for a new line at `offset` in YAML. Inside `[` and `{` the opener rules apply. In a block scalar
/// the line keeps its indent. After `key:` or a block scalar indicator the new line goes one unit deeper than the
/// key or the item; after `key: value` it goes to the column of the key, and after `- value` to the column of the
/// marker.
pub(crate) fn yaml_indent(
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
    first: Option<char>,
    unit: &'static str,
) -> String {
    if let Some(Inside::Closer(whitespace) | Inside::Line(whitespace, _)) =
        tokens::inside(tree, snapshot, offset, first, unit)
    {
        return whitespace;
    }
    let keep = tokens::line_whitespace(snapshot, offset);
    let line = snapshot.line_range(snapshot.point(offset).line);
    let mut end = offset;
    if let Context::LineComment(_) = tokens::context(Language::Yaml, tree, snapshot, offset)
        && let Some(comment) = ancestor(tree, offset, |node| node.kind() == "comment")
    {
        end = comment.start_byte();
    }
    let code = snapshot.text(line.start..end);
    let end = line.start + code.trim_end().len();
    if end <= line.start + keep.len() {
        return keep;
    }
    let Some(last) = tree.root_node().descendant_for_byte_range(end - 1, end) else {
        return keep;
    };
    let deeper = |owner: Node| format!("{}{unit}", " ".repeat(column_of(snapshot, owner)));
    let starts_here = |node: Node| node.start_byte() >= line.start;
    if last.kind() == ":"
        && let Some(pair) = last
            .parent()
            .filter(|pair| pair.kind() == "block_mapping_pair")
    {
        return deeper(pair);
    }
    let mut node = Some(last);
    while let Some(n) = node {
        match n.kind() {
            "block_scalar" if !starts_here(n) => return keep,
            "block_scalar" => {
                let owner = n.parent().and_then(|block| block.parent());
                return owner.map_or(keep, deeper);
            }
            "block_mapping_pair" | "block_sequence_item" if starts_here(n) => {
                return " ".repeat(column_of(snapshot, n));
            }
            "block_mapping_pair" | "block_sequence_item" => return keep,
            _ => node = n.parent(),
        }
    }
    keep
}

/// The innermost node at the character before `offset` for which `test` holds.
fn ancestor(tree: &Tree, offset: usize, test: impl Fn(Node) -> bool) -> Option<Node<'_>> {
    let mut node = tree
        .root_node()
        .descendant_for_byte_range(offset.checked_sub(1)?, offset);
    while let Some(n) = node {
        if test(n) {
            return Some(n);
        }
        node = n.parent();
    }
    None
}

/// The column of the start of `node`, in bytes: only spaces and markers are before a key or a marker.
fn column_of(snapshot: &Snapshot, node: Node) -> usize {
    node.start_byte()
        - snapshot
            .line_range(snapshot.point(node.start_byte()).line)
            .start
}
