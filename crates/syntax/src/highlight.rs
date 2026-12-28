//! Highlighting: a tree-sitter query gives the kinds of nodes, and the innermost kind wins.

use std::{cmp::Reverse, ops::Range, sync::LazyLock};

use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};
use verstack_text::Snapshot;

use crate::{Highlight, Language, languages};

pub(crate) struct Rules {
    query: Query,
    /// The kind of each capture of the query, by its index.
    kinds: Vec<Highlight>,
}

static RUST: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(Language::Rust, include_str!("rust.scm")));

pub(crate) fn rules(language: Language) -> &'static Rules {
    match language {
        Language::Rust => &RUST,
        Language::Json | Language::JsonWithComments => &languages::JSON,
        Language::Toml => &languages::TOML,
        Language::Yaml => &languages::YAML,
    }
}

impl Rules {
    pub(crate) fn new(language: Language, source: &str) -> Self {
        let query = Query::new(&language.grammar(), source).expect("the query fits the grammar");
        let kinds = query
            .capture_names()
            .iter()
            .map(|name| kind(name))
            .collect();
        Self { query, kinds }
    }

    pub fn highlights(
        &self,
        tree: &Tree,
        snapshot: &Snapshot,
        range: Range<usize>,
    ) -> Vec<(Range<usize>, Highlight)> {
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(range.clone());
        // The predicates of the query read the text of short names only.
        let text = |node: Node| snapshot.chunks(node.byte_range()).map(str::as_bytes);
        let mut matches = cursor.matches(&self.query, tree.root_node(), text);
        let mut captures = Vec::new();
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
        flatten(captures, range)
    }
}

struct Capture {
    range: Range<usize>,
    pattern: usize,
    kind: Highlight,
}

/// Makes ranges that do not overlap. Captures are nodes, so they nest. The inner one wins, and of two with the same
/// range, the earlier pattern wins. In an attribute, only literals and comments keep their own kind, because the
/// names and brackets in it are a part of the attribute. A lifetime is one piece, also if `'static` has a keyword.
/// A comment is one piece too: `/` in `///` and `!` in `//!` are tokens of the grammar, and they are not operators.
fn flatten(mut captures: Vec<Capture>, clip: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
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
        if piece || inside(Highlight::Attribute) && !literal {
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
        _ => panic!("the query has an unknown capture @{capture}"),
    }
}
