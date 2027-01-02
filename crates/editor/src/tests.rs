use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    AppContext as _, Entity, EntityInputHandler as _, Focusable as _, Hsla, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, PlatformInput, TestAppContext, VisualTestContext, font, point,
    px,
};
use proptest::{prelude::*, sample::Index};
use unicode_segmentation::UnicodeSegmentation;
use verstack_language::{Diagnostic, DiagnosticId, Edited, Severity};
use verstack_syntax::{Highlight, Language, Parser};
use verstack_text::{Document, Edit, Patch, Selection, Selections, Snapshot, StepId};

use crate::{
    Buffer, Editor, EditorStyle, actions,
    buffer::{Change, moved_highlights, unchanged},
    clipboard::{self, Clip},
    columns::{Columns, cluster_width},
    commands::{self, Code, EditKind, Grouping, Transaction},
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
        let (transaction, joins) =
            commands::backspace(&document.snapshot(), Code::default(), &selections);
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
        let (transaction, _) = commands::backspace(&snapshot, Code::default(), &caret(text.len()));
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

/// Space below the last line. Mistakes: the last line cannot come up to the top edge, a text that fits into the view
/// scrolls, or ⌘End scrolls into the space, so the caret is not at the bottom edge as before.
#[test]
fn the_last_line_can_scroll_to_the_top_but_text_end_keeps_it_at_the_bottom() {
    const LINE: f32 = 20.;
    let mut scroll = Scroll::default();
    let long = Document::new(&"line\n".repeat(99)).snapshot();
    scroll.set_y(f64::MAX, &long, LINE, 200.);
    assert_eq!((scroll.top_line(&long), scroll.top_offset), (99, 0.));
    let short = Document::new(&"line\n".repeat(9)).snapshot();
    scroll.set_y(f64::MAX, &short, LINE, 200.);
    assert_eq!(scroll.y(&short, LINE), 0.);

    let mut app = TestAppContext::single();
    let (editor, cx) = open(&mut app, &format!("|{}", "line\n".repeat(300)));
    cx.dispatch_action(actions::TextEnd);
    cx.run_until_parked();
    let frame = editor.read_with(cx, |editor, _| editor.frame.clone().expect("a frame"));
    let bottom = frame.line_top(300) + frame.line_height;
    assert!(
        (f32::from(bottom) - f32::from(frame.text_bounds.bottom())).abs() < 0.5,
        "{bottom:?} {:?}",
        frame.text_bounds
    );
}

fn problem(range: Range<usize>, severity: Severity, unused: bool) -> Diagnostic {
    Diagnostic {
        range,
        severity,
        unused,
        deprecated: false,
        message: "".into(),
        full_text: None,
        code: None,
        related: Arc::new([]),
        id: DiagnosticId(0),
    }
}

/// Section 8 of `docs/specs/diagnostics.md`. Mistakes: a set made for an older text shows at the old places, text
/// typed at the edge of a problem joins it, a problem whose text is deleted stays as a wave of zero width, or a set
/// for a version that this document never had panics or shows.
#[test]
fn problems_move_with_the_text() {
    let mut app = TestAppContext::single();
    let (editor, cx) = open(&mut app, "|let a = b;\n");
    let buffer = editor.read_with(cx, |editor, _| editor.buffer.clone());
    let version = buffer.read_with(cx, |buffer, _| buffer.document().version());
    let type_at = |offset: usize, text: &str, cx: &mut VisualTestContext| {
        editor.update(cx, |editor, _| editor.selections = caret(offset));
        cx.simulate_input(text);
    };
    let ranges = |cx: &mut VisualTestContext| {
        buffer.read_with(cx, |buffer, _| {
            let sets = buffer.problems().iter();
            sets.flat_map(|set| set.touching(0..usize::MAX))
                .map(|(range, _)| (range.start, range.end))
                .collect::<Vec<_>>()
        })
    };

    type_at(0, "x", cx);
    let items: Arc<[Diagnostic]> = Arc::new([
        problem(4..5, Severity::Error, false),
        problem(8..9, Severity::Warning, false),
    ]);
    buffer.update(cx, |buffer, cx| {
        buffer.set_diagnostics("ra", version, items, cx)
    });
    assert_eq!(ranges(cx), [(5, 6), (9, 10)]);

    type_at(6, "y", cx);
    type_at(5, "z", cx);
    assert_eq!(ranges(cx), [(6, 7), (11, 12)]);

    editor.update(cx, |editor, _| {
        editor.selections = Selections::new(
            vec![Selection {
                tail: 10,
                caret: 12,
                goal: None,
            }],
            0,
        )
    });
    cx.dispatch_action(actions::Backspace);
    assert_eq!(ranges(cx), [(6, 7)]);

    let mut other = Document::new("");
    for _ in 0..10 {
        edit(&mut other, 0..0, "a");
    }
    let items: Arc<[Diagnostic]> = Arc::new([problem(0..1, Severity::Error, false)]);
    buffer.update(cx, |buffer, cx| {
        buffer.set_diagnostics("ra", other.version(), items, cx)
    });
    assert!(ranges(cx).is_empty());
}

/// Section 4 of `docs/specs/diagnostics.md`. Mistakes: F2 visits a lower kind while the file has a higher one, stops
/// at inactive code, stops two times at one place, does not go around the end, or ⇧F2 does not go back.
#[test]
fn next_highlighted_error_visits_the_highest_kind_around_the_file() {
    let text = "let _b: i32 = \"x\"; let _c: bool = 1; let d = 0;\n";
    let mut app = TestAppContext::single();
    let (editor, cx) = open(&mut app, &format!("|{text}"));
    let buffer = editor.read_with(cx, |editor, _| editor.buffer.clone());
    let at = |part: &str| text.find(part).expect("in the text");
    let set = |items: Vec<Diagnostic>, cx: &mut VisualTestContext| {
        buffer.update(cx, |buffer, cx| {
            let version = buffer.document().version();
            buffer.set_diagnostics("ra", version, items.into(), cx)
        });
    };
    let press = |forward: bool, cx: &mut VisualTestContext| {
        if forward {
            cx.dispatch_action(actions::NextHighlightedError);
        } else {
            cx.dispatch_action(actions::PreviousHighlightedError);
        }
        editor.read_with(cx, |editor, _| editor.selections.primary().caret)
    };
    let (x, one, d) = (at("\"x\""), at("1;"), at("d ="));
    set(
        vec![
            problem(0..3, Severity::WeakWarning, true),
            problem(x..x + 3, Severity::Error, false),
            problem(x..x + 1, Severity::Error, false),
            problem(one..one + 1, Severity::Error, false),
            problem(d..d + 1, Severity::Warning, false),
        ],
        cx,
    );
    assert_eq!(press(true, cx), x);
    assert_eq!(press(true, cx), one);
    assert_eq!(press(true, cx), x);
    assert_eq!(press(false, cx), one);
    assert_eq!(press(false, cx), x);

    set(
        vec![
            problem(0..3, Severity::WeakWarning, true),
            problem(d..d + 1, Severity::Warning, false),
        ],
        cx,
    );
    assert_eq!(press(true, cx), d);
    set(vec![problem(0..3, Severity::WeakWarning, true)], cx);
    assert_eq!(press(true, cx), d);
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
    let syntax = Parser::new(Language::Rust)
        .parse(&document.snapshot(), &[])
        .unwrap();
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

/// A text with carets: `|` is a caret, `«` the tail and `»` the caret of a selection.
fn marked(text: &str) -> (Document, Selections) {
    marked_with(text, '|')
}

/// [`marked`] with another character for a caret, for code with `|` in it.
fn marked_with(text: &str, caret: char) -> (Document, Selections) {
    let (mut plain, mut list, mut open) = (String::new(), Vec::new(), None);
    for c in text.chars() {
        let offset = plain.len();
        match (c, open) {
            (c, _) if c == caret => list.push(Selection {
                tail: offset,
                caret: offset,
                goal: None,
            }),
            ('«' | '»', None) => open = Some((c, offset)),
            ('«' | '»', Some((first, start))) => {
                let (tail, caret) = if first == '«' {
                    (start, offset)
                } else {
                    (offset, start)
                };
                list.push(Selection {
                    tail,
                    caret,
                    goal: None,
                });
                open = None;
            }
            _ => plain.push(c),
        }
    }
    (Document::new(&plain), Selections::new(list, 0))
}

/// The reverse of [`marked`].
fn show(snapshot: &Snapshot, selections: &Selections) -> String {
    show_composition(snapshot, selections, None, '|')
}

/// [`show`], with `[` and `]` around the marked text of a composition, and `caret` for a caret.
fn show_composition(
    snapshot: &Snapshot,
    selections: &Selections,
    composition: Option<Range<usize>>,
    caret: char,
) -> String {
    let mut marks = Vec::new();
    if let Some(composition) = composition {
        marks.push((composition.start, 0, '['));
        marks.push((composition.end, 0, ']'));
    }
    for (i, selection) in selections.all().iter().enumerate() {
        if selection.tail == selection.caret {
            marks.push((selection.caret, i + 1, caret));
        } else {
            marks.push((selection.tail, i + 1, '«'));
            marks.push((selection.caret, i + 1, '»'));
        }
    }
    marks.sort_by_key(|&(offset, i, _)| (offset, i));
    let text = all_text(snapshot);
    let mut shown = String::new();
    let mut position = 0;
    for (offset, _, mark) in marks {
        shown.push_str(&text[position..offset]);
        shown.push(mark);
        position = offset;
    }
    shown + &text[position..]
}

/// Runs a command on a marked text and shows the result.
fn run(text: &str, command: impl Fn(&Snapshot, &Selections) -> Transaction) -> String {
    let (mut document, selections) = marked(text);
    let transaction = command(&document.snapshot(), &selections);
    document.apply(transaction.edits, StepId::new(), None);
    show(&document.snapshot(), &transaction.after)
}

/// Mistakes: the indent of the line is lost, or tabs in it become spaces; no extra unit after an opening bracket,
/// or spaces after an indent of tabs; `}` stays on the caret line; the whitespace after the caret stays, or goes
/// also in the indent, so that the line loses a part of its indent; an Enter in a selection takes the indent from
/// the wrong place.
#[test]
fn enter_keeps_the_indent_and_opens_brackets() {
    let cases = [
        ("    foo|", "    foo\n    |"),
        ("fn f() {|", "fn f() {\n    |"),
        ("fn f() {|}", "fn f() {\n    |\n}"),
        ("    if x {  |  }", "    if x {  \n        |\n    }"),
        ("call(|", "call(\n    |"),
        ("\tfoo|", "\tfoo\n\t|"),
        ("\tif x {|}", "\tif x {\n\t\t|\n\t}"),
        ("foo|   bar", "foo\n|bar"),
        ("  |  foo", "  \n  |  foo"),
        ("|    foo", "\n|    foo"),
        ("    a«bc»d", "    a\n    |d"),
        ("a|\nb {|", "a\n|\nb {\n    |"),
    ];
    for (text, expected) in cases {
        assert_eq!(run(text, commands::enter), expected, "{text:?}");
    }
}

/// Mistakes: the last line of a selection that ends at column 0 is indented; the spaces to a stop are counted in
/// bytes, so a tab or a wide character before the caret breaks the stop; a second caret on the line misses its
/// stop, also after a tab that the first one made wider; a selection of only whitespace indents lines; spaces
/// replace a selected line break; an empty line gets an indent; a selection that starts at a line start loses the
/// new indent; the end of a selection takes the indent of the next line, so that two selections join; spaces go
/// after an indent of tabs or at column 0 before a tab, or a tab at a line start; the carets do not move by the
/// length of the unit of their line; unindent removes more than one unit, or a part of a tab.
#[test]
fn tab_and_unindent_use_indent_stops() {
    let tab = |snapshot: &Snapshot, selections: &Selections| {
        commands::tab(snapshot, &Columns::default(), Code::default(), selections)
    };
    let unindent = |snapshot: &Snapshot, selections: &Selections| {
        commands::unindent(snapshot, Code::default(), selections)
    };
    let cases = [
        ("ab|c", "ab  |c"),
        ("\t|x", "\t\t|x"),
        ("\tab|", "\tab  |"),
        ("日|", "日  |"),
        ("a|b|", "a   |b   |"),
        ("a|\tb|", "a   |\tb   |"),
        ("«  »x", "    |x"),
        ("foo«\n    »bar", "    foo«\n        »bar"),
        ("a\n«\n»b", "a\n«\n»b"),
        ("«a\nb\n»c", "«    a\n    b\n»c"),
        ("«a\n»«b\n»c\n", "«    a\n»«    b\n»c\n"),
        ("x«a\nb»", "    x«a\n    b»"),
        ("«\ta\n  b»", "«\t\ta\n      b»"),
        ("|\tfoo", "\t|\tfoo"),
    ];
    for (text, expected) in cases {
        assert_eq!(run(text, tab), expected, "tab {text:?}");
    }
    let cases = [
        ("      |x", "  |x"),
        ("\t\t|x", "\t|x"),
        ("  \tx|", "x|"),
        ("«    a\n  b\n»c", "«a\nb\n»c"),
    ];
    for (text, expected) in cases {
        assert_eq!(run(text, unindent), expected, "unindent {text:?}");
    }
}

/// Mistakes: Backspace goes to an indent stop also after a tab or text; ⌥⌦ in whitespace deletes the next word
/// too; ⌥⌫ and ⌥⌦ do not join lines at a line edge.
#[test]
fn deletions_go_to_indent_stops_and_word_edges() {
    let backspace = |snapshot: &Snapshot, selections: &Selections| {
        commands::backspace(snapshot, Code::default(), selections).0
    };
    let word_start = |snapshot: &Snapshot, selections: &Selections| {
        commands::delete_to_word_start(snapshot, selections).0
    };
    type Command<'a> = &'a dyn Fn(&Snapshot, &Selections) -> Transaction;
    let cases: [(&str, Command, &str); 10] = [
        ("      |x", &backspace, "    |x"),
        ("        |", &backspace, "    |"),
        ("  a |", &backspace, "  a|"),
        ("\t  |", &backspace, "\t |"),
        ("foo bar|", &word_start, "foo |"),
        ("a\n|b", &word_start, "a|b"),
        ("|foo bar", &commands::delete_to_word_end, "| bar"),
        ("foo|   bar", &commands::delete_to_word_end, "foo|bar"),
        ("foo|\nbar", &commands::delete_to_word_end, "foo|bar"),
        ("сло|во x", &commands::delete_to_word_end, "сло| x"),
    ];
    for (text, command, expected) in cases {
        assert_eq!(run(text, command), expected, "{text:?}");
    }
}

fn style() -> EditorStyle {
    EditorStyle {
        background: Hsla::default(),
        text: Hsla::default(),
        selection: Hsla::default(),
        current_line: Hsla::default(),
        gutter: Hsla::default(),
        line_number: Hsla::default(),
        current_line_number: Hsla::default(),
        caret: Hsla::default(),
        matching_bracket: Hsla::default(),
        scrollbar: Hsla::default(),
        minimap_box_hover: Hsla::default(),
        border: Hsla::default(),
        find_match: Hsla::default(),
        find_current: Hsla::default(),
        find_current_border: Hsla::default(),
        find_scope: Hsla::default(),
        usage_read: Hsla::default(),
        usage_write: Hsla::default(),
        usage_border: Hsla::default(),
        usage_read_mark: Hsla::default(),
        usage_write_mark: Hsla::default(),
        error: Hsla::default(),
        warning: Hsla::default(),
        weak_warning: Hsla::default(),
        link: Hsla::default(),
        highlights: HashMap::new(),
        font: font("Menlo"),
        font_size: px(13.),
        line_height: px(20.),
    }
}

/// A focused view of `text` with marks, in a new window of the GPUI test platform, which has a clipboard of its
/// own.
fn open<'a>(
    app: &'a mut TestAppContext,
    text: &str,
) -> (Entity<Editor>, &'a mut VisualTestContext) {
    open_in(app, marked(text), None)
}

fn open_in(
    app: &mut TestAppContext,
    (document, selections): (Document, Selections),
    language: Option<Language>,
) -> (Entity<Editor>, &mut VisualTestContext) {
    let (editor, cx) = app.add_window_view(|window, cx| {
        let buffer = cx.new(|cx| Buffer::new(document, language, cx));
        Editor::new(buffer, style(), window, cx)
    });
    cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.selections = selections;
            window.focus(&editor.focus_handle(cx), cx);
        });
    });
    (editor, cx)
}

