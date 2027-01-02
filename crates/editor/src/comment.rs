//! Comment with Line Comment: section 2 of `docs/specs/editing.md`, for CSS and JSX section 5 of
//! `docs/specs/languages-2.md`, and for HTML and XML section 5 of `docs/specs/languages-3.md`. No window: the
//! function reads a snapshot.

use verstack_syntax::{Syntax, Tokens};
use verstack_text::{Edit, Selection, Selections, Side, Snapshot};

use crate::{
    columns::{Columns, offset_in},
    commands::{Code, Shifts, Transaction, for_each_line, oriented, range, touched_lines},
    indent,
    motion::{is_blank, primary_index},
};

/// What a touched line is for the decision.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blank,
    /// It starts with a comment marker that is not a doc comment, and with a block marker it also ends with the end
    /// marker. On uncomment `remove` bytes go at the start, the marker and one space, and `remove_end` bytes at the
    /// end of the text, one space and the end marker.
    Commented {
        remove: usize,
        remove_end: usize,
    },
    Code,
}

/// The markers that comment one line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Markers {
    Line(&'static str),
    /// The start and the end of a block comment around the text of the line: CSS, HTML and XML have no line
    /// comment, and JSX children have none.
    Block(&'static str, &'static str),
}

impl Markers {
    /// The markers of a language: its line comment, else its block comment.
    fn of(tokens: &Tokens) -> Option<Self> {
        match (tokens.line_comment, tokens.block_comment) {
            (Some(marker), _) => Some(Markers::Line(marker)),
            (None, Some((open, close))) => Some(Markers::Block(open, close)),
            (None, None) => None,
        }
    }

    /// The markers of a line whose text starts at `offset`, if they differ from those of the language: JSX children
    /// take `{/* */}`, and the text of `<script>` and `<style>` the markers of JavaScript and CSS.
    fn at(tokens: &Tokens, syntax: &Syntax, offset: usize) -> Option<Self> {
        if let Some((open, close)) = tokens.jsx_comment
            && syntax.in_jsx_children(offset)
        {
            return Some(Markers::Block(open, close));
        }
        Markers::of(syntax.inner_language(offset)?.tokens())
    }

    /// The texts that go before and after the text of the line.
    fn texts(self) -> (String, String) {
        match self {
            Markers::Line(marker) => (format!("{marker} "), String::new()),
            Markers::Block(open, close) => (format!("{open} "), format!(" {close}")),
        }
    }
}

struct Line {
    number: usize,
    start: usize,
    /// The bytes of the whitespace at its start.
    indent: usize,
    /// The bytes up to the whitespace at its end.
    text_end: usize,
    len: usize,
    kind: Kind,
    markers: Markers,
}

/// ⌘/: comments the touched lines of all carets, or uncomments them if all that are not blank are commented. `None`
/// in a file without a language or without line comments.
pub(crate) fn toggle(
    snapshot: &Snapshot,
    columns: &Columns,
    code: Code,
    selections: &Selections,
) -> Option<Transaction> {
    let tokens = code.tokens?;
    let markers = Markers::of(tokens)?;
    let numbers = touched_lines(snapshot, selections);
    let mut lines = Vec::with_capacity(numbers.len());
    // The common whitespace of the lines that are not blank, for each block of lines that follow one another.
    let mut blocks: Vec<(usize, Option<String>)> = Vec::new();
    let mut numbers_iter = numbers.iter();
    for_each_line(snapshot, &numbers, |start, text| {
        let number = *numbers_iter.next().expect("one call for each line");
        let indent = text.len() - text.trim_start_matches(is_blank).len();
        let markers = (code.syntax)
            .and_then(|syntax| Markers::at(tokens, syntax, start + indent))
            .unwrap_or(markers);
        let kind = kind(&text[indent..], markers, tokens);
        if lines
            .last()
            .is_none_or(|last: &Line| last.number + 1 != number)
        {
            blocks.push((lines.len(), None));
        }
        if kind != Kind::Blank {
            let (_, common) = blocks.last_mut().expect("pushed above");
            let whitespace = &text[..indent];
            *common = Some(match common.take() {
                None => whitespace.to_owned(),
                Some(common) => common_prefix(&common, whitespace).to_owned(),
            });
        }
        lines.push(Line {
            number,
            start,
            indent,
            text_end: text.trim_end_matches(is_blank).len(),
            len: text.len(),
            kind,
            markers,
        });
    });
    let all_blank = lines.iter().all(|line| line.kind == Kind::Blank);
    let uncomment = !all_blank
        && lines
            .iter()
            .all(|line| matches!(line.kind, Kind::Blank | Kind::Commented { .. }));
    let mut edits = Vec::new();
    let mut edit = |range: std::ops::Range<usize>, text: String| {
        if !(range.is_empty() && text.is_empty()) {
            edits.push(Edit { range, text });
        }
    };
    for (b, &(first, ref common)) in blocks.iter().enumerate() {
        let end = blocks.get(b + 1).map_or(lines.len(), |&(next, _)| next);
        let block = &lines[first..end];
        for line in block {
            let (before, after) = line.markers.texts();
            match line.kind {
                Kind::Commented { remove, remove_end } if uncomment => {
                    let at = line.start + line.indent;
                    edit(at..at + remove, String::new());
                    let end = line.start + line.text_end;
                    edit(end - remove_end..end, String::new());
                }
                _ if uncomment => {}
                // A blank line in a block with code stays as it is.
                Kind::Blank if block.len() > 1 && !all_blank => {}
                Kind::Blank => {
                    let indent = if line.len == 0 {
                        empty_line_indent(snapshot, code, line.number)
                    } else {
                        String::new()
                    };
                    let at = line.start + line.len;
                    edit(at..at, indent + &before + &after);
                }
                _ => {
                    let at = line.start + common.as_ref().map_or(0, String::len);
                    edit(at..at, before);
                    let end = line.start + line.text_end;
                    edit(end..end, after);
                }
            }
        }
    }
    let shifts = Shifts::new(&edits);
    let last_line = snapshot.line_count() - 1;
    let list = selections
        .all()
        .iter()
        .map(|selection| {
            let range = range(selection);
            if !range.is_empty() {
                return oriented(
                    selection,
                    shifts.offset(range.start, Side::Before),
                    shifts.offset(range.end, Side::After),
                );
            }
            let line = snapshot.point(selection.caret).line;
            if all_blank || line == last_line {
                // On a blank line the marker goes to the end of the whitespace, and the caret after it: before the
                // end marker of a block comment.
                let (at, end_marker) = if all_blank {
                    let markers = (lines.iter().find(|touched| touched.number == line))
                        .map_or(markers, |touched| touched.markers);
                    (snapshot.line_range(line).end, markers.texts().1.len())
                } else {
                    (selection.caret, 0)
                };
                let caret = shifts.offset(at, Side::After) - end_marker;
                return Selection {
                    tail: caret,
                    caret,
                    goal: None,
                };
            }
            // Down one line, at the same column of cells.
            let column = selection
                .goal
                .unwrap_or_else(|| columns.column(snapshot, selection.caret));
            let next = snapshot.line_range(line + 1);
            let text = new_text(snapshot, &edits, next.clone());
            let caret = shifts.offset(next.start, Side::Before) + offset_in(&text, column);
            Selection {
                tail: caret,
                caret,
                goal: Some(column),
            }
        })
        .collect();
    Some(Transaction {
        edits,
        after: Selections::new(list, primary_index(selections)),
    })
}

