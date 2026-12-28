//! Edits of the text at each caret, and how they join into undo steps: sections 3 and 5 of
//! `docs/specs/editor.md`. No window: the functions read a snapshot.

use std::ops::Range;

use unicode_properties::{GeneralCategoryGroup, UnicodeEmoji, UnicodeGeneralCategory};
use unicode_segmentation::UnicodeSegmentation as _;
use verstack_syntax::{Language, Syntax, Tokens};
use verstack_text::{Edit, Selection, Selections, Side, Snapshot, StepId};

use crate::{
    columns::{Columns, TAB_WIDTH, cluster_width},
    indent,
    motion::{is_blank, leading_end, primary_index, trailing_start},
    pairs,
};

/// One unit of indent of a file without a language and of Rust. Later it comes from the code style and
/// `.editorconfig`.
pub(crate) const INDENT: &str = "    ";

/// What the commands know about the code of a buffer. Without tokens the file has no language, and the commands of
/// stage 1 apply. The rules of `docs/specs/editing.md`, section 0.
#[derive(Clone, Copy, Default)]
pub(crate) struct Code<'a> {
    pub language: Option<Language>,
    pub tokens: Option<&'static Tokens>,
    /// Only a tree of the current text: an older tree gives offsets of another text.
    pub syntax: Option<&'a Syntax>,
}

impl<'a> Code<'a> {
    pub fn new(
        language: Option<Language>,
        syntax: Option<&'a Syntax>,
        snapshot: &Snapshot,
    ) -> Self {
        let tokens = language.map(Language::tokens);
        Self {
            language,
            tokens,
            syntax: syntax
                .filter(|syntax| tokens.is_some() && syntax.version() == snapshot.version()),
        }
    }

    /// One unit of indent. It reads the start of the text, so a command asks for it once.
    pub fn unit(&self, snapshot: &Snapshot) -> &'static str {
        match self.syntax {
            Some(syntax) => syntax.indent_unit(),
            None => self
                .language
                .map_or(INDENT, |language| language.indent_unit(snapshot)),
        }
    }

    /// Whether the indent is a part of the meaning, as in YAML and Markdown. There the indent rules of Rust do not
    /// move text.
    pub fn indent_means(&self) -> bool {
        matches!(self.language, Some(Language::Yaml | Language::Markdown))
    }
}

/// Moves offsets of the old text through the edits of one command, which are sorted and do not overlap.
pub(crate) struct Shifts<'a> {
    edits: &'a [Edit],
    /// The change of length after each edit, from the start of the text.
    after: Vec<isize>,
}

impl<'a> Shifts<'a> {
    pub fn new(edits: &'a [Edit]) -> Self {
        let mut shift = 0;
        let after = edits
            .iter()
            .map(|edit| {
                shift += edit.text.len() as isize - edit.range.len() as isize;
                shift
            })
            .collect();
        Self { edits, after }
    }

    /// Where the new text of edit `i` starts.
    pub fn start(&self, i: usize) -> usize {
        self.edits[i]
            .range
            .start
            .wrapping_add_signed(self.before(i))
    }

    /// An offset in a replaced range, also at one of its ends, goes to the start of the new text with
    /// [`Side::Before`] and to its end with [`Side::After`]. Other offsets keep their text.
    pub fn offset(&self, offset: usize, side: Side) -> usize {
        match side {
            Side::Before => {
                let i = self.edits.partition_point(|edit| edit.range.end < offset);
                match self.edits.get(i) {
                    Some(edit) if edit.range.start <= offset => self.start(i),
                    _ => offset.wrapping_add_signed(self.before(i)),
                }
            }
            Side::After => {
                let i = self
                    .edits
                    .partition_point(|edit| edit.range.start <= offset);
                match i.checked_sub(1) {
                    Some(last) if self.edits[last].range.end >= offset => {
                        self.start(last) + self.edits[last].text.len()
                    }
                    _ => offset.wrapping_add_signed(self.before(i)),
                }
            }
        }
    }

    fn before(&self, i: usize) -> isize {
        i.checked_sub(1).map_or(0, |previous| self.after[previous])
    }
}

/// Edits for one transaction and the selections after them.
#[derive(Debug)]
pub(crate) struct Transaction {
    pub edits: Vec<Edit>,
    pub after: Selections,
}