fn shown(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    editor.read_with(cx, |editor, cx| {
        show(&editor.buffer.read(cx).snapshot(), &editor.selections)
    })
}

/// Mistakes: the pieces of many carets or the mark of a whole line do not survive the clipboard, so a paste puts
/// all the text at each caret or a line in at the caret; a whole line goes in at the caret, not above its line, or
/// the caret does not stay with its text; a whole line goes above a caret line also when another caret has a
/// selection; ⌘C does not select the line, ⌘X does not remove it, also the last line without a line break; ⌘C and
/// then ⌘V adds a line break to a last line without one, or a line when an empty last line joins a selection; ⌘X
/// of lines down to the last line leaves a line break; with other numbers of pieces and carets some text is lost.
#[test]
fn copy_cut_and_paste_keep_pieces_and_whole_lines() {
    #[derive(Clone, Copy, Debug)]
    enum Take {
        Copy,
        Cut,
    }
    let cases = [
        (
            "one\ntw|o\nthree",
            Take::Copy,
            "one\n«two\n»three",
            "x\nab|cd",
            "x\ntwo\nab|cd",
        ),
        (
            "one\ntw|o\nthree",
            Take::Cut,
            "one\n|three",
            "ab|cd",
            "two\nab|cd",
        ),
        ("one\ntw|o", Take::Cut, "one|", "|", "two\n|"),
        ("a\n|b\n|c", Take::Cut, "a|", "|", "b\nc\n|"),
        ("tw|o", Take::Copy, "«two»", "a«b»c", "atwo\n|c"),
        ("x|", Take::Copy, "«x»", "ab «cd» e|f", "ab x\n| ex\n|f"),
        (
            "one\ntw|o",
            Take::Copy,
            "one\n«two»",
            "one\n«two»",
            "one\ntwo|",
        ),
        ("|a\n|", Take::Copy, "«a\n»", "«a\n»", "a\n|"),
        ("a|\nb|", Take::Copy, "«a\n»«b»", "x|\ny|", "a\nx|\nb\ny|"),
        (
            "«ab» «cd» «ef»",
            Take::Copy,
            "«ab» «cd» «ef»",
            "1| 2| 3|",
            "1ab| 2cd| 3ef|",
        ),
        (
            "«ab» «cd» «ef»",
            Take::Copy,
            "«ab» «cd» «ef»",
            "1| 2|",
            "1ab\ncd\nef| 2ab\ncd\nef|",
        ),
        ("«ab»c|d", Take::Cut, "|c|d", "«x»", "ab|"),
    ];
    for (source, take, source_after, target, expected) in cases {
        let app = TestAppContext::single();
        let (mut first, mut second) = (app.clone(), app.clone());
        let (editor, cx) = open(&mut first, source);
        match take {
            Take::Copy => cx.dispatch_action(actions::Copy),
            Take::Cut => cx.dispatch_action(actions::Cut),
        }
        assert_eq!(shown(&editor, cx), source_after, "{take:?} {source:?}");
        let (editor, cx) = open(&mut second, target);
        cx.dispatch_action(actions::Paste);
        assert_eq!(shown(&editor, cx), expected, "{source:?} into {target:?}");
    }
}

