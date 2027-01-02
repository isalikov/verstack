//! Highlighting: a tree-sitter query gives the kinds of nodes, and the innermost kind wins.

use std::{
    cell::Cell, cmp::Reverse, collections::VecDeque, ops::ControlFlow, ops::Range, sync::LazyLock,
};

use tree_sitter::{
    Node, Query, QueryCursor, QueryCursorOptions, QueryCursorState, StreamingIterator, Tree,
};
use verstack_text::Snapshot;

use crate::{Highlight, Language, languages};

/// After an error, tree-sitter can nest the rest of the file 10,000 levels deep, and a query walks down from its start
/// node to the range. So a query starts at most this many levels above the first node in which two children meet the
/// range. A pattern captures nodes near the node where it starts, and a node above has only one child in the range,
/// so the colours are the same as from the root.
const ANCESTORS: usize = 32;

/// In each node on the way down, a pattern can wait for a later child, so one query down a deep chain of nodes costs
/// the square of its depth. Thus a query starts patterns at most this many levels below its start node, and each
/// node one level deeper that meets the range starts a new query. Together they find the same matches.
const DEPTH: u32 = 32;

/// The most work of one query, in calls of its progress callback: tree-sitter calls it after each 1,000 units, a unit
/// for each step and for each state that waits. A screen takes at most 64 calls in the files of this repository and in
/// a file of 10,000 lines with an error at the top. If a tree makes a query slower in spite of the split, the range
/// keeps the colours found until then, and the frame is late by milliseconds, not by seconds.
const WORK: u32 = 1_000;

/// The most children of an error node that a query or a walk back goes through: a query through 256 brackets costs
/// about 0.05 ms. See [`is_wide`].
const WIDE: u32 = 256;

pub(crate) struct Rules {
    query: Query,
    /// The kind of each capture of the query, by its index.
    kinds: Vec<Highlight>,
    /// The names and brackets in an attribute keep their own kinds. Else they are a part of the attribute, as in
    /// Rust `#[derive(Debug)]`.
    pub attribute_parts: bool,
}

static RUST: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Rust.grammar(), include_str!("rust.scm")));

pub(crate) fn rules(language: Language) -> &'static Rules {
    match language {
        Language::Rust => &RUST,
        Language::Json | Language::JsonWithComments => &languages::JSON,
        Language::Toml => &languages::TOML,
        Language::Yaml => &languages::YAML,
        Language::Markdown => &languages::MARKDOWN,
        Language::JavaScript => &languages::JAVASCRIPT,
        Language::TypeScript => &languages::TYPESCRIPT,
        Language::Tsx => &languages::TSX,
        Language::Css => &languages::CSS,
        Language::Scss => &languages::SCSS,
        Language::Go => &languages::GO,
        Language::Protobuf => &languages::PROTOBUF,
        Language::Html => &languages::HTML,
        Language::Xml => &languages::XML,
    }
}

impl Rules {
    pub(crate) fn new(grammar: &tree_sitter::Language, source: &str) -> Self {
        let query = Query::new(grammar, source).expect("the query fits the grammar");
        let kinds = query
            .capture_names()
            .iter()
            .map(|name| kind(name))
            .collect();
        Self {
            query,
            kinds,
            attribute_parts: false,
        }
    }

    pub fn highlights(
        &self,
        tree: &Tree,
        snapshot: &Snapshot,
        range: Range<usize>,
    ) -> Vec<(Range<usize>, Highlight)> {
        self.highlights_and_work(tree, snapshot, range).0
    }