/// What a command does at one caret: `range` becomes `text`.
pub(crate) struct Replacement {
    pub range: Range<usize>,
    pub text: String,
    pub caret: Caret,
}

/// Where the caret goes after a [`Replacement`].
pub(crate) enum Caret {
    /// This many bytes into the new text.
    InText(usize),
    /// It stays at this offset of the old text, which is outside the replaced range, and moves with the text.
    Stays(usize),
}

impl Replacement {
    /// Puts `text` in place of `range`, with the caret after it.
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            caret: Caret::InText(text.len()),
            range,
            text,
        }
    }
}

/// Replaces each selection with `text`. The caret goes after the new text.
pub(crate) fn insert(selections: &Selections, text: &str) -> Transaction {
    replace(selections, |selection| {
        Replacement::new(range(selection), text)
    })
}

/// Breaks the line at each caret, by the rules of stage 1.
pub(crate) fn enter(snapshot: &Snapshot, selections: &Selections) -> Transaction {
    replace(selections, |selection| enter_at(snapshot, selection))
}

/// Breaks the line at one caret. The new line gets the indent of the line, and one unit more after an opening
/// bracket: a tab if the indent ends with a tab. Between `{` and `}`, the `}` goes to a line of its own. The
/// whitespace after the caret goes away, but not in the indent: there the line keeps its indent.
pub(crate) fn enter_at(snapshot: &Snapshot, selection: &Selection) -> Replacement {
    let range = range(selection);
    let line = snapshot.line_range(snapshot.point(range.start).line);
    let indent_end = leading_end(snapshot, &(line.start..range.start), is_blank);
    let indent = snapshot.text(line.start..indent_end);
    let code_end = trailing_start(snapshot, &(line.start..range.start));
    let last = snapshot.text(snapshot.clip(code_end.saturating_sub(1))..code_end);
    let end = if indent_end == range.start {
        range.end
    } else {
        let end_line = snapshot.line_range(snapshot.point(range.end).line);
        leading_end(snapshot, &(range.end..end_line.end), is_blank)
    };
    let mut text = format!("\n{indent}");
    if last.ends_with(['{', '(', '[']) {
        text.push_str(if indent.ends_with('\t') { "\t" } else { INDENT });
    }
    let caret = text.len();
    if last.ends_with('{') && snapshot.chunk_at(end).starts_with('}') {
        text.push('\n');
        text.push_str(&indent);
    }
    Replacement {
        range: range.start..end,
        text,
        caret: Caret::InText(caret),
    }
}

/// ⇥. If a selection has a line break or a character that is not whitespace, indents each touched line by one unit.
/// Otherwise puts spaces to the next indent stop at each caret, in place of a selection of whitespace, or a tab if
/// the line starts with a tab and only tabs are before the caret. Until the code style exists, tabs follow the tabs
/// that the text has. The unit of spaces is the one of the language and the file.
pub(crate) fn tab(
    snapshot: &Snapshot,
    columns: &Columns,
    code: Code,
    selections: &Selections,
) -> Transaction {
    let unit = code.unit(snapshot);
    let indents = |selection: &Selection| {
        snapshot
            .chunks(range(selection))
            .any(|chunk| chunk.chars().any(|c| c == '\n' || !c.is_whitespace()))
    };
    if selections.all().iter().any(indents) {
        return indent_lines(snapshot, unit, selections);
    }
    // The line, the old end and the new column of the last replacement. A caret after it on its line counts its
    // column from there: the spaces before a tab can change the width of the tab.
    let mut last: Option<(usize, usize, u32)> = None;
    replace(selections, |selection| {
        let range = range(selection);
        let line = snapshot.point(range.start).line;
        let column = match last {
            Some((last_line, end, column)) if last_line == line => snapshot
                .text(end..range.start)
                .graphemes(true)
                .fold(column, |column, cluster| {
                    column + cluster_width(cluster, column)
                }),
            _ => columns.column(snapshot, range.start),
        };
        let line_range = snapshot.line_range(line);
        let tabs_end = leading_end(snapshot, &line_range, |c| c == '\t');
        let (text, width) = if line_range.start < tabs_end && range.start <= tabs_end {
            ("\t".to_owned(), TAB_WIDTH - column % TAB_WIDTH)
        } else {
            let width = unit.len() as u32;
            let spaces = width - column % width;
            (" ".repeat(spaces as usize), spaces)
        };
        last = Some((line, range.end, column + width));
        Replacement::new(range, text)
    })
}

