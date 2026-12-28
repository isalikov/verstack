//! Paired brackets and quotes: section 4 of `docs/specs/editing.md`, with the indent of a typed closer of section 5
//! and the matching bracket of section 6. No window: the functions read a snapshot.

use std::ops::Range;

use verstack_syntax::{Context, Tokens};
use verstack_text::{Edit, Selection, Selections, Side, Snapshot};

use crate::{
    commands::{Code, EditKind, Shifts, Transaction, oriented, range},
    motion::{is_blank, leading_end, primary_index, trailing_start},
};

/// The pairs that a view inserted, as the offsets of the opener and the closer in the current text. A closer typed
/// right before a remembered closer moves over it. Also the runs of text that a view inserted after a caret, as the
/// name and `>` after `</`: a typed character that is the next one of the run moves over it.
#[derive(Default)]
pub(crate) struct Remembered {
    pairs: Vec<(usize, usize)>,
    runs: Vec<Range<usize>>,
}

impl Remembered {
    /// Moves the pairs and the runs through the edits of one transaction of the view. A pair goes if an edit removes
    /// either character, and a run goes if an edit changes text in it or at its ends. The edits are sorted.
    pub fn edit(&mut self, edits: &[Edit]) {
        let shifts = Shifts::new(edits);
        let removes = |offset: usize| {
            let i = edits.partition_point(|edit| edit.range.end <= offset);
            edits.get(i).is_some_and(|edit| edit.range.start <= offset)
        };
        self.pairs.retain_mut(|(opener, closer)| {
            if removes(*opener) || removes(*closer) {
                return false;
            }
            *opener = shifts.offset(*opener, Side::After);
            *closer = shifts.offset(*closer, Side::After);
            true
        });
        self.runs.retain_mut(|run| {
            let touches = edits.iter().any(|edit| {
                !(edit.range.is_empty() && edit.text.is_empty())
                    && edit.range.start <= run.end
                    && run.start <= edit.range.end
            });
            *run = shifts.offset(run.start, Side::After)..shifts.offset(run.end, Side::After);
            !touches
        });
    }

    pub fn add(&mut self, pairs: Vec<(usize, usize)>) {
        self.pairs.extend(pairs);
    }

    pub fn add_runs(&mut self, runs: Vec<Range<usize>>) {
        self.runs.extend(runs);
    }

    /// Forgets the pairs that have no caret between the opener and the closer, and the runs that have no caret in
    /// them. A run starts at its caret: the text before the caret is typed over.
    pub fn keep_around(&mut self, selections: &Selections) {
        let carets = || selections.all().iter().map(|selection| selection.caret);
        self.pairs
            .retain(|&(opener, closer)| carets().any(|caret| opener < caret && caret <= closer));
        self.runs.retain_mut(|run| {
            let Some(caret) = carets().find(|caret| run.contains(caret)) else {
                return false;
            };
            run.start = caret;
            true
        });
    }

    pub fn clear(&mut self) {
        self.pairs.clear();
        self.runs.clear();
    }

    fn has_closer(&self, offset: usize) -> bool {
        self.pairs.iter().any(|&(_, closer)| closer == offset)
    }

    /// Whether a run of inserted text starts at `offset`.
    pub fn has_run(&self, offset: usize) -> bool {
        self.runs.iter().any(|run| run.start == offset)
    }
}

/// What typing one character does.
pub(crate) struct Typed {
    pub transaction: Transaction,
    pub kind: EditKind,
    /// The new pairs, in the new text.
    pub pairs: Vec<(usize, usize)>,
    /// The new runs of inserted text after a caret, in the new text.
    pub runs: Vec<Range<usize>>,
}

