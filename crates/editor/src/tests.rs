use std::{ops::Range, sync::Arc};

use proptest::{prelude::*, sample::Index};
use unicode_segmentation::UnicodeSegmentation;
use verstack_syntax::{Highlight, Language, Parser};
use verstack_text::{Document, Edit, Patch, Selection, Selections, Snapshot, StepId};

use crate::{
    buffer::{moved_highlights, unchanged},
    columns::{Columns, cluster_width},
    commands::{self, EditKind, Grouping, Transaction},
    motion::{ExtendChain, Motion, follow_changes, move_carets},
    scroll::Scroll,
};

fn caret(offset: usize) -> Selections {
    Selections::new(
        vec![Selection {
            tail: offset,
            caret: offset,
            goal: None,
        }],
        0,
    )
}

fn edit(document: &mut Document, range: Range<usize>, text: &str) -> Arc<Patch> {
    let edits = vec![Edit {
        range,
        text: text.to_owned(),
    }];
    document.apply(edits, StepId::new(), None)
}

fn all_text(snapshot: &Snapshot) -> String {
    snapshot.text(0..snapshot.len()).into_owned()
}

/// Mistakes: a goal column that is lost on a short line, or counted in bytes or characters and not in cells, so
/// that a tab or a wide character moves the caret to another column; Smart Home and Smart End that do not go
/// between the two places.
#[test]
fn carets_keep_their_column_and_find_the_line_ends() {
    let snapshot = Document::new("\tabcd\nx\n日本語abc\n    let x = 1;   ").snapshot();
    let columns = Columns::default();
    let step = |selections: &Selections, motion| {
        move_carets(&snapshot, &columns, selections, motion, false)
    };
    // After "\tab" the caret is at column 6.
    let mut selections = caret(3);
    let mut carets = Vec::new();
    for motion in [Motion::Down, Motion::Down, Motion::Up, Motion::Up] {
        selections = step(&selections, motion);
        carets.push(selections.primary().caret);
    }
    // The end of "x", after "語", the end of "x", after "\tab".
    assert_eq!(carets, [7, 17, 7, 3]);

    let last = snapshot.line_range(3);
    let mut selections = caret(last.end);
    let mut carets = Vec::new();
    for motion in [
        Motion::LineStart,
        Motion::LineStart,
        Motion::LineStart,
        Motion::LineEnd,
        Motion::LineEnd,
    ] {
        selections = step(&selections, motion);
        carets.push(selections.primary().caret - last.start);
    }
    assert_eq!(carets, [4, 0, 4, 14, 17]);
}

/// Mistakes: each typed character is a step of its own; Enter joins the typing before or after it; a Backspace
/// that joins two lines joins other deletions.
#[test]
fn undo_steps_follow_the_kind_of_edit() {
    fn run(
        document: &mut Document,
        grouping: &mut Grouping,
        kind: EditKind,
        transaction: Transaction,
    ) {
        let step = grouping.step(kind);
        document.apply(transaction.edits, step, None);
        document.set_selections_after(&transaction.after);
    }
    let mut document = Document::new("");
    let mut grouping = Grouping::default();
    for (offset, text) in [(0, "a"), (1, "b"), (2, "\n"), (3, "c"), (4, "d")] {
        let kind = if text == "\n" {
            EditKind::Enter
        } else {
            EditKind::Typing
        };
        run(
            &mut document,
            &mut grouping,
            kind,
            commands::insert(&caret(offset), text),
        );
    }
    // Backspace at the start of the second line joins the lines; the next one deletes "b".
    for offset in [3, 2] {
        let selections = caret(offset);
        let (transaction, joins) = commands::backspace(&document.snapshot(), &selections);
        let kind = if joins {
            EditKind::Alone
        } else {
            EditKind::Deletion
        };
        run(&mut document, &mut grouping, kind, transaction);
    }
    assert_eq!(all_text(&document.snapshot()), "acd");
    let mut texts = Vec::new();
    while document.undo().is_some() {
        texts.push(all_text(&document.snapshot()));
    }
    assert_eq!(texts, ["abcd", "ab\ncd", "ab\n", "ab", ""]);
}

