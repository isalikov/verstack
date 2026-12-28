//! The line commands: Duplicate, Delete Line, Move Line, Start New Line and Join Lines. Section 3 of
//! `docs/specs/editing.md`. No window: the functions read a snapshot.

use std::ops::Range;

use unicode_width::UnicodeWidthChar;
use verstack_syntax::Context;
use verstack_text::{Edit, Selection, Selections, Side, Snapshot};

use crate::{
    columns::Columns,
    commands::{Code, Shifts, Transaction, oriented, range, touched_lines},
    comment::doc_marker,
    indent,
    motion::{is_blank, primary_index},
};

/// ⌘D: a copy of each caret line below it, with the caret in the copy at the same place; a copy of each selection
/// after it, selected.
pub(crate) fn duplicate(snapshot: &Snapshot, selections: &Selections) -> Transaction {
    // For each selection: its edit, and where its new selection starts in the new text of the edit.
    let mut edits: Vec<Edit> = Vec::new();
    let mut owners = Vec::new();
    let mut last_line = None;
    for selection in selections.all() {
        let range = range(selection);
        if !range.is_empty() {
            edits.push(Edit {
                range: range.end..range.end,
                text: snapshot.text(range.clone()).into_owned(),
            });
            owners.push((edits.len() - 1, 0));
            continue;
        }
        let number = snapshot.point(selection.caret).line;
        let line = snapshot.line_range(number);
        if last_line != Some(number) {
            last_line = Some(number);
            edits.push(Edit {
                range: line.end..line.end,
                text: format!("\n{}", snapshot.text(line.clone())),
            });
        }
        owners.push((edits.len() - 1, 1 + selection.caret - line.start));
    }
    // An edit of a caret at a line end can come before the edit of a selection that ends there.
    let mut order: Vec<usize> = (0..edits.len()).collect();
    order.sort_by_key(|&i| edits[i].range.start);
    let mut place = vec![0; edits.len()];
    for (sorted, &i) in order.iter().enumerate() {
        place[i] = sorted;
    }
    let mut sorted: Vec<Option<Edit>> = edits.into_iter().map(Some).collect();
    let edits: Vec<Edit> = order
        .iter()
        .map(|&i| sorted[i].take().expect("each edit once"))
        .collect();
    let shifts = Shifts::new(&edits);
    let list = selections
        .all()
        .iter()
        .zip(owners)
        .map(|(selection, (edit, into))| {
            let start = shifts.start(place[edit]);
            if selection.tail == selection.caret {
                let caret = start + into;
                Selection {
                    tail: caret,
                    caret,
                    goal: selection.goal,
                }
            } else {
                oriented(selection, start, start + edits[place[edit]].text.len())
            }
        })
        .collect();
    Transaction {
        edits,
        after: Selections::new(list, primary_index(selections)),
    }
}

/// ⌘⌫: deletes the touched lines with their line breaks. A caret goes to the line that takes the place, at its
/// column. After the last line, the line above takes the place.
pub(crate) fn delete_line(
    snapshot: &Snapshot,
    columns: &Columns,
    selections: &Selections,
) -> Transaction {
    let last = snapshot.line_count() - 1;
    let runs = runs(&touched_lines(snapshot, selections));
    let edits: Vec<Edit> = runs
        .iter()
        .map(|run| {
            let range = if *run.end() < last {
                snapshot.line_range(*run.start()).start..snapshot.line_range(run.end() + 1).start
            } else if *run.start() > 0 {
                snapshot.line_range(run.start() - 1).end..snapshot.len()
            } else {
                0..snapshot.len()
            };
            Edit {
                range,
                text: String::new(),
            }
        })
        .collect();
    let shifts = Shifts::new(&edits);
    let list = selections
        .all()
        .iter()
        .map(|selection| {
            let line = snapshot.point(range(selection).start).line;
            let run = &runs[runs.partition_point(|run| run.end() < &line)];
            let column = selection
                .goal
                .unwrap_or_else(|| columns.column(snapshot, selection.caret));
            let place = if *run.end() < last {
                Some(run.end() + 1)
            } else {
                run.start().checked_sub(1)
            };
            let caret = place.map_or(0, |place| {
                shifts.offset(columns.offset(snapshot, place, column), Side::Before)
            });
            Selection {
                tail: caret,
                caret,
                goal: Some(column),
            }
        })
        .collect();
    Transaction {
        edits,
        after: Selections::new(list, primary_index(selections)),
    }
}