/// Mistakes: CR or CRLF from another app goes into the text; text from another app, or extra data that is not
/// ours or does not fit the text, does not paste as one piece for each line.
#[test]
fn paste_reads_text_from_other_apps_by_lines() {
    let cases = [
        ("a\r\nb\rc\n", None, "|", "a\nb\nc\n|"),
        ("abc\n", None, "|", "abc\n|"),
        ("x\ny\nz\n", None, "1| 2| 3|", "1x| 2y| 3z|"),
        ("x\ny\nz", None, "1| 2|", "1x\ny\nz| 2x\ny\nz|"),
        ("x\ny\n", Some("verstack-pieces 9L"), "a|b", "ax\ny\n|b"),
        ("x\ny\n", Some("other 4L"), "a|b", "ax\ny\n|b"),
    ];
    for (text, metadata, target, expected) in cases {
        let read = Clip::read(text, metadata);
        let pasted = run(target, |snapshot, selections| {
            clipboard::paste(snapshot, Code::default(), selections, &read)
        });
        assert_eq!(pasted, expected, "{text:?} {metadata:?} into {target:?}");
    }
}

/// Mistake: a click between a change and the next frame finds its offset in the new text with the geometry of the
/// old frame, so the caret goes to a line that the person did not see at that place.
#[test]
fn a_click_before_the_next_frame_hits_the_text_that_the_frame_showed() {
    let mut app = TestAppContext::single();
    let (editor, cx) = open(&mut app, "|a\nb\nc\n");
    cx.update(|window, cx| {
        let (buffer, frame) = {
            let editor = editor.read(cx);
            (
                editor.buffer.clone(),
                editor.frame.clone().expect("a frame"),
            )
        };
        buffer.update(cx, |buffer, cx| {
            let edits = vec![Edit {
                range: 0..0,
                text: "x\n".to_owned(),
            }];
            let (before, after) = (&caret(0), &caret(2));
            let step = StepId::new();
            buffer.change(
                Change::Edit {
                    edits,
                    step,
                    before,
                    after,
                },
                cx,
            );
        });
        let position = point(
            frame.line_left(),
            frame.line_top(2) + frame.line_height / 2.,
        );
        let (modifiers, button) = (Modifiers::default(), MouseButton::Left);
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                modifiers,
                button,
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                modifiers,
                button,
                click_count: 1,
            }),
            cx,
        );
    });
    assert_eq!(shown(&editor, cx), "x\na\nb\n|c\n");
}

