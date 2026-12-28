//! Comment with Line Comment: section 2 of `docs/specs/editing.md`. No window: the function reads a snapshot.

use verstack_syntax::Tokens;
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
    /// It starts with a comment marker that is not a doc comment. `remove` bytes go on uncomment: the marker and
    /// one space.
    Commented {
        remove: usize,
    },
    Code,
}

struct Line {
    number: usize,
    start: usize,
    /// The bytes of the whitespace at its start.
    indent: usize,
    len: usize,
    kind: Kind,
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
    let line_comment = tokens.line_comment?;
    let numbers = touched_lines(snapshot, selections);
    let mut lines = Vec::with_capacity(numbers.len());
    // The common whitespace of the lines that are not blank, for each block of lines that follow one another.
    let mut blocks: Vec<(usize, Option<String>)> = Vec::new();
    let mut numbers_iter = numbers.iter();
    for_each_line(snapshot, &numbers, |start, text| {
        let number = *numbers_iter.next().expect("one call for each line");
        let indent = text.len() - text.trim_start_matches(is_blank).len();
        let kind = kind(&text[indent..], line_comment, tokens);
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
            len: text.len(),
            kind,
        });
    });
    let all_blank = lines.iter().all(|line| line.kind == Kind::Blank);
    let uncomment = !all_blank
        && lines
            .iter()
            .all(|line| matches!(line.kind, Kind::Blank | Kind::Commented { .. }));
    let marker = format!("{line_comment} ");
    let mut edits = Vec::new();
    for (b, &(first, ref common)) in blocks.iter().enumerate() {
        let end = blocks.get(b + 1).map_or(lines.len(), |&(next, _)| next);
        let block = &lines[first..end];
        for line in block {
            match line.kind {
                Kind::Commented { remove } if uncomment => {
                    let at = line.start + line.indent;
                    edits.push(Edit {
                        range: at..at + remove,
                        text: String::new(),
                    });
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
                    edits.push(Edit {
                        range: at..at,
                        text: indent + &marker,
                    });
                }
                _ => {
                    let at = line.start + common.as_ref().map_or(0, String::len);
                    edits.push(Edit {
                        range: at..at,
                        text: marker.clone(),
                    });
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
                // On a blank line the marker goes to the end of the whitespace, and the caret after it.
                let at = if all_blank {
                    snapshot.line_range(line).end
                } else {
                    selection.caret
                };
                let caret = shifts.offset(at, Side::After);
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

/// The kind of a line from its first character that is not whitespace.
fn kind(text: &str, marker: &str, tokens: &Tokens) -> Kind {
    if text.is_empty() {
        return Kind::Blank;
    }
    if !text.starts_with(marker) || is_doc_comment(text, tokens) {
        return Kind::Code;
    }
    let space = usize::from(text[marker.len()..].starts_with(' '));
    Kind::Commented {
        remove: marker.len() + space,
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