/// The kind of a line from its text after the whitespace at its start.
fn kind(text: &str, markers: Markers, tokens: &Tokens) -> Kind {
    if text.is_empty() {
        return Kind::Blank;
    }
    match markers {
        Markers::Line(marker) => {
            if !text.starts_with(marker) || is_doc_comment(text, tokens) {
                return Kind::Code;
            }
            let space = usize::from(text[marker.len()..].starts_with(' '));
            Kind::Commented {
                remove: marker.len() + space,
                remove_end: 0,
            }
        }
        Markers::Block(open, close) => {
            let text = text.trim_end_matches(is_blank);
            let Some(inner) = (text.strip_prefix(open)).and_then(|rest| rest.strip_suffix(close))
            else {
                return Kind::Code;
            };
            let space = usize::from(inner.starts_with(' '));
            let space_end = usize::from(inner.len() > space && inner.ends_with(' '));
            Kind::Commented {
                remove: open.len() + space,
                remove_end: close.len() + space_end,
            }
        }
    }
}

/// Whether `text` starts with a doc comment marker. A longer run of `/` makes a normal comment: `////`.
pub(crate) fn is_doc_comment(text: &str, tokens: &Tokens) -> bool {
    doc_marker(text, tokens).is_some()
}

/// The doc comment marker at the start of `text`.
pub(crate) fn doc_marker(text: &str, tokens: &Tokens) -> Option<&'static str> {
    tokens.doc_comments.iter().copied().find(|marker| {
        text.strip_prefix(marker)
            .is_some_and(|rest| !(marker.ends_with('/') && rest.starts_with('/')))
    })
}

fn common_prefix<'a>(a: &'a str, b: &str) -> &'a str {
    let len = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
    &a[..len]
}

/// The whitespace for a comment on an empty line: the indent that ⏎ would give, or else the whitespace of the nearest
/// line above that is not blank.
fn empty_line_indent(snapshot: &Snapshot, code: Code, line: usize) -> String {
    if let Some(syntax) = code.syntax {
        return indent::line_indent(snapshot, syntax, line, None);
    }
    (0..line)
        .rev()
        .find_map(|above| {
            let range = snapshot.line_range(above);
            let text = snapshot.text(range);
            let code = text.trim_start_matches(is_blank);
            (!code.is_empty()).then(|| text[..text.len() - code.len()].to_owned())
        })
        .unwrap_or_default()
}

/// The text of the old `line` after the edits in it.
fn new_text(snapshot: &Snapshot, edits: &[Edit], line: std::ops::Range<usize>) -> String {
    let first = edits.partition_point(|edit| edit.range.end < line.start);
    let mut text = String::new();
    let mut at = line.start;
    for edit in edits[first..]
        .iter()
        .take_while(|edit| edit.range.start <= line.end)
    {
        text.push_str(&snapshot.text(at..edit.range.start));
        text.push_str(&edit.text);
        at = edit.range.end;
    }
    text.push_str(&snapshot.text(at..line.end));
    text
}