    /// Also the work of all queries, in calls of the progress callback.
    pub(crate) fn highlights_and_work(
        &self,
        tree: &Tree,
        snapshot: &Snapshot,
        range: Range<usize>,
    ) -> (Vec<(Range<usize>, Highlight)>, u32) {
        let mut cursor = QueryCursor::new();
        cursor.set_max_start_depth(Some(DEPTH));
        // The predicates of the query read the text of short names only.
        let text = |node: Node| snapshot.chunks(node.byte_range()).map(str::as_bytes);
        let work = Cell::new(0);
        let mut progress = |_: &QueryCursorState| {
            work.set(work.get() + 1);
            if work.get() > WORK {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let mut starts = vec![tree.root_node()];
        let mut wide = Vec::new();
        let mut captures = Vec::new();
        let mut spent = 0;
        'starts: while let Some(start) = starts.pop() {
            let start = skip(start, &range);
            wide.clear();
            below(start, &range, &mut starts, &mut wide);
            // The parts of `range` in `start` and outside the wide nodes. The queries from the children of a wide node
            // find the rest, so a node above it has its colour only in these parts.
            let end = range.end.min(start.end_byte());
            let mut at = range.start.max(start.start_byte());
            for next in wide.iter().chain([&(end..end)]) {
                let part = at..next.start.min(end);
                at = at.max(next.end);
                if part.is_empty() {
                    continue;
                }
                cursor.set_byte_range(part);
                work.set(0);
                let options = QueryCursorOptions::new().progress_callback(&mut progress);
                let mut matches = cursor.matches_with_options(&self.query, start, text, options);
                while let Some(found) = matches.next() {
                    for capture in found.captures() {
                        let node = capture.node.byte_range();
                        if node.start < range.end && range.start < node.end {
                            captures.push(Capture {
                                range: node,
                                pattern: found.pattern_index,
                                kind: self.kinds[capture.index as usize],
                            });
                        }
                    }
                }
                spent += work.get();
                if work.get() > WORK {
                    break 'starts;
                }
            }
        }
        (flatten(captures, range, self.attribute_parts), spent)
    }
}

/// The node [`ANCESTORS`] levels above the first node under `node` that is wide or in which two children meet `range`,
/// or `node` if that is nearer. With a cursor, because [`Node::parent`] walks down from the root.
fn skip<'t>(node: Node<'t>, range: &Range<usize>) -> Node<'t> {
    let mut cursor = node.walk();
    let mut path = VecDeque::with_capacity(ANCESTORS + 1);
    path.push_back(node);
    // [`below`] walks the children of a wide node, and each walk costs the children before the range.
    while !is_wide(cursor.node())
        && cursor
            .goto_first_child_for_byte(range.start.saturating_sub(1))
            .is_some()
    {
        let child = cursor.node();
        // The children before it end before the range, and the ones after it start after the range.
        if child.end_byte() < range.end || range.end <= child.start_byte() {
            break;
        }
        if path.len() > ANCESTORS {
            path.pop_front();
        }
        path.push_back(child);
    }
    path[0]
}

/// The nodes where the next queries start: those `DEPTH + 1` levels below `node` that meet `range`, and the children
/// of each wide node that meet it. Also some that only touch it: a query from such a node finds nothing. Puts the range
/// of each wide node in `wide`, in order.
fn below<'t>(
    node: Node<'t>,
    range: &Range<usize>,
    found: &mut Vec<Node<'t>>,
    wide: &mut Vec<Range<usize>>,
) {
    let mut cursor = node.walk();
    let mut depth = 0;
    // The cursor is on the children of a wide node.
    let mut spread = false;
    // A long list of children is a balanced tree of hidden nodes, and this skips the children before the range in it.
    let first = range.start.saturating_sub(1);
    'walk: loop {
        let node = cursor.node();
        // The children are in order, so a child after the range ends its level.
        if node.start_byte() <= range.end {
            if depth > DEPTH || spread {
                found.push(node);
            } else if cursor.goto_first_child_for_byte(first).is_some() {
                depth += 1;
                spread = is_wide(node);
                if spread {
                    wide.push(node.byte_range());
                }
                continue;
            }
            if cursor.goto_next_sibling() {
                continue;
            }
        }
        loop {
            if !cursor.goto_parent() {
                return;
            }
            depth -= 1;
            spread = false;
            if cursor.goto_next_sibling() {
                continue 'walk;
            }
        }
    }
}

/// An error node with so many children that a walk through them is slow. tree-sitter puts a run of unclosed brackets
/// in one error node, a bracket for each child, and these children are not a balanced tree of hidden nodes. So a walk
/// to the child at an offset goes through all children before it, and so does a step back to a child on another line.
/// A query visits each child of a node that it enters, also outside its range, and for each child it reads the later
/// children up to one with a name. Thus a query through an error node of N brackets costs the square of N: 75 ms for
/// 10,000 and 7.5 s for 100,000 in release. The progress callback comes after 500 children, which is 75 ms for
/// 100,000, so a limit of time cannot stop it. Queries from the children of a wide node cost only the children in the
/// range.
pub(crate) fn is_wide(node: Node) -> bool {
    node.is_error() && node.child_count() > WIDE
}

struct Capture {
    range: Range<usize>,
    pattern: usize,
    kind: Highlight,
}