/// ⌥⇧↑ and ⌥⇧↓: each block of touched lines changes places with the line above or below. The line breaks stay
/// where they are, so a text without a final line break keeps it so. `None` if a block is at the edge of the text.
pub(crate) fn move_lines(
    snapshot: &Snapshot,
    selections: &Selections,
    down: bool,
) -> Option<Transaction> {
    let last = snapshot.line_count() - 1;
    let runs = runs(&touched_lines(snapshot, selections));
    let blocked = if down {
        runs.last().is_some_and(|run| *run.end() == last)
    } else {
        runs.first().is_some_and(|run| *run.start() == 0)
    };
    if blocked {
        return None;
    }
    let lines_text = |lines: Range<usize>| {
        snapshot
            .text(snapshot.line_range(lines.start).start..snapshot.line_range(lines.end - 1).end)
    };
    // Each block, and how far its text moves.
    let mut moves: Vec<(Range<usize>, isize)> = Vec::new();
    let edits = runs
        .iter()
        .map(|run| {
            let (first, end) = (*run.start(), run.end() + 1);
            let block = snapshot.line_range(first).start..snapshot.line_range(end - 1).end;
            let (other, range, text) = if down {
                let other = snapshot.line_range(end);
                let text = format!("{}\n{}", lines_text(end..end + 1), lines_text(first..end));
                (other.len(), block.start..other.end, text)
            } else {
                let other = snapshot.line_range(first - 1);
                let text = format!(
                    "{}\n{}",
                    lines_text(first..end),
                    lines_text(first - 1..first)
                );
                (other.len(), other.start..block.end, text)
            };
            let distance = (other + 1) as isize;
            // An end of a selection at the start of the next line moves with the block.
            moves.push((
                block.start..block.end + 1,
                if down { distance } else { -distance },
            ));
            Edit { range, text }
        })
        .collect();
    let moved = |offset: usize| {
        let i = moves.partition_point(|(block, _)| block.end < offset);
        match moves.get(i) {
            Some((block, distance)) if block.start <= offset => {
                offset.wrapping_add_signed(*distance).min(snapshot.len())
            }
            _ => offset,
        }
    };
    let list = selections
        .all()
        .iter()
        .map(|selection| Selection {
            tail: moved(selection.tail),
            caret: moved(selection.caret),
            goal: selection.goal,
        })
        .collect();
    Some(Transaction {
        edits,
        after: Selections::new(list, primary_index(selections)),
    })
}

/// ⇧⏎: ⏎ at the end of the line of each caret. The text of the line does not change.
pub(crate) fn start_new_line(
    snapshot: &Snapshot,
    code: Code,
    selections: &Selections,
) -> Transaction {
    let list = selections
        .all()
        .iter()
        .map(|selection| {
            let end = snapshot
                .line_range(snapshot.point(selection.caret).line)
                .end;
            Selection {
                tail: end,
                caret: end,
                goal: None,
            }
        })
        .collect();
    indent::enter(
        snapshot,
        code,
        &Selections::new(list, primary_index(selections)),
    )
}