/// Indents each touched line by one unit: a tab if the line starts with a tab. An empty line stays empty. A
/// selection keeps the new indent of its first line in it, but not an indent at its end.
fn indent_lines(snapshot: &Snapshot, unit: &str, selections: &Selections) -> Transaction {
    let mut edits = Vec::new();
    for_each_line(
        snapshot,
        &touched_lines(snapshot, selections),
        |start, text| {
            if text.is_empty() {
                return;
            }
            let unit = if text.starts_with('\t') { "\t" } else { unit };
            edits.push(Edit {
                range: start..start,
                text: unit.to_owned(),
            });
        },
    );
    // The bytes that the edits before each one insert.
    let mut inserted = Vec::with_capacity(edits.len() + 1);
    inserted.push(0);
    for edit in &edits {
        inserted.push(inserted.last().copied().unwrap_or(0) + edit.text.len());
    }
    // A caret goes after an indent at its offset. A selection stays before one at each end: at its start the indent
    // is in it, and at its end the indent belongs to the next line, maybe to the next selection.
    let moved = |offset: usize, caret: bool| {
        let before = edits.partition_point(|edit| {
            edit.range.start < offset || (edit.range.start == offset && caret)
        });
        offset + inserted[before]
    };
    let list = selections
        .all()
        .iter()
        .map(|selection| {
            let range = range(selection);
            let caret = range.is_empty();
            oriented(
                selection,
                moved(range.start, caret),
                moved(range.end, caret),
            )
        })
        .collect();
    Transaction {
        edits,
        after: Selections::new(list, primary_index(selections)),
    }
}

/// ⇧⇥: removes up to one unit of indent from each touched line.
pub(crate) fn unindent(snapshot: &Snapshot, code: Code, selections: &Selections) -> Transaction {
    let width = code.unit(snapshot).len() as u32;
    let mut edits = Vec::new();
    for_each_line(
        snapshot,
        &touched_lines(snapshot, selections),
        |start, text| {
            let (mut column, mut end) = (0, start);
            for c in text.chars() {
                match c {
                    _ if column >= width => break,
                    ' ' => column += 1,
                    '\t' => column += TAB_WIDTH - column % TAB_WIDTH,
                    _ => break,
                }
                end += 1;
            }
            if end > start {
                edits.push(Edit {
                    range: start..end,
                    text: String::new(),
                });
            }
        },
    );
    // The bytes that the edits before each one remove.
    let mut removed = Vec::with_capacity(edits.len() + 1);
    removed.push(0);
    for edit in &edits {
        removed.push(removed.last().copied().unwrap_or(0) + edit.range.len());
    }
    let moved = |offset: usize| {
        let i = edits.partition_point(|edit| edit.range.end <= offset);
        match edits.get(i) {
            Some(edit) if edit.range.start < offset => edit.range.start - removed[i],
            _ => offset - removed[i],
        }
    };
    let list = selections
        .all()
        .iter()
        .map(|selection| {
            let range = range(selection);
            oriented(selection, moved(range.start), moved(range.end))
        })
        .collect();
    Transaction {
        edits,
        after: Selections::new(list, primary_index(selections)),
    }
}

/// The lines that a command for lines changes: each line of each selection, but not a last line where the
/// selection ends at column 0. Sorted, each once.
pub(crate) fn touched_lines(snapshot: &Snapshot, selections: &Selections) -> Vec<usize> {
    let mut lines: Vec<usize> = Vec::new();
    for selection in selections.all() {
        let range = range(selection);
        let first = snapshot.point(range.start).line;
        let mut last = snapshot.point(range.end).line;
        if last > first && snapshot.line_range(last).start == range.end {
            last -= 1;
        }
        let from = lines
            .last()
            .map_or(first, |&previous| first.max(previous + 1));
        lines.extend(from..=last);
    }
    lines
}

