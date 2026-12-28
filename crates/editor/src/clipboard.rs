//! What ⌘C and ⌘X put on the clipboard, and what ⌘V does with it: section 4 of `docs/specs/editor.md`. No window:
//! the view only writes and reads the text and its extra data.

use std::{borrow::Cow, fmt::Write as _, ops::Range};

use verstack_text::{Selection, Selections, Snapshot};

use crate::{
    commands::{Caret, Code, Replacement, Transaction, range, replace},
    indent,
    motion::{is_blank, leading_end},
};

/// The first word of the extra data. Extra data without it is not ours.
const TAG: &str = "verstack-pieces";

/// Text for the clipboard, in the pieces of the carets that copied it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Clip {
    pub text: String,
    pieces: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    range: Range<usize>,
    /// A whole line with its line break: a paste puts it above the caret line.
    whole_line: bool,
}

impl Clip {
    /// Joins the pieces of many carets with LF. A piece that ends with a line break gets no LF after it.
    fn join<'a>(pieces: impl IntoIterator<Item = (Cow<'a, str>, bool)>) -> Self {
        let mut text = String::new();
        let mut list: Vec<Piece> = Vec::new();
        for (piece, whole_line) in pieces {
            if !list.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            let start = text.len();
            text.push_str(&piece);
            list.push(Piece {
                range: start..text.len(),
                whole_line,
            });
        }
        Self { text, pieces: list }
    }

    /// The extra data that keeps the pieces: the length of each in bytes, with `L` after a whole line.
    pub fn metadata(&self) -> String {
        let mut data = TAG.to_owned();
        for piece in &self.pieces {
            let mark = if piece.whole_line { "L" } else { "" };
            write!(data, " {}{mark}", piece.range.len()).expect("a string takes any text");
        }
        data
    }

    /// Reads text from the clipboard. If the extra data is not ours or does not fit the text, each line is a piece,
    /// as for text from another app. CRLF and CR become LF.
    pub fn read(text: &str, metadata: Option<&str>) -> Self {
        metadata
            .and_then(|metadata| Self::with_pieces(text, metadata))
            .unwrap_or_else(|| Self::plain(text))
    }

    fn with_pieces(text: &str, metadata: &str) -> Option<Self> {
        let mut words = metadata.split(' ');
        if words.next()? != TAG {
            return None;
        }
        let mut pieces: Vec<(&str, bool)> = Vec::new();
        let mut position = 0;
        for word in words {
            if pieces
                .last()
                .is_some_and(|(piece, _)| !piece.ends_with('\n'))
            {
                position += text.get(position..)?.strip_prefix('\n').map(|_| 1)?;
            }
            let (len, whole_line) = match word.strip_suffix('L') {
                Some(len) => (len, true),
                None => (word, false),
            };
            let end = position.checked_add(len.parse().ok()?)?;
            pieces.push((text.get(position..end)?, whole_line));
            position = end;
        }
        if pieces.is_empty() || position != text.len() {
            return None;
        }
        Some(Self::join(
            pieces
                .into_iter()
                .map(|(piece, whole_line)| (lf(piece), whole_line)),
        ))
    }

    fn plain(text: &str) -> Self {
        let text = lf(text).into_owned();
        let body = text.strip_suffix('\n').unwrap_or(&text);
        let mut pieces = Vec::new();
        let mut start = 0;
        for line in body.split('\n') {
            pieces.push(Piece {
                range: start..start + line.len(),
                whole_line: false,
            });
            start += line.len() + 1;
        }
        Self { text, pieces }
    }

    /// What each of `carets` carets pastes. If there are as many pieces as carets, caret N gets piece N. In other
    /// cases each caret gets the whole text. The owner has not confirmed this second rule yet: JetBrains gives line N
    /// to caret N and drops the other lines.
    fn for_carets(&self, carets: usize) -> Vec<(&str, bool)> {
        if carets > 1 && self.pieces.len() == carets {
            return self
                .pieces
                .iter()
                .map(|piece| (&self.text[piece.range.clone()], piece.whole_line))
                .collect();
        }
        let whole_lines = self.pieces.iter().all(|piece| piece.whole_line);
        vec![(self.text.as_str(), whole_lines); carets]
    }
}