/// One call of the text input of the platform, in the order that macOS makes them. Ranges are UTF-16 code units.
#[derive(Clone, Debug)]
enum Input {
    /// `replace_and_mark_text_in_range`: a stage of a composition, with the range that the input method selects in
    /// the new text.
    Mark(Option<Range<usize>>, &'static str, Option<Range<usize>>),
    /// `replace_text_in_range`: a typed key, the commit of a composition, an accent or an emoji.
    Insert(Option<Range<usize>>, &'static str),
    /// `unmark_text`: GPUI ends the composition, for example at a click.
    Unmark,
    /// A second view of the document types at its caret, which is at the start of the text.
    OtherView(&'static str),
    ReadOnly,
    Left,
    Enter,
}

/// Mistakes: the stages of a composition are undo steps, or a cancel leaves an empty step; the commit or the next
/// stage goes in at the caret and not in place of the marked text, also after another view typed before it; the
/// selection in the marked text is counted in bytes or from the start of the document; the accent menu erases the
/// text after its range [I55253]; UTF-16 offsets are used as bytes, in or out; with many carets the marked text
/// goes to each caret, or the commit only to the primary one; after a command or the end of a composition by GPUI,
/// the next text replaces the old marked text [J1995]; a read-only view takes a composition.
#[test]
fn input_methods_compose_in_place_and_undo_in_one_step() {
    use Input::*;
    let cases = [
        (
            "a|b",
            vec![
                Mark(None, "n", None),
                Mark(None, "に", None),
                Mark(None, "にほn", None),
                Insert(None, "日本"),
            ],
            "a日本|b",
            "a|b",
        ),
        (
            "a|b",
            vec![Mark(None, "にほん", Some(0..2))],
            "a[«にほ»ん]b (marked 1..4)",
            "a|b",
        ),
        (
            "a|b",
            vec![Enter, Mark(None, "に", None), Mark(None, "", None)],
            "a\n|b",
            "a|b",
        ),
        (
            "a|b",
            vec![Mark(None, "´", None), Insert(None, "é")],
            "aé|b",
            "a|b",
        ),
        ("ae|b", vec![Insert(Some(1..2), "é")], "aé|b", "ae|b"),
        ("😀e|b", vec![Insert(Some(2..3), "é")], "😀é|b", "😀e|b"),
        (
            "😀|b",
            vec![Mark(None, "に", None)],
            "😀[に]|b (marked 2..3)",
            "😀|b",
        ),
        (
            "a|b",
            vec![
                Mark(None, "に", None),
                OtherView("xy"),
                Mark(None, "にほ", None),
                Insert(None, "日本"),
            ],
            "xya日本|b",
            "xyaに|b",
        ),
        (
            "a|b|c",
            vec![Mark(None, "に", None), Insert(None, "日")],
            "a日|b日|c",
            "a|b|c",
        ),
        (
            "a|b",
            vec![Mark(None, "に", None), Left, Insert(None, "x")],
            "ax|にb",
            "a|にb",
        ),
        (
            "a|b",
            vec![Mark(None, "に", None), Unmark, Insert(None, "x")],
            "aにx|b",
            "a|b",
        ),
        ("a|b", vec![ReadOnly, Mark(None, "に", None)], "a|b", "a|b"),
    ];
    for (text, inputs, expected, undone) in cases {
        let mut app = TestAppContext::single();
        let (editor, cx) = open(&mut app, text);
        let other = cx.update(|window, cx| {
            let buffer = editor.read(cx).buffer.clone();
            cx.new(|cx| Editor::new(buffer, style(), window, cx))
        });
        for input in inputs.clone() {
            match input {
                Left => cx.dispatch_action(actions::Left),
                Enter => cx.dispatch_action(actions::Enter),
                input => cx.update(|window, cx| match input {
                    Mark(range, text, selected) => editor.update(cx, |editor, cx| {
                        editor.replace_and_mark_text_in_range(range, text, selected, window, cx)
                    }),
                    Insert(range, text) => editor.update(cx, |editor, cx| {
                        editor.replace_text_in_range(range, text, window, cx)
                    }),
                    Unmark => editor.update(cx, |editor, cx| editor.unmark_text(window, cx)),
                    OtherView(text) => other.update(cx, |other, cx| {
                        other.replace_text_in_range(None, text, window, cx)
                    }),
                    ReadOnly => {
                        let buffer = editor.read(cx).buffer.clone();
                        buffer.update(cx, |buffer, cx| buffer.set_read_only(true, cx));
                    }
                    Left | Enter => unreachable!(),
                }),
            }
        }
        let composed = cx.update(|window, cx| {
            let utf16 = editor.update(cx, |editor, cx| editor.marked_text_range(window, cx));
            let editor = editor.read(cx);
            let buffer = editor.buffer.read(cx);
            let shown =
                show_composition(&buffer.snapshot(), &editor.selections, buffer.marked(), '|');
            match utf16 {
                Some(utf16) => format!("{shown} (marked {utf16:?})"),
                None => shown,
            }
        });
        assert_eq!(composed, expected, "{text:?} {inputs:?}");
        cx.dispatch_action(actions::Undo);
        assert_eq!(shown(&editor, cx), undone, "undo after {text:?} {inputs:?}");
    }
}

/// Mistake: `bounds_for_range` gives nothing for a line that the view does not show, so macOS puts the candidate
/// window in a corner of the screen.
#[test]
fn the_marked_text_has_bounds_also_outside_the_view() {
    let mut app = TestAppContext::single();
    let text = format!("{}|", "line\n".repeat(300));
    let (editor, cx) = open(&mut app, &text);
    let bounds = cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.replace_and_mark_text_in_range(None, "に", None, window, cx);
            let marked = editor.marked_text_range(window, cx).expect("a composition");
            editor.bounds_for_range(marked, Default::default(), window, cx)
        })
    });
    let frame = editor.read_with(cx, |editor, _| editor.frame.clone().expect("a frame"));
    let bounds = bounds.expect("bounds of the marked text");
    assert!(bounds.top() > frame.text_bounds.bottom(), "{bounds:?}");
}