/// Calls `f` with the start and the text of each of `lines`, which are sorted. Lines in a row are read in one
/// piece: a lookup of each line in the rope costs more than a copy of its text.
pub(crate) fn for_each_line(snapshot: &Snapshot, lines: &[usize], mut f: impl FnMut(usize, &str)) {
    let mut first = 0;
    while first < lines.len() {
        let mut end = first + 1;
        while end < lines.len() && lines[end] == lines[end - 1] + 1 {
            end += 1;
        }
        let start = snapshot.line_range(lines[first]).start;
        let text = snapshot.text(start..snapshot.line_range(lines[end - 1]).end);
        let mut offset = start;
        for line in text.split('\n') {
            f(offset, line);
            offset += line.len() + 1;
        }
        first = end;
    }
}

/// A selection from `start` to `end` in the direction of `selection`.
pub(crate) fn oriented(selection: &Selection, start: usize, end: usize) -> Selection {
    let (tail, caret) = if selection.caret < selection.tail {
        (end, start)
    } else {
        (start, end)
    };
    Selection {
        tail,
        caret,
        goal: None,
    }
}

/// Deletes each selection, or the cluster before each caret. In a letter with combining marks, only the last mark.
/// If only spaces are before a caret, deletes back to the previous indent stop. In code, an empty pair goes as a
/// whole, and a line of whitespace goes back to its indent or away. Also tells whether a caret joins two lines:
/// such a Backspace is an undo step of its own.
pub(crate) fn backspace(
    snapshot: &Snapshot,
    code: Code,
    selections: &Selections,
) -> (Transaction, bool) {
    let mut joins = false;
    let mut unit = None;
    let transaction = replace(selections, |selection| {
        if selection.tail != selection.caret {
            return Replacement::new(range(selection), "");
        }
        let caret = selection.caret;
        if let Some(tokens) = code.tokens
            && pairs::is_empty_pair(snapshot, tokens, caret)
        {
            return Replacement::new(caret - 1..caret + 1, "");
        }
        // Right after the marker of a YAML item, or of an empty Markdown item, the marker goes.
        if let Some(syntax) = code.syntax
            && let Some(item) = syntax.item(caret)
            && item.marker.end == caret
            && (code.language == Some(Language::Yaml) || blank_after(snapshot, caret))
        {
            return Replacement::new(item.marker, "");
        }
        if let Some(syntax) = code.syntax.filter(|_| !code.indent_means())
            && let Some(replacement) = indent::backspace(snapshot, syntax, caret)
        {
            joins |=
                replacement.range.start < snapshot.line_range(snapshot.point(caret).line).start;
            return replacement;
        }
        let line_start = snapshot.line_range(snapshot.point(caret).line).start;
        if caret > line_start && leading_end(snapshot, &(line_start..caret), |c| c == ' ') == caret
        {
            let unit = unit.get_or_insert_with(|| code.unit(snapshot)).len();
            let stop = (caret - line_start - 1) / unit * unit;
            return Replacement::new(line_start + stop..caret, "");
        }
        let start = snapshot.previous_caret(caret);
        let cluster = snapshot.text(start..caret);
        joins |= cluster.ends_with('\n');
        match cluster.char_indices().next_back() {
            Some((last, _)) if deletes_last_mark(&cluster) => {
                Replacement::new(start + last..caret, "")
            }
            _ => Replacement::new(start..caret, ""),
        }
    });
    (transaction, joins)
}

/// Whether only whitespace is after `offset` on its line.
pub(crate) fn blank_after(snapshot: &Snapshot, offset: usize) -> bool {
    let end = snapshot.line_range(snapshot.point(offset).line).end;
    leading_end(snapshot, &(offset..end), is_blank) == end
}

/// Deletes each selection, or the cluster after each caret.
pub(crate) fn delete(snapshot: &Snapshot, selections: &Selections) -> Transaction {
    replace(selections, |selection| {
        if selection.tail != selection.caret {
            return Replacement::new(range(selection), "");
        }
        Replacement::new(selection.caret..snapshot.next_caret(selection.caret), "")
    })
}