/// Mistakes: Backspace deletes a part of an emoji or a flag, or deletes a whole letter with its accent when
/// the spec asks to delete only the accent.
#[test]
fn backspace_deletes_a_cluster_or_only_its_last_mark() {
    for (text, after) in [("e\u{301}", "e"), ("🇯🇵", ""), ("👨‍👩‍👧", ""), ("❤\u{fe0f}", "")]
    {
        let snapshot = Document::new(text).snapshot();
        let (transaction, _) = commands::backspace(&snapshot, &caret(text.len()));
        let mut document = Document::new(text);
        document.apply(transaction.edits, StepId::new(), None);
        assert_eq!(all_text(&document.snapshot()), after, "{text:?}");
    }
}

/// Section 8 of the spec. Mistakes: a view that keeps its line number and not its text when lines appear or go
/// above it.
#[test]
fn scroll_keeps_the_text_at_the_top_edge() {
    const LINE: f32 = 20.;
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut document = Document::new(&text);
    let mut scroll = Scroll::default();
    scroll.set_y(50.5 * f64::from(LINE), &document.snapshot(), LINE, 200.);
    let top_text = |scroll: &Scroll, document: &Document| {
        let snapshot = document.snapshot();
        snapshot
            .text(snapshot.line_range(scroll.top_line(&snapshot)))
            .into_owned()
    };
    assert_eq!(top_text(&scroll, &document), "line 50");

    let patch = edit(&mut document, 3..3, "\n\n\n");
    scroll.move_through(&[patch], &document.snapshot());
    assert_eq!(top_text(&scroll, &document), "line 50");
    assert_eq!(scroll.top_offset, LINE / 2.);

    // The deletion takes the first visible line: the view shows the line after it.
    let snapshot = document.snapshot();
    let range = snapshot.line_range(40).start..snapshot.line_range(54).start;
    let patch = edit(&mut document, range, "");
    scroll.move_through(&[patch], &document.snapshot());
    assert_eq!(top_text(&scroll, &document), "line 51");
}

/// Mistake: Shrink Selection after a change in another view or an undo gives back selections of the old text. They
/// can end inside a character, and the next frame panics. A change of the same length inside the selection keeps
/// the selection equal, so only the version shows the change.
#[test]
fn shrink_selection_forgets_the_chain_after_a_change() {
    let mut document = Document::new("let abc = 1;");
    let version = document.version();
    let word = Selections::new(
        vec![Selection {
            tail: 4,
            caret: 7,
            goal: None,
        }],
        0,
    );
    let mut chain = ExtendChain::default();
    chain.push(version, caret(5), word.clone());
    edit(&mut document, 4..6, "é");
    assert_eq!(chain.pop(document.version(), &word), None);
    assert_eq!(chain.pop(version, &word), Some(caret(5)));
}

/// Mistake: a caret of one view stays inside a cluster when another view adds a combining mark next to it, so that
/// the next key splits the cluster.
#[test]
fn a_caret_inside_a_cluster_after_a_change_goes_to_its_start() {
    let mut document = Document::new("ex");
    let version = document.version();
    edit(&mut document, 1..1, "\u{301}");
    let patches = document.patches_since(version).unwrap();
    let moved = follow_changes(&caret(1), Some(&patches), &document.snapshot());
    assert_eq!(moved, caret(0));
}

/// The cells of `text` from column 0, counted without an index.
fn cells(text: &str) -> u32 {
    text.graphemes(true)
        .fold(0, |column, cluster| column + cluster_width(cluster, column))
}