/// Mistakes: undo, redo or a reload emits no event, a transaction that changes nothing emits one, or the snapshot
/// before is taken after the change. A language server then has another text than the document.
#[test]
fn each_transaction_emits_its_text_before_and_after() {
    let mut app = TestAppContext::single();
    let buffer = app.new(|cx| Buffer::new(Document::new("ab\n"), None, cx));
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = app.update(|cx| {
        let events = events.clone();
        cx.subscribe(&buffer, move |_, edited: &Edited, _| {
            events.borrow_mut().push(edited.clone());
        })
    });
    let selections = caret(0);
    buffer.update(&mut app, |buffer, cx| {
        let edit = |range, text: &str| Change::Edit {
            edits: vec![Edit {
                range,
                text: text.to_owned(),
            }],
            step: StepId::new(),
            before: &selections,
            after: &selections,
        };
        buffer.change(edit(1..1, "x"), cx);
        buffer.change(edit(0..0, ""), cx);
        buffer.change(Change::Undo, cx);
        buffer.change(Change::Redo, cx);
        let edits = vec![Edit {
            range: 0..1,
            text: "c".to_owned(),
        }];
        buffer.reload(buffer.snapshot().version(), edits, cx);
    });
    let events = events.borrow();
    let texts: Vec<_> = events
        .iter()
        .map(|edited| {
            assert_eq!(edited.patch.before, edited.before.version());
            assert_eq!(edited.patch.after, edited.after.version());
            (
                all_text(&edited.before),
                all_text(&edited.after),
                edited.reload,
            )
        })
        .collect();
    let expected = [
        ("ab\n", "axb\n", false),
        ("axb\n", "ab\n", false),
        ("ab\n", "axb\n", false),
        ("axb\n", "cxb\n", true),
    ];
    assert_eq!(
        texts,
        expected.map(|(a, b, r)| (a.to_owned(), b.to_owned(), r))
    );
}

mod editing;
mod find;
mod minimap;
mod usages;