/// Makes ranges that do not overlap. Captures are nodes, so they nest. The inner one wins, and of two with the same
/// range, the earlier pattern wins. In an attribute, only literals and comments keep their own kind, because the
/// names and brackets in it are a part of the attribute, except with `attribute_parts`. A lifetime is one piece, also
/// if `'static` has a keyword. A comment is one piece too: `/` in `///` and `!` in `//!` are tokens of the grammar, and
/// they are not operators.
fn flatten(
    mut captures: Vec<Capture>,
    clip: Range<usize>,
    attribute_parts: bool,
) -> Vec<(Range<usize>, Highlight)> {
    captures.sort_by_key(|c| (c.range.start, Reverse(c.range.end), c.pattern));
    let mut spans = Spans {
        clip,
        list: Vec::new(),
    };
    // The captures that contain the current position, the innermost last: where each ends and its kind.
    let mut open: Vec<(usize, Highlight)> = Vec::new();
    let mut position = 0;
    let mut previous = None;
    for capture in &captures {
        if previous == Some(&capture.range) {
            continue;
        }
        previous = Some(&capture.range);
        let start = capture.range.start;
        spans.close(&mut open, &mut position, start);
        let inside = |kind| open.iter().any(|&(_, k)| k == kind);
        let literal = matches!(
            capture.kind,
            Highlight::String
                | Highlight::Escape
                | Highlight::Number
                | Highlight::Comment
                | Highlight::DocComment
        );
        let piece = inside(Highlight::Lifetime)
            || inside(Highlight::Comment)
            || inside(Highlight::DocComment);
        if piece || inside(Highlight::Attribute) && !literal && !attribute_parts {
            continue;
        }
        let mut end = capture.range.end;
        if let Some(&(outer_end, outer)) = open.last() {
            spans.push(position..start, outer);
            end = end.min(outer_end);
        }
        position = position.max(start);
        open.push((end, capture.kind));
    }
    spans.close(&mut open, &mut position, usize::MAX);
    spans.list
}

struct Spans {
    clip: Range<usize>,
    list: Vec<(Range<usize>, Highlight)>,
}

impl Spans {
    /// Ends the open captures that end at `until` or before it.
    fn close(&mut self, open: &mut Vec<(usize, Highlight)>, position: &mut usize, until: usize) {
        while let Some(&(end, kind)) = open.last()
            && end <= until
        {
            self.push(*position..end, kind);
            *position = (*position).max(end);
            open.pop();
        }
    }

    fn push(&mut self, range: Range<usize>, kind: Highlight) {
        let range = range.start.max(self.clip.start)..range.end.min(self.clip.end);
        if range.is_empty() {
            return;
        }
        match self.list.last_mut() {
            Some((last, last_kind)) if last.end == range.start && *last_kind == kind => {
                last.end = range.end;
            }
            _ => self.list.push((range, kind)),
        }
    }
}

fn kind(capture: &str) -> Highlight {
    match capture {
        "keyword" => Highlight::Keyword,
        "string" => Highlight::String,
        "escape" => Highlight::Escape,
        "number" => Highlight::Number,
        "boolean" => Highlight::Boolean,
        "comment" => Highlight::Comment,
        "doc_comment" => Highlight::DocComment,
        "function_declaration" => Highlight::FunctionDeclaration,
        "function_call" => Highlight::FunctionCall,
        "macro" => Highlight::Macro,
        "type" => Highlight::Type,
        "type_parameter" => Highlight::TypeParameter,
        "module" => Highlight::Module,
        "constant" => Highlight::Constant,
        "variant" => Highlight::Variant,
        "field" => Highlight::Field,
        "parameter" => Highlight::Parameter,
        "variable" => Highlight::Variable,
        "receiver" => Highlight::Receiver,
        "lifetime" => Highlight::Lifetime,
        "attribute" => Highlight::Attribute,
        "operator" => Highlight::Operator,
        "punctuation" => Highlight::Punctuation,
        "heading" => Highlight::Heading,
        "emphasis" => Highlight::Emphasis,
        "strong" => Highlight::Strong,
        "link_text" => Highlight::LinkText,
        "link_url" => Highlight::LinkUrl,
        "code" => Highlight::Code,
        "marker" => Highlight::Marker,
        "quote" => Highlight::Quote,
        _ => panic!("the query has an unknown capture @{capture}"),
    }
}