/// Text of a line from `parts` pieces. A combining accent after "e" makes one cluster, also when an edit joins
/// them across two pieces of the index. A single regional indicator changes the pairs of all flags after it.
fn line_text(parts: Range<usize>) -> impl Strategy<Value = String> {
    let part = prop::sample::select(vec![
        "a", "ab", "\t", "e", "\u{301}", "日", "😀", "x\t", "🇯🇵", "🇯",
    ]);
    prop::collection::vec(part, parts).prop_map(|parts| parts.concat())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, failure_persistence: None, ..ProptestConfig::default() })]

    /// Mistakes in the index of a long line: a piece that ends inside a cluster, also after a long ASCII run;
    /// cells of a piece that do not depend on the column where the piece starts, so that a tab is wrong; an edit
    /// that moves the pieces after it by a wrong length, or that is not counted again with its neighbours; an edit
    /// in a run of flags after which a later piece starts inside a flag.
    #[test]
    fn the_index_of_a_long_line_counts_like_the_whole_text(
        ascii in 4093..4097usize,
        flags in 500..1100usize,
        text in line_text(2000..3000),
        edits in prop::collection::vec(
            (any::<Index>(), 0..20usize, line_text(0..4), any::<Index>()),
            1..8,
        ),
    ) {
        let flags = "🇯🇵".repeat(flags);
        let mut document = Document::new(&format!("{}e\u{301}{flags}{text}\nend", "a".repeat(ascii)));
        let columns = Columns::default();
        // The index exists before the edits, so that the edits change it and do not build it again.
        columns.line_width(&document.snapshot(), 0);
        for (at, len, insert, probe) in edits {
            let snapshot = document.snapshot();
            let line = snapshot.line_range(0);
            let start = snapshot.clip(line.start + at.index(line.len()));
            let end = snapshot.clip((start + len).min(line.end));
            let patch = edit(&mut document, start..end, &insert);
            let snapshot = document.snapshot();
            columns.update(&patch, Some(&snapshot));

            let line = snapshot.line_range(0);
            let text = snapshot.text(line.clone()).into_owned();
            prop_assert_eq!(columns.line_width(&snapshot, 0), cells(&text));
            // A boundary in the next three pieces after the edit, where an edit can break the index.
            let target = start - line.start + probe.index(3 * 4096);
            let boundary = text.grapheme_indices(true).map(|(offset, _)| offset).find(|&offset| offset >= target);
            let boundary = boundary.unwrap_or(text.len());
            let column = columns.column(&snapshot, line.start + boundary);
            prop_assert_eq!(column, cells(&text[..boundary]));
            prop_assert_eq!(columns.offset(&snapshot, 0, column), line.start + boundary);
        }
    }
}

/// Mistakes: a key typed in a string or at the end of a comment shows as plain text until the next parse ends.
#[test]
fn typed_text_keeps_the_colour_around_it_before_the_parse() {
    let text = "let s = \"abc\"; // note\n";
    let mut document = Document::new(text);
    let syntax = Parser::new(Language::Rust).parse(&document.snapshot(), &[]);
    let version = document.version();
    // After "a" in the string, and after "note" (the old line break moves by the first key).
    let in_string = 10;
    let comment_end = text.len();
    edit(&mut document, in_string..in_string, "X");
    edit(&mut document, comment_end..comment_end, "Y");
    let snapshot = document.snapshot();
    let patches = document.patches_since(version).unwrap();
    let spans = moved_highlights(&syntax, &patches, &snapshot, 0..snapshot.len());
    let kind_at = |offset: usize| {
        spans
            .iter()
            .find(|(span, _)| span.contains(&offset))
            .map(|(_, kind)| *kind)
    };
    assert_eq!(kind_at(in_string), Some(Highlight::String));
    assert_eq!(kind_at(comment_end), Some(Highlight::Comment));
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Mistakes in the old highlights before a parse ends: a part of the visible range that goes back to other old
    /// text, so that colours move by some bytes; a query that reads text that a hunk replaced, so that after a large
    /// deletion a frame is as slow as the deleted text is long.
    #[test]
    fn unchanged_parts_have_the_same_text_before_the_changes(
        text in "[ab\n]{0,60}",
        changes in prop::collection::vec(
            (any::<Index>(), 0..6usize, "[cd\n]{0,4}", any::<Index>(), 0..6usize, "[cd\n]{0,4}"),
            1..6,
        ),
        ends in (any::<Index>(), any::<Index>()),
    ) {
        let mut document = Document::new(&text);
        let old = document.snapshot();
        // Two edits in each transaction, one in each half, so that a patch has more than one hunk.
        for (first, first_len, first_text, second, second_len, second_text) in changes {
            let len = document.snapshot().len();
            let half = len / 2;
            let first = first.index(half + 1);
            let second = half + second.index(len - half + 1);
            let edits = vec![
                Edit { range: first..(first + first_len).min(half), text: first_text },
                Edit { range: second..(second + second_len).min(len), text: second_text },
            ];
            document.apply(edits, StepId::new(), None);
        }
        let snapshot = document.snapshot();
        let patches = document.patches_since(old.version()).unwrap();
        let (a, b) = (ends.0.index(snapshot.len() + 1), ends.1.index(snapshot.len() + 1));
        let range = a.min(b)..a.max(b);
        let mut end = range.start;
        for (now, at) in unchanged(range.clone(), &patches) {
            prop_assert!(end <= now.start && now.end <= range.end, "{now:?} is not in order in {range:?}");
            prop_assert_eq!(snapshot.text(now.clone()), old.text(at..at + now.len()));
            end = now.end;
        }
    }
}