/// Types `c`, a bracket, a quote or a character that surrounds, at each caret of a file with a language: a pair, a
/// type over, a surround or a closer at the indent of its opener. `None` for other characters. `composed` is the marked text of the primary
/// caret when a composition ends with `c`: it goes, and `c` acts as typed there, but a quote never pairs.
pub(crate) fn type_char(
    snapshot: &Snapshot,
    code: Code,
    remembered: &Remembered,
    selections: &Selections,
    c: char,
    composed: Option<Range<usize>>,
) -> Option<Typed> {
    let tokens = code.tokens?;
    let closer = closer_of(tokens, c);
    let is_closer = tokens.brackets.iter().any(|&(_, close)| close == c);
    let surround = closer.or(tokens.surround.contains(&c).then_some(c));
    if surround.is_none() && !is_closer {
        return None;
    }
    let primary = primary_index(selections);
    let mut edits = Edits::default();
    let mut list = Vec::new();
    let mut pairs = Vec::new();
    let mut kind = EditKind::Typing;
    for (index, selection) in selections.all().iter().enumerate() {
        let typed = if index == primary {
            composed.clone()
        } else {
            None
        };
        let next = selections
            .all()
            .get(index + 1)
            .map(|next| range(next).start);
        let at_caret = typed.is_some() || selection.tail == selection.caret;
        let range = typed.unwrap_or_else(|| range(selection));
        if !at_caret {
            let selected = match surround {
                Some(closer) => {
                    let start = edits.push(range.start..range.start, c.to_string());
                    edits.push(range.end..range.end, closer.to_string());
                    kind = EditKind::Alone;
                    start + 1..start + 1 + range.len()
                }
                None => {
                    let caret = edits.push(range, c.to_string()) + c.len_utf8();
                    caret..caret
                }
            };
            list.push(oriented(selection, selected.start, selected.end));
            continue;
        }
        let caret = if remembered.has_closer(range.end)
            && snapshot.chunk_at(range.end).starts_with(c)
        {
            edits.push(range, String::new()) + 1
        } else if let Some((blank, closer)) =
            closer_below(snapshot, remembered, c, &range).filter(|(blank, _)| {
                is_closer && edits.end() <= blank.start && next.is_none_or(|next| next >= blank.end)
            })
        {
            kind = EditKind::Alone;
            edits.push(blank.clone(), String::new()) + closer - blank.end + c.len_utf8()
        } else if let Some(closer) = closer
            .filter(|_| pairs_at(snapshot, code, tokens, c, range.clone(), composed.is_some()))
        {
            let start = edits.push(range, format!("{c}{closer}"));
            pairs.push((start, start + 1));
            start + 1
        } else if let Some((line, whitespace)) = closer_indent(snapshot, code, c, &range)
            && edits.end() <= line.start
        {
            edits.push(line.start..range.end, format!("{whitespace}{c}")) + whitespace.len() + 1
        } else {
            edits.push(range, c.to_string()) + c.len_utf8()
        };
        list.push(Selection {
            tail: caret,
            caret,
            goal: None,
        });
    }
    Some(Typed {
        transaction: Transaction {
            edits: edits.list,
            after: Selections::new(list, primary),
        },
        kind,
        pairs,
        runs: Vec::new(),
    })
}

/// Edits in the order of their places, each after the one before.
#[derive(Default)]
pub(crate) struct Edits {
    pub list: Vec<Edit>,
    /// The change of length by the edits so far.
    shift: isize,
}

impl Edits {
    /// Adds an edit and gives the start of its new text.
    pub fn push(&mut self, range: Range<usize>, text: String) -> usize {
        let start = range.start.wrapping_add_signed(self.shift);
        self.shift += text.len() as isize - range.len() as isize;
        self.list.push(Edit { range, text });
        start
    }

    /// The end of the last edit in the old text.
    fn end(&self) -> usize {
        self.list.last().map_or(0, |edit| edit.range.end)
    }
}

/// The closer of an opener or a quote.
fn closer_of(tokens: &Tokens, c: char) -> Option<char> {
    if tokens.quotes.contains(&c) {
        return Some(c);
    }
    tokens
        .brackets
        .iter()
        .find(|&&(open, _)| open == c)
        .map(|&(_, close)| close)
}

/// Whether typing the opener or quote `c` in place of `range` inserts its closer too.
fn pairs_at(
    snapshot: &Snapshot,
    code: Code,
    tokens: &Tokens,
    c: char,
    range: Range<usize>,
    composed: bool,
) -> bool {
    let next = snapshot.chunk_at(range.end).chars().next();
    // `${` in a template string starts code, so `{` pairs also before the closing backtick or a `/`.
    if c == '{'
        && let Some(syntax) = code.syntax
        && range.start > 0
        && snapshot.clip(range.start - 1) == range.start - 1
        && snapshot.chunk_at(range.start - 1).starts_with('$')
        && syntax.in_template(range.start)
    {
        return next.is_none_or(|next| !(next.is_alphanumeric() || matches!(next, '_' | '$')));
    }
    let free =
        next.is_none_or(|next| next.is_whitespace() || matches!(next, ')' | ']' | '}' | ',' | ';'));
    if !free {
        return false;
    }
    if !tokens.quotes.contains(&c) {
        return true;
    }
    let Some(syntax) = code.syntax.filter(|_| !composed) else {
        return false;
    };
    // In the text between JSX tags a quote is only text, as in `Don't`.
    if syntax.context(range.start) != Context::Code || syntax.in_jsx_children(range.start) {
        return false;
    }
    let caret = range.start;
    let line_start = snapshot.line_range(snapshot.point(caret).line).start;
    if c == '"' || !tokens.lifetimes {
        // A word right before the quote must be a string prefix, as in `br"`.
        let from = snapshot.clip(caret.saturating_sub(8).max(line_start));
        let before = snapshot.text(from..caret);
        let word = before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
        let word = &before[word.len()..];
        word.is_empty()
            || (word.len() < before.len() || from == line_start)
                && tokens.string_prefixes.contains(&word)
    } else {
        // After these characters a `'` starts a character literal, not a lifetime or a label.
        let code_end = trailing_start(snapshot, &(line_start..caret));
        code_end > line_start
            && snapshot
                .text(snapshot.previous_caret(code_end)..code_end)
                .ends_with(['(', '[', '{', '=', '|'])
    }
}

