//! Inner trees: the text of some nodes has a grammar of its own, as the text of Markdown paragraphs. The stored tree
//! of a document is the outer one. An inner tree is made when a caller asks for the highlights of its text, and it is
//! kept for the same text, so after a key only the changed paragraph is parsed again. The rules are in
//! `docs/specs/languages.md`, section 1.

use std::{
    collections::{HashMap, hash_map::Entry},
    ops::Range,
    sync::{Mutex, PoisonError},
};

use tree_sitter::{Node, Tree};
use verstack_text::{Document, Snapshot};

use crate::{Highlight, highlight::Rules};

/// A larger node keeps only the colours of the outer tree. A Markdown paragraph of 8 KB takes 1.5 to 5 ms to parse,
/// and it is parsed again after each key in it.
const MAX_NODE: usize = 8 * 1024;

/// One call parses at most this much text that has no tree yet, 3 to 10 ms. The other new nodes keep the colours of
/// the outer tree until a later call.
const BUDGET: usize = 16 * 1024;

/// The trees of at most this much text stay. An inner tree of Markdown takes about 100 times its text.
const CACHE: usize = 256 * 1024;

/// The inner trees of one document, for all its versions.
pub(crate) struct Inner {
    /// The kinds of outer nodes whose text the inner grammar parses.
    kinds: Vec<u16>,
    rules: &'static Rules,
    state: Mutex<State>,
}

struct State {
    parser: tree_sitter::Parser,
    /// By the text of the node.
    trees: HashMap<String, Cached>,
    /// The length of all texts in `trees`.
    bytes: usize,
    /// The number of the call, for the age of a tree.
    calls: u64,
}

struct Cached {
    tree: Tree,
    /// For the predicates of the query.
    text: Snapshot,
    used: u64,
}

impl Inner {
    pub fn new(
        outer: &tree_sitter::Language,
        kinds: &[&str],
        grammar: &tree_sitter::Language,
        rules: &'static Rules,
    ) -> Self {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(grammar)
            .expect("the grammar fits this version of tree-sitter");
        Self {
            kinds: (kinds.iter())
                .map(|kind| outer.id_for_node_kind(kind, true))
                .collect(),
            rules,
            state: Mutex::new(State {
                parser,
                trees: HashMap::new(),
                bytes: 0,
                calls: 0,
            }),
        }
    }