/// ⌥⌫: deletes each selection, or back to the previous word start. Also tells whether a caret joins two lines.
pub(crate) fn delete_to_word_start(
    snapshot: &Snapshot,
    selections: &Selections,
) -> (Transaction, bool) {
    let mut joins = false;
    let transaction = replace(selections, |selection| {
        if selection.tail != selection.caret {
            return Replacement::new(range(selection), "");
        }
        let start = snapshot.previous_word(selection.caret);
        joins |= snapshot.point(start).line != snapshot.point(selection.caret).line;
        Replacement::new(start..selection.caret, "")
    });
    (transaction, joins)
}

/// ⌥⌦: deletes each selection, or to the end of the run after the caret, so that in whitespace only the whitespace
/// goes. At a line end it joins the next line.
pub(crate) fn delete_to_word_end(snapshot: &Snapshot, selections: &Selections) -> Transaction {
    replace(selections, |selection| {
        if selection.tail != selection.caret {
            return Replacement::new(range(selection), "");
        }
        let caret = selection.caret;
        let end = snapshot.run_at(caret).end;
        let end = if end > caret {
            end
        } else {
            snapshot.next_word(caret)
        };
        Replacement::new(caret..end, "")
    })
}

/// Whether Backspace deletes only the last character of `cluster`: a letter with combining marks, and not an emoji
/// sequence.
fn deletes_last_mark(cluster: &str) -> bool {
    let mut chars = cluster.chars();
    let (Some(first), Some(last)) = (chars.next(), chars.next_back()) else {
        return false;
    };
    !first.is_emoji_char()
        && !cluster.contains(['\u{200d}', '\u{fe0f}', '\u{20e3}'])
        && last.general_category_group() == GeneralCategoryGroup::Mark
}

pub(crate) fn range(selection: &Selection) -> Range<usize> {
    selection.tail.min(selection.caret)..selection.tail.max(selection.caret)
}

/// Makes one replacement at each selection. If two ranges overlap, the later one starts where the earlier one ends.
pub(crate) fn replace(
    selections: &Selections,
    mut replacement: impl FnMut(&Selection) -> Replacement,
) -> Transaction {
    let count = selections.all().len();
    let mut edits: Vec<Edit> = Vec::with_capacity(count);
    // The change of length after each edit, from the start of the text.
    let mut shifts: Vec<isize> = Vec::with_capacity(count);
    let mut carets = Vec::with_capacity(count);
    let mut shift: isize = 0;
    for selection in selections.all() {
        let Replacement {
            mut range,
            text,
            caret,
        } = replacement(selection);
        if let Some(previous) = edits.last() {
            range.start = range.start.max(previous.range.end);
            range.end = range.end.max(range.start);
        }
        carets.push(match caret {
            Caret::InText(bytes) => Ok((range.start as isize + shift) as usize + bytes),
            Caret::Stays(offset) => Err(offset),
        });
        shift += text.len() as isize - range.len() as isize;
        shifts.push(shift);
        edits.push(Edit { range, text });
    }
    // An offset that stays moves by the edits before it; an insertion at the offset goes before it.
    let list = carets
        .into_iter()
        .map(|caret| {
            let caret = caret.unwrap_or_else(|offset| {
                let before = edits.partition_point(|edit| edit.range.end <= offset);
                let shift = before.checked_sub(1).map_or(0, |i| shifts[i]);
                (offset as isize + shift) as usize
            });
            Selection {
                tail: caret,
                caret,
                goal: None,
            }
        })
        .collect();
    Transaction {
        edits,
        after: Selections::new(list, primary_index(selections)),
    }
}

/// What a command does to the text. Commands of one kind in a row make one undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    Typing,
    Enter,
    Deletion,
    /// A step of its own: a paste, a cut, a Tab, or a Backspace that joins two lines.
    Alone,
}

/// The undo step of the commands of one view.
#[derive(Default)]
pub(crate) struct Grouping(Option<(StepId, EditKind)>);

impl Grouping {
    /// The step for the next command. It continues the current step if the kind is the same.
    pub fn step(&mut self, kind: EditKind) -> StepId {
        match self.0 {
            Some((step, current)) if current == kind && kind != EditKind::Alone => step,
            _ => {
                let step = StepId::new();
                self.0 = (kind != EditKind::Alone).then_some((step, kind));
                step
            }
        }
    }

    /// The next command starts a new step: after a caret move, an edit of another view, undo and redo.
    pub fn end(&mut self) {
        self.0 = None;
    }
}