/// For `c` typed on a blank line right above the remembered closer `c`, as after `{` ⏎: the blank line with its line
/// break, which goes, and the closer, which the caret moves over. Thus a person who types the closer does not get two.
fn closer_below(
    snapshot: &Snapshot,
    remembered: &Remembered,
    c: char,
    range: &Range<usize>,
) -> Option<(Range<usize>, usize)> {
    let line = snapshot.point(range.start).line;
    let blank = snapshot.line_range(line);
    let below = snapshot.line_range(
        line.checked_add(1)
            .filter(|&below| below < snapshot.line_count())?,
    );
    let is_white = |range: Range<usize>| snapshot.text(range).trim().is_empty();
    if !is_white(blank.start..range.start) || !is_white(range.end..blank.end) {
        return None;
    }
    let closer = leading_end(snapshot, &below, is_blank);
    (remembered.has_closer(closer) && snapshot.chunk_at(closer).starts_with(c))
        .then_some((blank.start..below.start, closer))
}

/// For a closer typed with only whitespace before it on its line: the line and the whitespace of the line of the
/// opener that it closes.
fn closer_indent(
    snapshot: &Snapshot,
    code: Code,
    c: char,
    range: &Range<usize>,
) -> Option<(Range<usize>, String)> {
    let syntax = code.syntax?;
    let tokens = code.tokens?;
    let line = snapshot.line_range(snapshot.point(range.start).line);
    if leading_end(snapshot, &(line.start..range.start), is_blank) != range.start {
        return None;
    }
    let opener = syntax.opener(range.start)?;
    let open = snapshot.chunk_at(opener).chars().next()?;
    if !tokens.brackets.contains(&(open, c)) {
        return None;
    }
    let opener_line = snapshot.line_range(snapshot.point(opener).line);
    let end = leading_end(snapshot, &opener_line, is_blank);
    Some((line, snapshot.text(opener_line.start..end).into_owned()))
}

/// Whether the caret is between an opener or a quote and its closer.
pub(crate) fn is_empty_pair(snapshot: &Snapshot, tokens: &Tokens, caret: usize) -> bool {
    if caret == 0 || caret >= snapshot.len() || snapshot.clip(caret - 1) != caret - 1 {
        return false;
    }
    let mut chars = snapshot.chunk_at(caret - 1).chars();
    let (Some(open), Some(close)) = (chars.next(), snapshot.chunk_at(caret).chars().next()) else {
        return false;
    };
    closer_of(tokens, open) == Some(close)
}

/// The bracket at the caret and its match, for the highlight: a closer right before the caret, else an opener
/// right after it. Only bracket tokens of a current tree count.
pub(crate) fn matching(snapshot: &Snapshot, code: Code, caret: usize) -> Option<[usize; 2]> {
    let (syntax, tokens) = (code.syntax?, code.tokens?);
    let closer = caret
        .checked_sub(1)
        .filter(|&before| snapshot.clip(before) == before)
        .filter(|&before| {
            let c = snapshot.chunk_at(before).chars().next();
            tokens.brackets.iter().any(|&(_, close)| Some(close) == c)
        });
    let opener = Some(caret).filter(|&at| {
        let c = snapshot.chunk_at(at).chars().next();
        tokens.brackets.iter().any(|&(open, _)| Some(open) == c)
    });
    [closer, opener]
        .into_iter()
        .flatten()
        .find_map(|bracket| Some([bracket, syntax.matching(bracket)?]))
}