    /// Puts the highlights of the inner trees in `range` over `outer`, the highlights of the outer tree there.
    pub fn highlights(
        &self,
        tree: &Tree,
        snapshot: &Snapshot,
        range: Range<usize>,
        outer: Vec<(Range<usize>, Highlight)>,
    ) -> Vec<(Range<usize>, Highlight)> {
        let nodes = self.nodes(tree, &range);
        if nodes.is_empty() {
            return outer;
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.calls += 1;
        let mut budget = BUDGET;
        let mut inner = Vec::new();
        for node in nodes {
            let start = node.start_byte();
            let len = node.byte_range().len();
            let (text, holes) = text(node, snapshot);
            let Some(cached) = state.tree(text, &mut budget) else {
                continue;
            };
            let part = range.start.saturating_sub(start)..len.min(range.end - start);
            for (found, kind) in self.rules.highlights(&cached.tree, &cached.text, part) {
                // The `>` of a quote on the next lines of a paragraph keeps the colour of the outer tree.
                let mut from = found.start;
                for hole in holes.iter().filter(|hole| hole.start < found.end) {
                    if from < hole.start {
                        inner.push((start + from..start + hole.start, kind));
                    }
                    from = from.max(hole.end);
                }
                if from < found.end {
                    inner.push((start + from..start + found.end, kind));
                }
            }
        }
        state.forget();
        overlay(outer, inner)
    }

    /// For Extend Selection: the named nodes of the inner tree that contain `selection`, and the content of each node
    /// with delimiters, as the text of bold text without its `**`.
    pub fn ranges(
        &self,
        tree: &Tree,
        snapshot: &Snapshot,
        selection: &Range<usize>,
    ) -> Vec<Range<usize>> {
        let around = selection.start.saturating_sub(1)..selection.end + 1;
        let Some(node) = (self.nodes(tree, &around).into_iter())
            .find(|node| node.start_byte() <= selection.start && selection.end <= node.end_byte())
        else {
            return Vec::new();
        };
        let start = node.start_byte();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.calls += 1;
        let Some(cached) = state.tree(text(node, snapshot).0, &mut BUDGET.clone()) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let shift = |range: Range<usize>| start + range.start..start + range.end;
        let mut node = (cached.tree.root_node())
            .descendant_for_byte_range(selection.start - start, selection.end - start);
        while let Some(n) = node {
            if n.is_named() && !n.kind().ends_with("_delimiter") {
                found.push(shift(n.byte_range()));
                found.extend(delimited(n).map(shift));
            }
            node = n.parent();
        }
        state.forget();
        found
    }

    /// The nodes of the inner grammar that meet `range`, without the large ones.
    fn nodes<'t>(&self, tree: &'t Tree, range: &Range<usize>) -> Vec<Node<'t>> {
        let mut found = Vec::new();
        let mut cursor = tree.walk();
        'down: loop {
            let node = cursor.node();
            if self.kinds.contains(&node.kind_id()) {
                if node.byte_range().len() <= MAX_NODE {
                    found.push(node);
                }
            } else if cursor.goto_first_child_for_byte(range.start).is_some() {
                if cursor.node().start_byte() < range.end {
                    continue;
                }
                return found;
            }
            // To the next node. The nodes after one that starts after the range start after it too.
            loop {
                if cursor.goto_next_sibling() {
                    if cursor.node().start_byte() < range.end {
                        continue 'down;
                    }
                    return found;
                }
                if !cursor.goto_parent() {
                    return found;
                }
            }
        }
    }
}

/// The text of `node` without its named children, and their ranges from the start of `node`, sorted. In Markdown the
/// children are the `>` of a quote and the indent of a list item at the start of the lines after the first. Spaces
/// take their places, so the offsets stay.
fn text(node: Node, snapshot: &Snapshot) -> (String, Vec<Range<usize>>) {
    let start = node.start_byte();
    let mut text = snapshot.text(node.byte_range()).into_owned().into_bytes();
    let mut cursor = node.walk();
    let holes: Vec<_> = (node.named_children(&mut cursor))
        .map(|child| child.start_byte() - start..child.end_byte() - start)
        .collect();
    for hole in &holes {
        text[hole.clone()].fill(b' ');
    }
    let text =
        String::from_utf8(text).expect("a node starts and ends at the boundaries of characters");
    (text, holes)
}

impl State {
    /// The tree of `text`. A new text is parsed now if it is not longer than `budget`, which it then takes.
    fn tree(&mut self, text: String, budget: &mut usize) -> Option<&Cached> {
        let len = text.len();
        let cached = match self.trees.entry(text) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(_) if len > *budget => return None,
            Entry::Vacant(entry) => {
                *budget -= len;
                self.bytes += len;
                let tree = (self.parser.parse(entry.key(), None))
                    .expect("the parser has a language and no limits");
                let text = Document::new(entry.key()).snapshot();
                entry.insert(Cached {
                    tree,
                    text,
                    used: 0,
                })
            }
        };
        cached.used = self.calls;
        Some(cached)
    }

    fn forget(&mut self) {
        if self.bytes > CACHE {
            forget(&mut self.trees, &mut self.bytes, self.calls);
        }
    }
}

/// The content of a node between the delimiters at its ends, as `` ` `` of code or `**` of bold text.
fn delimited(node: Node) -> Option<Range<usize>> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let is_delimiter = |child: &&Node| child.kind().ends_with("_delimiter");
    // The delimiters of one end touch each other.
    let mut open = None;
    for child in children.iter().take_while(is_delimiter) {
        if open.is_some_and(|end| end != child.start_byte()) {
            break;
        }
        open = Some(child.end_byte());
    }
    let mut close = None;
    for child in children.iter().rev().take_while(is_delimiter) {
        if close.is_some_and(|start| start != child.end_byte()) {
            break;
        }
        close = Some(child.start_byte());
    }
    let (open, close) = (open?, close?);
    (open < close).then_some(open..close)
}

