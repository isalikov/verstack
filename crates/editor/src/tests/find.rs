//! Find and Replace: `docs/specs/editing.md`, section 1.

use verstack_text::Query;

use super::*;

#[derive(Clone, Copy, Debug)]
enum Step {
    /// Opens the bar with this text, with In Selection or not.
    Open(&'static str, bool),
    Find(&'static str),
    Regex(&'static str),
    Next,
    Previous,
    Replace(&'static str),
    ReplaceAll(&'static str),
    /// A reload from disk inserts text at an offset, as an edit in another view does.
    Reload(usize, &'static str),
    ReadOnly,
    /// The work in the background ends and its results come.
    Park,
    Counter(&'static str),
}

fn query(text: &str, regex: bool) -> Query {
    Query {
        text: text.into(),
        regex,
        match_case: true,
        words: false,
    }
}

fn reload(editor: &Entity<Editor>, at: usize, text: &str, cx: &mut VisualTestContext) {
    editor.update(cx, |editor, cx| {
        editor.buffer.update(cx, |buffer, cx| {
            let version = buffer.document().version();
            let edits = vec![Edit {
                range: at..at,
                text: text.into(),
            }];
            assert!(buffer.reload(version, edits, cx));
        })
    });
}

fn counter(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    editor.read_with(cx, |editor, cx| editor.find_state(cx).counter)
}

fn run_steps(editor: &Entity<Editor>, steps: &[Step], cx: &mut VisualTestContext) {
    for &step in steps {
        match step {
            Step::Park => cx.run_until_parked(),
            Step::Counter(expected) => assert_eq!(counter(editor, cx), expected, "{steps:?}"),
            Step::Reload(at, text) => reload(editor, at, text, cx),
            step => editor.update(cx, |editor, cx| match step {
                Step::Open(text, in_selection) => {
                    editor.open_find(query(text, false), in_selection, String::new(), cx)
                }
                Step::Find(text) => editor.set_find_query(query(text, false), cx),
                Step::Regex(text) => editor.set_find_query(query(text, true), cx),
                Step::Next => editor.find_next(None, cx),
                Step::Previous => editor.find_previous(None, cx),
                Step::Replace(text) => {
                    editor.set_replacement(text.into(), cx);
                    editor.replace(cx);
                }
                Step::ReplaceAll(text) => {
                    editor.set_replacement(text.into(), cx);
                    editor.replace_all(cx);
                }
                Step::ReadOnly => editor
                    .buffer
                    .update(cx, |buffer, cx| buffer.set_read_only(true, cx)),
                _ => unreachable!(),
            }),
        }
    }
}

/// Mistakes: an empty field searches; the search does not start at the origin, or does not wrap; a result of an
/// old search text selects; the current match and the counter do not follow an edit; Replace replaces its own new
/// text again; a result of an old version replaces; a read-only file changes; text inserted at an edge of the scope
/// of In Selection stays outside it; an empty match at the origin is skipped when the list ends at the limit.
#[test]
fn find_selects_and_replaces_only_from_a_result_of_the_current_text() {
    use Step::*;
    let cases: &[(&str, &[Step], &str, &str)] = &[
        ("ab|c", &[Open("", false), Park, Next, Park], "ab|c", ""),
        (
            "one |two one",
            &[
                Open("one", false),
                Park,
                Counter("2/2"),
                Next,
                Counter("1/2"),
                Previous,
            ],
            "one two «one»",
            "2/2",
        ),
        (
            "|one two",
            &[Open("o", false), Find("tw"), Find("two"), Park],
            "one «two»",
            "1/1",
        ),
        (
            "|a a a",
            &[
                Open("a", false),
                Park,
                Next,
                Reload(0, "a "),
                Counter("2/3"),
                Park,
                Counter("3/4"),
                Next,
            ],
            "a a a «a»",
            "4/4",
        ),
        (
            "|a b a",
            &[Open("a", false), Park, Replace("aa"), Park],
            "aa b «a»",
            "3/3",
        ),
        (
            "|a b",
            &[
                Open("a", false),
                Park,
                ReplaceAll("c"),
                Reload(0, "a "),
                Park,
            ],
            "c |c b",
            "2 replaced",
        ),
        (
            "|a a",
            &[
                ReadOnly,
                Open("a", false),
                Park,
                ReplaceAll("b"),
                Replace("b"),
                Park,
            ],
            "«a» a",
            "1/2",
        ),
        (
            "a «a a» a",
            &[
                Open("a", true),
                Park,
                Reload(2, "a"),
                Reload(6, "a"),
                ReplaceAll("b"),
                Park,
            ],
            "a b|b bb a",
            "4 replaced",
        ),
    ];
    for &(text, steps, expected, expected_counter) in cases {
        let mut app = TestAppContext::single();
        let (editor, cx) = open(&mut app, text);
        run_steps(&editor, steps, cx);
        cx.run_until_parked();
        assert_eq!(shown(&editor, cx), expected, "{text:?} {steps:?}");
        assert_eq!(counter(&editor, cx), expected_counter, "{text:?} {steps:?}");
    }

    // `b*` has an empty match at each offset, so the list ends far before the origin.
    // Lines of 100 bytes, so that a frame does not lay out one long line.
    let text = format!("{}\n", "a".repeat(99)).repeat(1_001);
    let mut app = TestAppContext::single();
    let (editor, cx) = open(
        &mut app,
        &format!("{}|{}", &text[..100_005], &text[100_005..]),
    );
    let caret_at = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            let primary = editor.selections.primary();
            primary.tail.min(primary.caret)..primary.tail.max(primary.caret)
        })
    };
    run_steps(&editor, &[Open("x", false), Regex("b*"), Park], cx);
    assert_eq!(caret_at(&editor, cx), 100_005..100_005);
    assert_eq!(counter(&editor, cx), "100000+ results");
    run_steps(&editor, &[Next, Park], cx);
    assert_eq!(caret_at(&editor, cx), 100_006..100_006);
    run_steps(&editor, &[Previous, Park], cx);
    assert_eq!(caret_at(&editor, cx), 100_005..100_005);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    /// Mistakes: Replace All loses or doubles text, replaces outside the scope of In Selection, replaces from a
    /// result of the text before an edit, makes more than one undo step, or the scope does not move with an edit.
    #[test]
    fn replace_all_gives_the_text_of_a_model(
        text in "[abА\n]{0,30}",
        find in "[abА]{1,2}",
        replace in "[abА]{0,3}",
        scope in prop::option::of((any::<Index>(), any::<Index>())),
        inserted in prop::option::of((0..3u8, any::<Index>())),
    ) {
        let boundary = |index: &Index, text: &str| {
            let ends: Vec<_> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
            ends[index.index(ends.len())]
        };
        let selected = scope.as_ref().map(|(a, b)| {
            let (a, b) = (boundary(a, &text), boundary(b, &text));
            a.min(b)..a.max(b)
        });
        let selection = selected.clone().unwrap_or(0..0);
        let selections = Selections::new(
            vec![Selection { tail: selection.start, caret: selection.end, goal: None }],
            0,
        );
        let mut app = TestAppContext::single();
        let (editor, cx) = open_in(&mut app, (Document::new(&text), selections), None);
        editor.update(cx, |editor, cx| {
            editor.open_find(query(&find, false), selected.is_some(), replace.clone(), cx)
        });
        cx.run_until_parked();
        editor.update(cx, |editor, cx| editor.replace_all(cx));

        // The edit comes before the result, so Replace All must wait and search the new text. It inserts a match,
        // most often at an edge of the scope, where most mistakes are.
        let (mut before, mut scope) = (text.clone(), selected.unwrap_or(0..text.len()));
        if let Some((edge, index)) = &inserted {
            let inserted = &find;
            let at = match edge {
                0 => scope.start,
                1 => scope.end,
                _ => boundary(index, &text),
            };
            reload(&editor, at, inserted, cx);
            before.insert_str(at, inserted);
            let moved = |offset: usize, inside: bool| {
                if at < offset || at == offset && inside { offset + inserted.len() } else { offset }
            };
            scope = moved(scope.start, false)..moved(scope.end, true);
        }
        cx.run_until_parked();

        let count = before[scope.clone()].matches(find.as_str()).count();
        let expected = format!(
            "{}{}{}",
            &before[..scope.start],
            before[scope.clone()].replace(find.as_str(), &replace),
            &before[scope.end..],
        );
        let now = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, cx| all_text(&editor.buffer.read(cx).snapshot()))
        };
        prop_assert_eq!(now(cx), expected);
        if count > 0 {
            prop_assert_eq!(counter(&editor, cx), format!("{count} replaced"));
            cx.dispatch_action(actions::Undo);
            prop_assert_eq!(now(cx), before);
        }
    }
}