/// ⌃⇧J: joins the next line to the line of each caret, and all touched lines of a selection on many lines. The
/// caret goes to the join point.
pub(crate) fn join_lines(snapshot: &Snapshot, code: Code, selections: &Selections) -> Transaction {
    let last = snapshot.line_count() - 1;
    // The last line break that each selection removes.
    let ends: Vec<Option<usize>> = selections
        .all()
        .iter()
        .map(|selection| {
            let lines = touched_lines(snapshot, &Selections::new(vec![*selection], 0));
            let line = match lines.as_slice() {
                [only] => *only,
                [.., before, _] => *before,
                [] => unreachable!("a selection touches a line"),
            };
            (line < last).then_some(line)
        })
        .collect();
    let mut breaks: Vec<usize> = selections
        .all()
        .iter()
        .zip(&ends)
        .flat_map(|(selection, end)| {
            let first = snapshot.point(range(selection).start).line;
            end.map_or(0..0, |end| first.min(end)..end + 1)
        })
        .collect();
    breaks.sort_unstable();
    breaks.dedup();
    let runs = runs(&breaks);
    // Each join point in the text of its run, by the line before it.
    let mut points: Vec<usize> = Vec::with_capacity(breaks.len());
    let edits: Vec<Edit> = runs
        .iter()
        .map(|run| {
            let (first, end) = (*run.start(), run.end() + 1);
            let mut text = snapshot.text(snapshot.line_range(first)).into_owned();
            let start = points.len();
            for line in first..end {
                if text.trim_matches(is_blank).is_empty() {
                    // The join removes all text up to here: it was blank.
                    points[start..].fill(0);
                }
                points.push(join(snapshot, code, line, &mut text));
            }
            Edit {
                range: snapshot.line_range(first).start..snapshot.line_range(end).end,
                text,
            }
        })
        .collect();
    let shifts = Shifts::new(&edits);
    let list = selections
        .all()
        .iter()
        .zip(ends)
        .map(|(selection, end)| {
            let caret = match end {
                Some(end) => {
                    let run = runs.partition_point(|run| run.end() < &end);
                    let point = points[breaks.partition_point(|&line| line < end)];
                    shifts.start(run) + point
                }
                None => shifts.offset(selection.caret, Side::Before),
            };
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

/// Joins `line + 1` to `text`, which ends with the end of `line`. Gives the join point in `text`.
fn join(snapshot: &Snapshot, code: Code, line: usize, text: &mut String) -> usize {
    let next = snapshot.text(snapshot.line_range(line + 1));
    if text.trim_matches(is_blank).is_empty() {
        *text = next.into_owned();
        return 0;
    }
    text.truncate(text.trim_end_matches(is_blank).len());
    let mut rest = next.trim_start_matches(is_blank);
    // Between two comments of one kind, the marker of the second goes, but only by the tree: `#` in a text is no
    // comment.
    if let (Some(syntax), Some(tokens)) = (code.syntax, code.tokens)
        && let Some(line_comment) = tokens.line_comment
        && let Context::LineComment(marker) = syntax.context(snapshot.line_range(line).end)
        && rest.starts_with(line_comment)
        && doc_marker(rest, tokens).unwrap_or(line_comment) == marker
    {
        rest = &rest[marker.len()..];
        rest = rest.strip_prefix(' ').unwrap_or(rest);
    }
    let point = text.len();
    let wide = |c: Option<char>| c.and_then(UnicodeWidthChar::width) == Some(2);
    let space = !rest.is_empty()
        && !text.ends_with(['(', '['])
        && !rest.starts_with([')', ']', '.', ',', ';', '?'])
        && !(wide(text.chars().next_back()) && wide(rest.chars().next()));
    if space {
        text.push(' ');
    }
    text.push_str(rest);
    point
}

/// Lines that follow one another, from sorted lines.
fn runs(lines: &[usize]) -> Vec<std::ops::RangeInclusive<usize>> {
    let mut runs: Vec<std::ops::RangeInclusive<usize>> = Vec::new();
    for &line in lines {
        match runs.last_mut() {
            Some(run) if run.end() + 1 == line => *run = *run.start()..=line,
            _ => runs.push(line..=line),
        }
    }
    runs
}