/// Removes the trees that were not used for the longest time, until half of [`CACHE`] is left. The trees of the
/// current call stay.
fn forget(trees: &mut HashMap<String, Cached>, bytes: &mut usize, calls: u64) {
    let mut ages: Vec<(u64, usize)> = (trees.iter())
        .map(|(text, cached)| (cached.used, text.len()))
        .collect();
    ages.sort_unstable();
    let mut left = *bytes;
    let mut oldest = 0;
    for (used, len) in ages {
        if left <= CACHE / 2 || used == calls {
            break;
        }
        left -= len;
        oldest = used;
    }
    trees.retain(|text, cached| {
        let keep = cached.used > oldest;
        if !keep {
            *bytes -= text.len();
        }
        keep
    });
}

/// Both lists are sorted and their ranges do not overlap. Where a range of `inner` is, its kind wins.
fn overlay(
    outer: Vec<(Range<usize>, Highlight)>,
    inner: Vec<(Range<usize>, Highlight)>,
) -> Vec<(Range<usize>, Highlight)> {
    let mut all = Vec::with_capacity(outer.len() + inner.len());
    let mut inner = inner.into_iter().peekable();
    let mut covered = 0;
    for (range, kind) in outer {
        let mut start = range.start.max(covered);
        while let Some((next, _)) = inner.peek()
            && next.start < range.end
            && let Some((next, inner_kind)) = inner.next()
        {
            if start < next.start {
                all.push((start..next.start, kind));
            }
            start = start.max(next.end);
            covered = next.end;
            all.push((next, inner_kind));
        }
        if start < range.end {
            all.push((start..range.end, kind));
        }
    }
    all.extend(inner);
    all
}

#[cfg(test)]
mod tests {
    use verstack_text::{Document, Edit, StepId};

    use crate::{Highlight, Language, Parser, Syntax};

    fn pieces(syntax: &Syntax) -> Vec<(String, Highlight)> {
        let snapshot = &syntax.0.snapshot;
        (syntax.highlights(0..snapshot.len()).into_iter())
            .map(|(range, kind)| (snapshot.text(range).into_owned(), kind))
            .collect()
    }

    /// Guards against an outer kind over the inner one, against the colour of the text on the `>` of a quote, and
    /// against the tree of the old text of a paragraph after an edit.
    #[test]
    fn markdown_text_has_the_kinds_of_its_inner_tree() {
        use Highlight::*;
        let mut document = Document::new("# Title `code`\n\n> **bold\n> text**\n\n- *one*\n");
        let mut parser = Parser::new(Language::Markdown);
        let syntax = parser.parse(&document.snapshot(), &[]).unwrap();
        let expected = [
            ("# Title ", Heading),
            ("`", Marker),
            ("code", Code),
            ("`", Marker),
            ("\n", Heading),
            ("> ", Quote),
            ("**bold\n", Strong),
            ("> ", Quote),
            ("text**", Strong),
            ("\n", Quote),
            ("- ", Marker),
            ("*one*", Emphasis),
        ];
        let expected: Vec<_> = (expected.into_iter())
            .map(|(text, kind)| (text.to_owned(), kind))
            .collect();
        assert_eq!(pieces(&syntax), expected);
        // The other paragraphs move, and the list item gets code.
        let edits = vec![
            Edit {
                range: 2..2,
                text: "A ".into(),
            },
            Edit {
                range: 39..40,
                text: "`n`".into(),
            },
        ];
        let patch = document.apply(edits, StepId::new(), None);
        let edited = parser.parse(&document.snapshot(), &[patch]).unwrap();
        let fresh = Parser::new(Language::Markdown)
            .parse(&document.snapshot(), &[])
            .unwrap();
        assert_eq!(pieces(&edited), pieces(&fresh));
    }
}