/// The text with LF in place of CRLF and CR.
fn lf(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// ⌘C. Copies the selections; if no caret has one, the line of each caret, which then becomes selected.
pub(crate) fn copy(snapshot: &Snapshot, selections: &Selections) -> (Clip, Option<Selections>) {
    if has_selection(selections) {
        return (selected(snapshot, selections), None);
    }
    let lines = caret_lines(snapshot, selections);
    let primary = snapshot.point(selections.primary().caret).line;
    let list = lines
        .iter()
        .map(|&line| {
            let range = with_break(snapshot, line);
            Selection {
                tail: range.start,
                caret: range.end,
                goal: None,
            }
        })
        .collect();
    let primary = lines.partition_point(|&line| line < primary);
    // An empty last line joins the selection above it. The clip has a piece for each selection that stays, so that
    // ⌘V after ⌘C changes nothing.
    let after = Selections::new(list, primary);
    (
        whole_lines(snapshot, after.all().iter().map(range)),
        Some(after),
    )
}

/// ⌘X. Cuts the selections; if no caret has one, the line of each caret.
pub(crate) fn cut(snapshot: &Snapshot, selections: &Selections) -> (Clip, Transaction) {
    if has_selection(selections) {
        let transaction = replace(selections, |selection| {
            Replacement::new(range(selection), "")
        });
        return (selected(snapshot, selections), transaction);
    }
    let lines = caret_lines(snapshot, selections);
    // The last line has no line break. If a run of caret lines goes down to it, the line break before the run goes.
    let mut run_start = None;
    if lines.last() == Some(&snapshot.point(snapshot.len()).line) {
        let mut first = lines.len() - 1;
        while first > 0 && lines[first - 1] + 1 == lines[first] {
            first -= 1;
        }
        run_start = Some(lines[first]);
    }
    let transaction = replace(selections, |selection| {
        let line = snapshot.point(selection.caret).line;
        let mut range = with_break(snapshot, line);
        if line > 0 && run_start == Some(line) {
            range.start -= 1;
        }
        Replacement::new(range, "")
    });
    (
        whole_lines(
            snapshot,
            lines.into_iter().map(|line| with_break(snapshot, line)),
        ),
        transaction,
    )
}

/// ⌘V. Replaces each selection. If no caret has a selection, a whole line goes above the line of each caret, and
/// the caret stays with its text. In code, whole lines and text with a line break at its end, pasted at column 0
/// or in a blank line, move to the indent of the place.
pub(crate) fn paste(
    snapshot: &Snapshot,
    code: Code,
    selections: &Selections,
    clip: &Clip,
) -> Transaction {
    let mut pieces = clip.for_carets(selections.all().len()).into_iter();
    let above = !has_selection(selections);
    // A text without a line break at its end keeps it so: a whole line put at the end comes without its break.
    let open_end = !snapshot
        .line_range(snapshot.point(snapshot.len()).line)
        .is_empty();
    replace(selections, |selection| {
        let (text, whole_line) = pieces.next().expect("one piece for each caret");
        if whole_line && above {
            let number = snapshot.point(selection.caret).line;
            let start = snapshot.line_range(number).start;
            return Replacement {
                range: start..start,
                text: indent::pasted(snapshot, code, number, text).into_owned(),
                caret: Caret::Stays(selection.caret),
            };
        }
        let mut range = range(selection);
        let text = match text.strip_suffix('\n') {
            Some(body) if whole_line && open_end && range.end == snapshot.len() => body,
            _ => text,
        };
        let number = snapshot.point(range.start).line;
        let line = snapshot.line_range(number);
        let blank = leading_end(snapshot, &line, is_blank) == line.end && range.end <= line.end;
        if code.syntax.is_some() && text.ends_with('\n') && (range.start == line.start || blank) {
            range.start = line.start;
            return Replacement::new(range, indent::pasted(snapshot, code, number, text));
        }
        Replacement::new(range, text)
    })
}

fn has_selection(selections: &Selections) -> bool {
    selections
        .all()
        .iter()
        .any(|selection| selection.tail != selection.caret)
}

fn selected(snapshot: &Snapshot, selections: &Selections) -> Clip {
    Clip::join(
        selections
            .all()
            .iter()
            .filter(|selection| selection.tail != selection.caret)
            .map(|selection| (snapshot.text(range(selection)), false)),
    )
}

/// The lines of the carets, each once.
fn caret_lines(snapshot: &Snapshot, selections: &Selections) -> Vec<usize> {
    let mut lines: Vec<usize> = selections
        .all()
        .iter()
        .map(|selection| snapshot.point(selection.caret).line)
        .collect();
    lines.dedup();
    lines
}

/// The text of whole lines in `ranges`, each piece with a line break, also at the end of the text.
fn whole_lines(snapshot: &Snapshot, ranges: impl Iterator<Item = Range<usize>>) -> Clip {
    Clip::join(ranges.map(|range| {
        let mut text = snapshot.text(range);
        if !text.ends_with('\n') {
            text.to_mut().push('\n');
        }
        (text, true)
    }))
}

/// The range of `line` with its line break.
fn with_break(snapshot: &Snapshot, line: usize) -> Range<usize> {
    let range = snapshot.line_range(line);
    range.start..(range.end + 1).min(snapshot.len())
}
