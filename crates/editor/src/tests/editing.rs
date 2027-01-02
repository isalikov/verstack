//! The commands of `docs/specs/editing.md`, sections 2 to 6. Carets are `‸` here, because Rust code has `|`.

use verstack_syntax::Syntax;

use super::*;
use crate::{
    columns::cluster_start,
    comment, indent, lines,
    pairs::{self, Remembered},
    tags,
};

const CARET: char = '‸';

/// A Rust file with a tree of the current text, a Rust file without one, a file without a language, or a file of
/// another language with a tree of the current text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tree {
    Current,
    None,
    Plain,
    In(Language),
}

impl Tree {
    /// The language and the syntax of the text.
    fn code(self, snapshot: &Snapshot) -> (Option<Language>, Option<Syntax>) {
        let language = match self {
            Tree::Plain => None,
            Tree::In(language) => Some(language),
            Tree::Current | Tree::None => Some(Language::Rust),
        };
        let syntax = language
            .filter(|_| self != Tree::None)
            .and_then(|language| Parser::new(language).parse(snapshot, &[]));
        (language, syntax)
    }
}

type Command<'a> = &'a dyn Fn(&Snapshot, Code, &Selections) -> Option<Transaction>;

/// Runs a command on code with carets and shows the result, or `None` if the command does nothing.
fn run_code(text: &str, tree: Tree, command: Command) -> String {
    let (mut document, selections) = marked_with(text, CARET);
    let snapshot = document.snapshot();
    let (language, syntax) = tree.code(&snapshot);
    let code = Code::new(language, syntax.as_ref(), &snapshot);
    let Some(transaction) = command(&snapshot, code, &selections) else {
        return "None".to_owned();
    };
    document.apply(transaction.edits, StepId::new(), None);
    show_composition(&document.snapshot(), &transaction.after, None, CARET)
}

fn check(cases: &[(&str, Command, Tree, &str)]) {
    for &(text, command, tree, expected) in cases {
        assert_eq!(run_code(text, tree, command), expected, "{text:?} {tree:?}");
    }
}

/// Mistakes: the markers go to column 0 and not to the shared indent; a blank line in a block with code gets a marker
/// or counts for the decision; a doc comment or `////` counts wrong, so ⌘/ twice does not give the line back; the
/// caret moves down with the length of the marker added, or by bytes and not cells, or leaves the last line; an empty
/// line gets no indent; two carets on one line comment it twice; a file without a language gets `//`; JSON, which
/// has no comments, gets a marker; TOML gets `//`.
#[test]
fn comment_decides_once_and_keeps_the_code_indent() {
    let toggle = |snapshot: &Snapshot, code: Code, selections: &Selections| {
        comment::toggle(snapshot, &Columns::default(), code, selections)
    };
    let toggle: Command = &toggle;
    check(&[
        ("    a‸b\n    cd", toggle, Tree::Plain, "None"),
        ("    a‸b\n    cd", toggle, Tree::None, "    // ab\n    c‸d"),
        ("a\nb‸", toggle, Tree::None, "a\n// b‸"),
        (
            "«    a\n\n    // b\n»c",
            toggle,
            Tree::None,
            "«    // a\n\n    // // b\n»c",
        ),
        (
            "«    // a\n\n    // // b\n»c",
            toggle,
            Tree::None,
            "«    a\n\n    // b\n»c",
        ),
        ("«  a\n    b»", toggle, Tree::None, "«  // a\n  //   b»"),
        ("«\ta\n\t\tb»", toggle, Tree::None, "«\t// a\n\t// \tb»"),
        ("/// doc‸", toggle, Tree::None, "// /// doc‸"),
        ("// /// doc‸", toggle, Tree::None, "/// doc‸"),
        ("//// x‸", toggle, Tree::None, "// x‸"),
        (
            "fn f() {\n‸\n}",
            toggle,
            Tree::Current,
            "fn f() {\n    // ‸\n}",
        ),
        ("    a\n‸\nb", toggle, Tree::None, "    a\n    // ‸\nb"),
        ("a‸b‸\nc", toggle, Tree::None, "// ab\nc‸"),
        ("日本‸x\nabcdef", toggle, Tree::None, "// 日本x\nabcd‸ef"),
        ("a‸", toggle, Tree::In(Language::Json), "None"),
        ("a‸", toggle, Tree::In(Language::Toml), "# a‸"),
    ]);
}

/// Mistakes: two carets on one line copy, delete, move or join it twice [I52386]; a copy on a last line without a
/// line break glues to it [I37578]; a move breaks a text without a final line break [I33079] or leaves the end of a
/// selection at column 0 behind; a block at the edge of the text lets the others move; Delete Line puts the caret at
/// the line start or past the text; Join Lines removes a marker without a tree [O11096] or between comments of two
/// kinds, keeps whitespace at the join, or puts a space where code has none; Start New Line cuts the line.
#[test]
fn line_commands_act_once_on_each_line() {
    let duplicate = |s: &Snapshot, _: Code, sel: &Selections| Some(lines::duplicate(s, sel));
    let delete = |s: &Snapshot, _: Code, sel: &Selections| {
        Some(lines::delete_line(s, &Columns::default(), sel))
    };
    let up = |s: &Snapshot, _: Code, sel: &Selections| lines::move_lines(s, sel, false);
    let down = |s: &Snapshot, _: Code, sel: &Selections| lines::move_lines(s, sel, true);
    let new_line =
        |s: &Snapshot, code: Code, sel: &Selections| Some(lines::start_new_line(s, code, sel));
    let join = |s: &Snapshot, code: Code, sel: &Selections| Some(lines::join_lines(s, code, sel));
    let (duplicate, delete, up, down): (Command, Command, Command, Command) =
        (&duplicate, &delete, &up, &down);
    let (new_line, join): (Command, Command) = (&new_line, &join);
    check(&[
        ("a‸b\nc", duplicate, Tree::None, "ab\na‸b\nc"),
        ("a«b»c", duplicate, Tree::None, "ab«b»c"),
        ("x\na‸b", duplicate, Tree::None, "x\nab\na‸b"),
        ("a‸b‸", duplicate, Tree::None, "ab\na‸b‸"),
        ("«a\n»b", duplicate, Tree::None, "a\n«a\n»b"),
        ("a\nb‸c\nd", delete, Tree::None, "a\nd‸"),
        ("a\nb‸", delete, Tree::None, "a‸"),
        ("on‸ly", delete, Tree::None, "‸"),
        ("a\n«b\nc»\nd", delete, Tree::None, "a\nd‸"),
        ("a\nb‸\nc", down, Tree::None, "a\nc\nb‸"),
        ("a‸\nb", up, Tree::None, "None"),
        ("a\nb‸\nc", up, Tree::None, "b‸\na\nc"),
        ("a\nb‸c‸\nd", up, Tree::None, "b‸c‸\na\nd"),
        ("«a\n»b\nc", down, Tree::None, "b\n«a\n»c"),
        ("a‸\nb\nc‸\nd", down, Tree::None, "b\na‸\nd\nc‸"),
        ("a‸\nb\nc‸", down, Tree::None, "None"),
        (
            "fn f() {\n    let ‸x = 1;\n}",
            new_line,
            Tree::Current,
            "fn f() {\n    let x = 1;\n    ‸\n}",
        ),
        ("a‸b‸", new_line, Tree::Plain, "ab\n‸"),
        ("foo(‸\n    a,", join, Tree::None, "foo(‸a,"),
        ("// one‸\n// two", join, Tree::Current, "// one‸ two"),
        ("// one‸\n// two", join, Tree::None, "// one‸ // two"),
        ("#123 and‸\n#456", join, Tree::Plain, "#123 and‸ #456"),
        ("/// a‸\n// b", join, Tree::Current, "/// a‸ // b"),
        ("a‸  \n   b", join, Tree::None, "a‸ b"),
        ("  ‸\n  b", join, Tree::None, "‸  b"),
        ("a‸\n)", join, Tree::None, "a‸)"),
        ("«a\nb\nc»", join, Tree::None, "a b‸ c"),
        ("a‸\nb‸\nc", join, Tree::None, "a‸ b‸ c"),
        ("a‸", join, Tree::None, "a‸"),
        ("日‸\n本", join, Tree::None, "日‸本"),
    ]);
}

/// Mistakes: ⏎ uses the indent of stage 1 with a current tree, or the indent of the tree without one; whitespace in
/// a string goes or comes; a comment does not go on after ⏎ in its text or at the end of a doc comment; `()` does
/// not open like `{}`; a typed closer stays at its indent; ⌫ on a blank line does not go back to the indent, or
/// does not remove the line at it; a JSON line after a value without a comma goes deeper, as a Rust continuation; a
/// TOML line outside brackets loses its indent.
#[test]
fn enter_closers_and_backspace_take_the_indent_from_the_tree() {
    let enter = |s: &Snapshot, code: Code, sel: &Selections| Some(indent::enter(s, code, sel));
    let backspace =
        |s: &Snapshot, code: Code, sel: &Selections| Some(commands::backspace(s, code, sel).0);
    let close = |s: &Snapshot, code: Code, sel: &Selections| {
        pairs::type_char(s, code, &Remembered::default(), sel, '}', None)
            .map(|typed| typed.transaction)
    };
    let (enter, backspace, close): (Command, Command, Command) = (&enter, &backspace, &close);
    check(&[
        (
            "fn f() {\n    foo(a, ‸b)\n}",
            enter,
            Tree::Current,
            "fn f() {\n    foo(a, \n        ‸b)\n}",
        ),
        (
            "fn f() {\n    foo(a, ‸b)\n}",
            enter,
            Tree::None,
            "fn f() {\n    foo(a, \n    ‸b)\n}",
        ),
        (
            "fn f() {\n    foo(‸)\n}",
            enter,
            Tree::Current,
            "fn f() {\n    foo(\n        ‸\n    )\n}",
        ),
        (
            "fn f() {\n    foo(\n        a‸)\n}",
            enter,
            Tree::Current,
            "fn f() {\n    foo(\n        a\n    ‸)\n}",
        ),
        (
            "fn f() {\n    let v = items‸\n}",
            enter,
            Tree::Current,
            "fn f() {\n    let v = items\n        ‸\n}",
        ),
        (
            "fn f() {\n    let v = items\n        .collect();‸\n}",
            enter,
            Tree::Current,
            "fn f() {\n    let v = items\n        .collect();\n    ‸\n}",
        ),
        (
            "let s = \"a‸  b\";",
            enter,
            Tree::Current,
            "let s = \"a\n‸  b\";",
        ),
        (
            "    // one‸ two",
            enter,
            Tree::Current,
            "    // one\n    // ‸two",
        ),
        ("/// doc‸", enter, Tree::Current, "/// doc\n/// ‸"),
        (
            "fn f() {} // note‸",
            enter,
            Tree::Current,
            "fn f() {} // note\n‸",
        ),
        (
            "fn f() {\n    if x {\n        a();\n        ‸",
            close,
            Tree::Current,
            "fn f() {\n    if x {\n        a();\n    }‸",
        ),
        (
            "fn f() {\n    a();\n        ‸\n}",
            backspace,
            Tree::Current,
            "fn f() {\n    a();\n    ‸\n}",
        ),
        (
            "fn f() {\n    a();\n    ‸\n}",
            backspace,
            Tree::Current,
            "fn f() {\n    a();‸\n}",
        ),
        (
            "fn f() {\n    a();\n    ‸\n}",
            backspace,
            Tree::None,
            "fn f() {\n    a();\n‸\n}",
        ),
        (
            "{\n  \"a\": 1‸\n}",
            enter,
            Tree::In(Language::Json),
            "{\n  \"a\": 1\n  ‸\n}",
        ),
        ("  a = 1‸", enter, Tree::In(Language::Toml), "  a = 1\n  ‸"),
    ]);
}

/// Mistakes: a bracket pairs before a word, or not in a file without a tree; a quote pairs in a string, after a
/// word, without a tree or in a file without a language; a lifetime gets a second `'` [O5105]; a string prefix
/// stops a pair; a surround loses the selection; ⌫ in an empty pair leaves the closer [O14140]; a closer typed above
/// an inserted one needs a tree, or two carets on that blank line give edits that overlap; the highlight takes
/// a bracket in a string or without a tree, or the opener after the caret wins over the closer before it; `'` in
/// TOML follows the rule for lifetimes; Markdown pairs a quote in prose, or does not surround with `*`; the `]` of a
/// TOML table header, which comes before the pairs of the table, has no match.
#[test]
fn pairs_follow_the_next_character_and_the_context() {
    let typed = |c: char| {
        move |s: &Snapshot, code: Code, sel: &Selections| {
            pairs::type_char(s, code, &Remembered::default(), sel, c, None)
                .map(|typed| typed.transaction)
        }
    };
    let (open, quote, apostrophe, star) = (typed('('), typed('"'), typed('\''), typed('*'));
    let backspace =
        |s: &Snapshot, code: Code, sel: &Selections| Some(commands::backspace(s, code, sel).0);
    // Each `}` counts as inserted by the view.
    let close_inserted = |s: &Snapshot, code: Code, sel: &Selections| {
        let mut remembered = Remembered::default();
        remembered.add(
            s.text(0..s.len())
                .match_indices('}')
                .map(|(at, _)| (0, at))
                .collect(),
        );
        pairs::type_char(s, code, &remembered, sel, '}', None).map(|typed| typed.transaction)
    };
    let (open, quote, apostrophe, star, backspace, close_inserted): (
        Command,
        Command,
        Command,
        Command,
        Command,
        Command,
    ) = (
        &open,
        &quote,
        &apostrophe,
        &star,
        &backspace,
        &close_inserted,
    );
    check(&[
        ("f‸", open, Tree::None, "f(‸)"),
        ("‸word", open, Tree::None, "(‸word"),
        ("f‸", open, Tree::Plain, "None"),
        (
            "let s = \"ab‸ c\";",
            quote,
            Tree::Current,
            "let s = \"ab\"‸ c\";",
        ),
        ("x = ‸", quote, Tree::Current, "x = \"‸\""),
        ("x = ‸", quote, Tree::None, "x = \"‸"),
        ("x = r‸", quote, Tree::Current, "x = r\"‸\""),
        ("x = a‸", quote, Tree::Current, "x = a\"‸"),
        ("fn f<‸", apostrophe, Tree::Current, "fn f<'‸"),
        (
            "fn f<'a>(x: &‸",
            apostrophe,
            Tree::Current,
            "fn f<'a>(x: &'‸",
        ),
        ("c == ‸", apostrophe, Tree::Current, "c == '‸'"),
        ("«name»", quote, Tree::None, "\"«name»\""),
        ("(‸)", backspace, Tree::None, "‸"),
        ("\"‸\"", backspace, Tree::None, "‸"),
        ("(‸)", backspace, Tree::Plain, "‸)"),
        ("{\n    ‸\n}", close_inserted, Tree::None, "{\n}‸"),
        ("{\n ‸ ‸\n}", close_inserted, Tree::None, "{\n }‸ }‸\n}"),
        (
            "a = [1, ‸]",
            apostrophe,
            Tree::In(Language::Toml),
            "a = [1, '‸']",
        ),
        ("‸", quote, Tree::In(Language::Markdown), "\"‸"),
        ("«a»", star, Tree::In(Language::Markdown), "*«a»*"),
    ]);
    let matching = |text: &str, tree: Tree| {
        let (document, selections) = marked_with(text, CARET);
        let snapshot = document.snapshot();
        let (language, syntax) = tree.code(&snapshot);
        let code = Code::new(language, syntax.as_ref(), &snapshot);
        pairs::matching(&snapshot, code, selections.primary().caret)
    };
    assert_eq!(matching("fn f() {}‸", Tree::Current), Some([8, 7]));
    assert_eq!(matching("()‸()", Tree::Current), Some([1, 0]));
    assert_eq!(matching("let s = \"(}‸\";", Tree::Current), None);
    assert_eq!(matching("fn f() {}‸", Tree::None), None);
    let table = "[package]‸\na = 1\nb = 2\nc = 3\nd = 4";
    assert_eq!(matching(table, Tree::In(Language::Toml)), Some([8, 0]));
}

/// Mistakes: the new line after `key:`, after a block scalar indicator or after `- key:` does not go one unit deeper
/// than the key or the item; a comment after `key:` hides the colon; the unit is not the one of the file; `key:` in a
/// block scalar counts as a key; `- value` gives no new item, or `- key: value` gives one; ⏎ on an empty item does
/// not go to the level of the parent; the opener rule does not apply in `[]`; ⌫ after `- ` keeps the marker; ⌫ in
/// the whitespace uses the stops of 4 spaces, or the Rust rule that removes the line; ⇥ adds 4 spaces; two carets
/// differ.
#[test]
fn yaml_enter_and_backspace_follow_keys_and_items() {
    let enter = |s: &Snapshot, code: Code, sel: &Selections| Some(indent::enter(s, code, sel));
    let backspace =
        |s: &Snapshot, code: Code, sel: &Selections| Some(commands::backspace(s, code, sel).0);
    let tab = |s: &Snapshot, code: Code, sel: &Selections| {
        Some(commands::tab(s, &Columns::default(), code, sel))
    };
    let (enter, backspace, tab): (Command, Command, Command) = (&enter, &backspace, &tab);
    let yaml = Tree::In(Language::Yaml);
    check(&[
        ("on:‸", enter, yaml, "on:\n  ‸"),
        ("a: # c‸", enter, yaml, "a: # c\n  ‸"),
        ("a: b # c‸", enter, yaml, "a: b # c\n‸"),
        ("a:\n    b: c\nd:‸", enter, yaml, "a:\n    b: c\nd:\n    ‸"),
        ("run: |‸", enter, yaml, "run: |\n  ‸"),
        (
            "a:\n  run: |\n      key:‸",
            enter,
            yaml,
            "a:\n  run: |\n      key:\n      ‸",
        ),
        ("- key:‸", enter, yaml, "- key:\n    ‸"),
        ("jobs:\n  - a‸", enter, yaml, "jobs:\n  - a\n  - ‸"),
        (
            "jobs:\n  - name: a‸",
            enter,
            yaml,
            "jobs:\n  - name: a\n    ‸",
        ),
        ("jobs:\n  - a\n  - ‸", enter, yaml, "jobs:\n  - a\n‸"),
        (
            "a:\n  b:\n    - x\n    - ‸",
            enter,
            yaml,
            "a:\n  b:\n    - x\n  ‸",
        ),
        ("k: [a,‸]", enter, yaml, "k: [a,\n  ‸\n]"),
        ("a:‸\nb:‸", enter, yaml, "a:\n  ‸\nb:\n  ‸"),
        ("- ‸a", backspace, yaml, "‸a"),
        ("a:\n  b: c\n    ‸", backspace, yaml, "a:\n  b: c\n  ‸"),
        ("a:\n‸", tab, yaml, "a:\n  ‸"),
    ]);
}

/// Mistakes: a new item gets another marker, column or number, or the checked box; ⏎ in the middle of an item or in
/// a code block makes an item; ⏎ or ⌫ on an empty item keeps the marker, or ⌫ removes the marker of an item with
/// text; two carets differ.
#[test]
fn markdown_enter_and_backspace_go_on_and_end_lists() {
    let enter = |s: &Snapshot, code: Code, sel: &Selections| Some(indent::enter(s, code, sel));
    let backspace =
        |s: &Snapshot, code: Code, sel: &Selections| Some(commands::backspace(s, code, sel).0);
    let (enter, backspace): (Command, Command) = (&enter, &backspace);
    let markdown = Tree::In(Language::Markdown);
    check(&[
        ("- a‸", enter, markdown, "- a\n- ‸"),
        ("9) a‸", enter, markdown, "9) a\n10) ‸"),
        ("- [x] a‸", enter, markdown, "- [x] a\n- [ ] ‸"),
        ("- a\n  * b‸", enter, markdown, "- a\n  * b\n  * ‸"),
        ("- a‸b", enter, markdown, "- a\n‸b"),
        ("```\n- x‸\n```", enter, markdown, "```\n- x\n‸\n```"),
        ("- ‸", enter, markdown, "‸"),
        ("- a\n  1. ‸", enter, markdown, "- a\n  ‸"),
        ("- [ ] ‸", backspace, markdown, "‸"),
        ("- ‸a", backspace, markdown, "-‸a"),
        ("- a‸\n- b‸", enter, markdown, "- a\n- ‸\n- b\n- ‸"),
    ]);
}

/// A focused view of Rust code with `‸` carets, after the first parse.
fn open_code<'a>(
    app: &'a mut TestAppContext,
    text: &str,
    language: Option<Language>,
) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let (editor, cx) = open_in(app, marked_with(text, CARET), language);
    cx.run_until_parked();
    (editor, cx)
}

fn shown_code(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    editor.read_with(cx, |editor, cx| {
        let snapshot = editor.buffer.read(cx).snapshot();
        show_composition(&snapshot, &editor.selections, None, CARET)
    })
}

#[derive(Clone, Copy, Debug)]
enum Key {
    Type(&'static str),
    Compose(&'static str),
    Left,
    Right,
    Enter,
}

/// Presses `keys` in a view of `text` with a current tree before each key, as for a person who types. Gives the
/// text after the keys and after one ⌘Z.
fn press(language: Language, text: &str, keys: &[Key]) -> (String, String) {
    let mut app = TestAppContext::single();
    let (editor, cx) = open_code(&mut app, text, Some(language));
    for &key in keys {
        match key {
            Key::Left => cx.dispatch_action(actions::Left),
            Key::Right => cx.dispatch_action(actions::Right),
            Key::Enter => cx.dispatch_action(actions::Enter),
            Key::Type(text) => cx.update(|window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.replace_text_in_range(None, text, window, cx)
                })
            }),
            Key::Compose(text) => cx.update(|window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.replace_and_mark_text_in_range(None, text, None, window, cx);
                    editor.replace_text_in_range(None, text, window, cx);
                })
            }),
        }
        cx.run_until_parked();
    }
    let typed = shown_code(&editor, cx);
    cx.dispatch_action(actions::Undo);
    (typed, shown_code(&editor, cx))
}

/// Mistakes: a closer that Verstack inserted is typed again and not over; a closer that the person typed is typed
/// over; a pair stays after the caret left it; a committed composition of one bracket gives no pair [O14410], or of
/// a quote gives one; a pair or a type over starts an undo step of its own.
#[test]
fn typed_pairs_are_typed_over_and_undo_with_the_typing() {
    use Key::*;
    let cases = [
        ("fn f‸", vec![Type("("), Type(")")], "fn f()‸", "fn f‸"),
        (
            "‸",
            vec![Type("("), Type("("), Type("a"), Type(")"), Type(")")],
            "((a))‸",
            "‸",
        ),
        ("f(‸)", vec![Type(")")], "f()‸)", "f(‸)"),
        ("‸", vec![Type("("), Left, Right, Type(")")], "()‸)", "(‸)"),
        (
            "x = ‸",
            vec![Type("\""), Type("a"), Type("\"")],
            "x = \"a\"‸",
            "x = ‸",
        ),
        ("‸", vec![Compose("(")], "(‸)", "‸"),
        ("x = ‸", vec![Compose("\"")], "x = \"‸", "x = ‸"),
        // A person who types the closer after ⏎ gets one, and ⌘Z gives the blank line back.
        (
            "fn f() ‸",
            vec![Type("{"), Enter, Type("}")],
            "fn f() {\n}‸",
            "fn f() {\n    ‸\n}",
        ),
        (
            "fn f() ‸",
            vec![Type("{"), Enter, Type("a"), Type("}")],
            "fn f() {\n    a}‸\n}",
            "fn f() {\n    ‸\n}",
        ),
    ];
    for (text, keys, expected, undone) in cases {
        let (typed, after_undo) = press(Language::Rust, text, &keys);
        assert_eq!(typed, expected, "{text:?} {keys:?}");
        assert_eq!(after_undo, undone, "undo after {text:?} {keys:?}");
    }
}

/// Mistakes of the keys of group 2: CSS gets `//` or nothing; a JSX child gets `//`, which is text there, or a line
/// of attributes or the outer tag gets `{/* */}`; ⌘/ twice does not give the line back; a quote pairs in JSX text;
/// `${` gives no pair before the closing backtick, or a pair before a word; `>` of an arrow, a comparison, type
/// arguments, a self-closing tag or a tag that has its closing tag gets a closing tag, or `>` of a new tag gets none,
/// or `>` in a name stops Verstack;
/// a `.ts` file gets tags; `</` gives a name that is closed already or none, or keeps the deeper indent; one caret
/// decides for another; ⏎ between tags or in a block comment keeps the stage 1 rule, or adds ` */` to a comment
/// that has its end; Rust gets ` * `; the line after `case x:` does not go deeper, or the line after `break;` goes
/// back.
#[test]
fn keys_of_group_2_follow_comments_tags_and_clauses() {
    let toggle = |s: &Snapshot, code: Code, sel: &Selections| {
        comment::toggle(s, &Columns::default(), code, sel)
    };
    let typed = |c: char| {
        move |s: &Snapshot, code: Code, sel: &Selections| {
            tags::type_char(s, code, &Remembered::default(), sel, c, false)
                .or_else(|| pairs::type_char(s, code, &Remembered::default(), sel, c, None))
                .map(|typed| typed.transaction)
        }
    };
    let enter = |s: &Snapshot, code: Code, sel: &Selections| Some(indent::enter(s, code, sel));
    let (gt, slash, quote, brace) = (typed('>'), typed('/'), typed('"'), typed('{'));
    let (toggle, enter, gt, slash, quote, brace): (
        Command,
        Command,
        Command,
        Command,
        Command,
        Command,
    ) = (&toggle, &enter, &gt, &slash, &quote, &brace);
    let (js, tsx, ts) = (
        Tree::In(Language::JavaScript),
        Tree::In(Language::Tsx),
        Tree::In(Language::TypeScript),
    );
    let (css, go) = (Tree::In(Language::Css), Tree::In(Language::Go));
    let element = "const a = (\n  <div>\n    «<span />»\n  </div>\n);";
    let commented = "const a = (\n  <div>\n    «{/* <span /> */}»\n  </div>\n);";
    let function = "function A() {\n  return (\n    <div>\n      text\n      ";
    check(&[
        (
            "a {\n  «color: red;»\n}",
            toggle,
            css,
            "a {\n  «/* color: red; */»\n}",
        ),
        (
            "a {\n  «/* color: red; */»\n}",
            toggle,
            css,
            "a {\n  «color: red;»\n}",
        ),
        (element, toggle, js, commented),
        (commented, toggle, js, element),
        (
            "const a = (\n  <div\n    «id=\"x\"»\n  />\n);",
            toggle,
            js,
            "const a = (\n  <div\n    «// id=\"x\"»\n  />\n);",
        ),
        (
            "const a = (\n  «<div>»\n  </div>\n);",
            toggle,
            tsx,
            "const a = (\n  «// <div>»\n  </div>\n);",
        ),
        (
            "const a = <p>say ‸ hi</p>;",
            quote,
            js,
            "const a = <p>say \"‸ hi</p>;",
        ),
        (
            "const a = <p id=‸ />;",
            quote,
            js,
            "const a = <p id=\"‸\" />;",
        ),
        ("const s = `a $‸`;", brace, js, "const s = `a ${‸}`;"),
        ("const s = `$‸/path`;", brace, ts, "const s = `${‸}/path`;"),
        ("const s = `$‸name`;", brace, js, "const s = `${‸name`;"),
        ("const s = \"$‸\";", brace, js, "const s = \"${‸\";"),
        (
            "function A() {\n  return <div className=\"a\"‸\n}",
            gt,
            js,
            "function A() {\n  return <div className=\"a\">‸</div>\n}",
        ),
        ("return <‸", gt, js, "return <>‸</>"),
        ("return < ‸", gt, js, "None"),
        ("const r = { f: (<node: Element‸) => 1 };", gt, js, "None"),
        (
            "const a = (\n  <div>\n    <bu<‸tton style={s} />\n  </div>\n);",
            gt,
            js,
            "None",
        ),
        ("const f = a =‸", gt, js, "None"),
        ("const f = <T,‸(x: T) => x;", gt, tsx, "None"),
        ("foo<T‸();", gt, tsx, "None"),
        ("let a: Array<Foo‸", gt, tsx, "None"),
        ("const el = <br /‸", gt, js, "None"),
        ("const x = <p title=\"a‸\"", gt, js, "None"),
        ("const a = b‸c;", gt, js, "None"),
        ("const x = <div‸</div>;", gt, js, "None"),
        ("const x = <div‸;", gt, ts, "None"),
        (
            "const x = <a‸;\nif (p < q‸) {}",
            gt,
            tsx,
            "const x = <a>‸</a>;\nif (p < q>‸) {}",
        ),
        (
            &format!("{function}<‸\n  );\n}}"),
            slash,
            js,
            "function A() {\n  return (\n    <div>\n      text\n    </‸div>\n  );\n}",
        ),
        ("const x = (<p>a<‸", slash, js, "const x = (<p>a</‸p>"),
        ("x = a <‸", slash, js, "None"),
        (
            "const x = (\n  <div>\n    <input\n    <‸div>",
            slash,
            js,
            "None",
        ),
        (
            "const x = (\n  <div>\n    <‸\n  </div>\n);",
            slash,
            js,
            "None",
        ),
        (
            "const x = [\n  <div>\n    <‸\n    text\n  </div>,",
            slash,
            js,
            "None",
        ),
        (
            "const a = <div>‸</div>;",
            enter,
            js,
            "const a = <div>\n  ‸\n</div>;",
        ),
        ("const a = <>‸</>;", enter, tsx, "const a = <>\n  ‸\n</>;"),
        (
            &format!("{function}<br />‸"),
            enter,
            js,
            &format!("{function}<br />\n      ‸"),
        ),
        ("/**‸", enter, js, "/**\n * ‸\n */"),
        ("/**\n * a‸\n */", enter, js, "/**\n * a\n * ‸\n */"),
        ("/**‸\n * a\n */", enter, js, "/**\n * ‸\n * a\n */"),
        (
            "/**‸\nfunction f() {}\n/** b */",
            enter,
            js,
            "/**\n * ‸\n */\nfunction f() {}\n/** b */",
        ),
        ("a {\n  /*‸\n}", enter, css, "a {\n  /*\n   * ‸\n   */\n}"),
        ("/*‸\n*/", enter, Tree::Current, "/*\n‸\n*/"),
        (
            "switch (x) {\n  case 1:‸\n}",
            enter,
            js,
            "switch (x) {\n  case 1:\n    ‸\n}",
        ),
        (
            "switch (x) {\n  case 1:\n    break;‸\n}",
            enter,
            ts,
            "switch (x) {\n  case 1:\n    break;\n    ‸\n}",
        ),
        (
            "func f() {\n\tswitch x {\n\tcase 1:‸\n\t}\n}",
            enter,
            go,
            "func f() {\n\tswitch x {\n\tcase 1:\n\t\t‸\n\t}\n}",
        ),
    ]);
    // `>` counts the closing tags after the caret: a new tag closes also before a sibling and in a tag of its name,
    // and an old tag whose `>` comes again does not. An unclosed tag in another component changes nothing.
    let component = |body: &str| format!("function A() {{\n  return <div>\n{body}\n  </div>;\n}}");
    let below = "\nfunction B() {\n  return <main>\n    <p>\n  </main>;\n}";
    let generic = "\nconst b = useMemo<number>(() => 1, []);";
    // `{<a>{<a>x<@}<@}`: each element fails after the code in it.
    let nest =
        |depth: usize| (0..depth).fold("x".to_owned(), |inner, _| format!("{{<a>{inner}<@}}"));
    // Strings, comments and text that a reader of tags can take for tags or brackets.
    let hard = "      <p title=\"a > b\">Don't</p>\n      {/* don't */}\n      {\"}\"}\n      \
                {list.map((x) => <i key={`it's ${x}`}>Don't {x}</i>)}";
    let cases = [
        (component("    <div id=\"n\"‸"), js, Some("div")),
        (component("    <div id=\"n\"‸\n    <p>x</p>"), js, Some("div")),
        (component("    <div id=\"n\"‸\n    {items}"), js, Some("div")),
        (
            "function A() {\n  return <main>\n    <div id=\"n\"‸\n    <p>x</p>\n  </main>;\n}".to_owned(),
            js,
            Some("div"),
        ),
        (component("    <div id=\"n\"‸\n      <p>x</p>\n    </div>"), js, None),
        (component("    <div id=\"n\"‸") + below, js, Some("div")),
        (component("    <div id=\"n\"‸\n    <div>\n      <div></div>\n    </div>"), js, Some("div")),
        (component("    <div>\n      <div id=\"n\"‸\n      <div></div>\n    </div>"), js, Some("div")),
        (component("    <div>\n      <div>\n        <div id=\"n\"‸\n      </div>\n    </div>"), js, Some("div")),
        (component("    <div>\n      <div id=\"n\"‸\n      </div>\n    </div>"), js, None),
        (component("    <b id=\"n\"‸\n    <br />"), js, Some("b")),
        (component("    a&nbsp;<b id=\"n\"‸"), js, Some("b")),
        (component("    <li id=\"n\"‸\n    {list.map((x) => <li>{x}</li>)}"), js, Some("li")),
        (component("    <b id=\"n\"‸\n    {a < b && <p/>}"), js, Some("b")),
        (component("    <‸\n    <p>x</p>"), js, Some("")),
        (component("    <section id=\"n\"‸\n      <p>a</p>\n      <p>b</p>\n    </section>"), js, None),
        (
            component("    <li id=\"n\"‸\n    {items.map<JSX.Element>((x) => <li key={x}>{x}</li>)}") + generic,
            tsx,
            Some("li"),
        ),
        (
            "const B = () => <main><p>;\nconst A = () => (\n  <div>\n    <div id=\"n\"‸\n    </div>\n  </div>\n);"
                .to_owned(),
            js,
            None,
        ),
        (component("    <p>\n      <i>\n    </p>\n    <div id=\"n\"‸\n    </div>"), js, None),
        (component("    <ul>\n      <li>a\n      <li>b\n    </ul>\n    <div id=\"n\"‸\n    </div>"), js, None),
        // A `>` in the text stops the walk back, so no ancestor counts.
        (component("    a > b\n    <p>x</p>\n    <b id=\"n\"‸"), js, Some("b")),
        (component(&format!("    <section id=\"n\"‸\n{hard}")), js, Some("section")),
        (component(&format!("    <section id=\"n\"‸\n{hard}\n    </section>")), js, None),
        // Broken elements in each other must not take exponential time: the read stops at the end of the text, or
        // after a budget.
        (
            format!(
                "const a = (\n  <main>\n    <div id=\"n\"‸{}\n</main>\n);",
                "\n<ul>{l.map((x) => <li>".repeat(30)
            ),
            js,
            None,
        ),
        (component(&format!("    <div id=\"n\"‸\n{}", nest(30))), js, None),
        // `>` in a tag that goes on.
        ("const a = <div‸ className=\"a\"></div>;".to_owned(), js, None),
    ];
    for (text, tree, name) in cases {
        let expected = name.map_or("None".to_owned(), |name| {
            text.replace('‸', &format!(">‸</{name}>"))
        });
        assert_eq!(run_code(&text, tree, gt), expected, "{text:?}");
    }
}

/// Mistakes: the closing tag of `>`, the quotes of `=` or the ` */` of ⏎ is an undo step of its own; a typed name
/// goes before the name that `</` inserted and not over it, so the tag has the name two times; a typed quote goes
/// before the quote that `=` inserted.
#[test]
fn tags_and_comment_ends_undo_with_their_key_and_are_typed_over() {
    use Key::*;
    let cases = [
        (
            Language::JavaScript,
            "const a = <div‸;",
            vec![Type(">")],
            "const a = <div>‸</div>;",
            "const a = <div‸;",
        ),
        (
            Language::Tsx,
            "const a = (\n  <div>\n    <‸\n);",
            vec![Type("/"), Type("d"), Type("i"), Type("v"), Type(">")],
            "const a = (\n  <div>\n  </div>‸\n);",
            "const a = (\n  <div>\n    <‸\n);",
        ),
        (
            Language::Html,
            "<div class‸>",
            vec![Type("="), Type("a"), Type("\"")],
            "<div class=\"a\"‸>",
            "<div class‸>",
        ),
        (
            Language::Go,
            "package a\n\n/*‸",
            vec![Enter],
            "package a\n\n/*\n * ‸\n */",
            "package a\n\n/*‸",
        ),
    ];
    for (language, text, keys, expected, undone) in cases {
        let (typed, after_undo) = press(language, text, &keys);
        assert_eq!(typed, expected, "{text:?} {keys:?}");
        assert_eq!(after_undo, undone, "undo after {text:?} {keys:?}");
    }
}

/// Mistakes of the keys of group 5: a void element, or a tag in the text of `<script>`, in a comment or in CDATA, gets
/// a closing tag; HTML compares names with case, or XML without; `</p>` that closes a `<p>` without its end is not
/// seen, so a closed tag gets a second closing tag; `</` gives no name; `=` gives no quotes, or quotes in text; a
/// quote pairs in text or not in a tag; ⌘/ in `<script>` or `<style>` gives `<!-- -->`; ⏎ between tags keeps the
/// closing tag on the line, or ⏎ after a void element goes deeper.
#[test]
fn keys_of_group_5_follow_the_tags_of_html_and_xml() {
    let toggle = |s: &Snapshot, code: Code, sel: &Selections| {
        comment::toggle(s, &Columns::default(), code, sel)
    };
    let typed = |c: char| {
        move |s: &Snapshot, code: Code, sel: &Selections| {
            tags::type_char(s, code, &Remembered::default(), sel, c, false)
                .or_else(|| pairs::type_char(s, code, &Remembered::default(), sel, c, None))
                .map(|typed| typed.transaction)
        }
    };
    let enter = |s: &Snapshot, code: Code, sel: &Selections| Some(indent::enter(s, code, sel));
    let (gt, slash, equals, quote) = (typed('>'), typed('/'), typed('='), typed('"'));
    let (toggle, enter, gt, slash, equals, quote): (
        Command,
        Command,
        Command,
        Command,
        Command,
        Command,
    ) = (&toggle, &enter, &gt, &slash, &equals, &quote);
    let (html, xml) = (Tree::In(Language::Html), Tree::In(Language::Xml));
    check(&[
        ("<div class=\"a\"‸", gt, html, "<div class=\"a\">‸</div>"),
        ("<p>\n  <br‸\n</p>", gt, html, "None"),
        ("<div>\n  <DIV‸\n</div>\n</div>", gt, html, "None"),
        (
            "<svg>\n  <G‸\n  </g>\n</svg>",
            gt,
            xml,
            "<svg>\n  <G>‸</G>\n  </g>\n</svg>",
        ),
        ("<div‸\n  <p>a\n  <p>b\n</div>", gt, html, "None"),
        (
            "<div‸\n<script>if (a</div>) {}</script>\n</div>",
            gt,
            html,
            "None",
        ),
        (
            "<p>a <b‸\n<!-- </b> -->\n</p>",
            gt,
            html,
            "<p>a <b>‸</b>\n<!-- </b> -->\n</p>",
        ),
        (
            "<svg>\n  <g‸\n  <![CDATA[ </g> ]]>\n</svg>",
            gt,
            xml,
            "<svg>\n  <g>‸</g>\n  <![CDATA[ </g> ]]>\n</svg>",
        ),
        (
            "<ul>\n  <li>a\n  <‸",
            slash,
            html,
            "<ul>\n  <li>a\n  </‸li>",
        ),
        ("<div class‸>", equals, html, "<div class=\"‸\">"),
        ("<rect width‸/>", equals, xml, "<rect width=\"‸\"/>"),
        ("<p>a ‸</p>", equals, html, "None"),
        ("<p>say ‸ hi</p>", quote, html, "<p>say \"‸ hi</p>"),
        ("<p id=‸ >", quote, html, "<p id=\"‸\" >"),
        (
            "<p>\n  «<b>a</b>»\n</p>",
            toggle,
            html,
            "<p>\n  «<!-- <b>a</b> -->»\n</p>",
        ),
        (
            "<script>\n  «a();»\n</script>",
            toggle,
            html,
            "<script>\n  «// a();»\n</script>",
        ),
        (
            "<style>\n  «p {}»\n</style>",
            toggle,
            html,
            "<style>\n  «/* p {} */»\n</style>",
        ),
        ("<div>‸</div>", enter, html, "<div>\n  ‸\n</div>"),
        ("<g>‸</g>", enter, xml, "<g>\n  ‸\n</g>"),
        (
            "<div>\n  <img src=\"a.png\">‸",
            enter,
            html,
            "<div>\n  <img src=\"a.png\">\n  ‸",
        ),
    ]);
}

/// Mistakes: a whole line keeps its old indent in code; the lines of a block lose their inner shape; text pasted in
/// the middle of a line moves; a file without a tree changes the indent.
#[test]
fn pasted_lines_move_to_the_indent_of_the_place() {
    let line = "fn f() {\n    if a {\n        b(‸);\n    }\n}";
    let block = "«    if a {\n        b();\n    }\n»";
    let rust = Some(Language::Rust);
    let cases = [
        (
            line,
            "fn g() {\n    ‸c();\n}",
            rust,
            "fn g() {\n    b();\n    ‸c();\n}",
        ),
        (
            line,
            "fn g() {\n    ‸c();\n}",
            None,
            "fn g() {\n        b();\n    ‸c();\n}",
        ),
        (
            block,
            "fn g() {}\n‸",
            rust,
            "fn g() {}\nif a {\n    b();\n}\n‸",
        ),
        (
            "«        b();\n»",
            "fn g() {\n    x‸y\n}",
            rust,
            "fn g() {\n    x        b();\n‸y\n}",
        ),
    ];
    for (source, target, language, expected) in cases {
        let app = TestAppContext::single();
        let (mut first, mut second) = (app.clone(), app.clone());
        let (_, cx) = open_code(&mut first, source, None);
        cx.dispatch_action(actions::Copy);
        let (editor, cx) = open_code(&mut second, target, language);
        cx.dispatch_action(actions::Paste);
        assert_eq!(
            shown_code(&editor, cx),
            expected,
            "{source:?} into {target:?}"
        );
    }
}

fn code_text() -> impl Strategy<Value = String> {
    "[ab r\t\n(){}\\[\\]\"'/!#,;.|=é日]{0,40}"
}

/// Code, or pieces of YAML, Markdown, JSON and TOML: list markers, keys, fences, quotes and line ends.
fn any_text() -> impl Strategy<Value = String> {
    const PIECES: &[&str] = &[
        "- ", "* ", "1. ", "[x] ", "> ", "  ", "\t", "\n", "\r\n", "key:", " v", ": ", "|", "\"",
        "'", "`", "```\n", "**", "_", "#", "//", "/*", "{", "}", "[", "]", "[[", ",", "=", "😀",
        "é",
    ];
    prop_oneof![
        code_text(),
        prop::collection::vec(prop::sample::select(PIECES), 0..20)
            .prop_map(|pieces| pieces.concat()),
    ]
}

/// A line start, a line end or any offset, by an index.
fn place() -> impl Strategy<Value = (u8, Index)> {
    (0..3u8, any::<Index>())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    /// Mistakes: a command makes edits that overlap or are out of order, so that the pairs of a view or the
    /// document go wrong; a caret goes past the text or into a character; an old tree gives offsets of another
    /// text; undo does not give the old text.
    #[test]
    fn each_command_undoes_to_the_old_text_and_carets(
        older in any_text(),
        text in any_text(),
        ends in prop::collection::vec((place(), place(), any::<bool>()), 1..4),
        language in prop::sample::select(&[
            Language::Rust,
            Language::Json,
            Language::JsonWithComments,
            Language::Toml,
            Language::Yaml,
            Language::Markdown,
        ][..]),
        tree in 0..4u8,
        command in 0..16u8,
    ) {
        // The tree is of an older text, of this text, or there is none, or the file has no language.
        let mut document = Document::new(&older);
        let old_syntax = Parser::new(language).parse(&document.snapshot(), &[]).unwrap();
        let edits = vec![Edit { range: 0..older.len(), text: text.clone() }];
        document.apply(edits, StepId::new(), None);
        let snapshot = document.snapshot();
        let current = Parser::new(language).parse(&snapshot, &[]).unwrap();
        let (language, syntax) = match tree {
            0 => (Some(language), Some(&old_syntax)),
            1 => (Some(language), Some(&current)),
            2 => (Some(language), None),
            _ => (None, None),
        };
        // Most edges of the commands are at line starts and ends.
        let place = |(edge, index): &(u8, Index)| {
            let line = snapshot.line_range(index.index(snapshot.line_count()));
            match edge {
                0 => line.start,
                1 => line.end,
                _ => cluster_start(&snapshot, snapshot.clip(index.index(text.len() + 1))),
            }
        };
        let list = ends
            .iter()
            .map(|(tail, caret, selects)| {
                let caret = place(caret);
                Selection { tail: if *selects { place(tail) } else { caret }, caret, goal: None }
            })
            .collect();
        let before = Selections::new(list, 0);
        current.selection_steps(commands::range(before.primary()));
        let columns = Columns::default();
        let whole_line = Clip::read("    x();\n", Some("verstack-pieces 9L"));
        let plain = Clip::read("a\n  b\n", None);
        // Each closer counts as inserted by the view, so that type over and a closer typed above one take part.
        let mut remembered = Remembered::default();
        remembered.add(text.match_indices([')', ']', '}', '"', '\'']).map(|(at, _)| (0, at)).collect());
        let run = |code: Code| {
            let typed = |c| pairs::type_char(&snapshot, code, &remembered, &before, c, None)
                .map(|typed| typed.transaction);
            match command {
            0 => comment::toggle(&snapshot, &columns, code, &before),
            1 => Some(lines::duplicate(&snapshot, &before)),
            2 => Some(lines::delete_line(&snapshot, &columns, &before)),
            3 => lines::move_lines(&snapshot, &before, false),
            4 => lines::move_lines(&snapshot, &before, true),
            5 => Some(lines::start_new_line(&snapshot, code, &before)),
            6 => Some(lines::join_lines(&snapshot, code, &before)),
            7 => Some(indent::enter(&snapshot, code, &before)),
            8 => Some(commands::backspace(&snapshot, code, &before).0),
            9 => typed('('),
            10 => typed(')'),
            11 => typed('"'),
            12 => typed('\''),
            13 => typed('}'),
            14 => Some(clipboard::paste(&snapshot, code, &before, &whole_line)),
            _ => Some(clipboard::paste(&snapshot, code, &before, &plain)),
            }
        };
        let transaction = run(Code::new(language, syntax, &snapshot));
        // An empty text that stays empty keeps its version, and then the older tree is current.
        if tree == 0 && old_syntax.version() != snapshot.version() {
            let without = run(Code::new(language, None, &snapshot));
            let parts = |t: &Option<Transaction>| t.as_ref().map(|t| (t.edits.clone(), t.after.clone()));
            prop_assert_eq!(parts(&transaction), parts(&without), "an old tree acts as no tree");
        }
        let Some(transaction) = transaction else {
            return Ok(());
        };
        for pair in transaction.edits.windows(2) {
            prop_assert!(pair[0].range.end <= pair[1].range.start, "{:?}", transaction.edits);
        }
        document.apply(transaction.edits, StepId::new(), Some(&before));
        document.set_selections_after(&transaction.after);
        let after = document.snapshot();
        for selection in transaction.after.all() {
            for end in [selection.tail, selection.caret] {
                prop_assert!(end <= after.len() && cluster_start(&after, end) == end, "{end} in {:?}", all_text(&after));
            }
        }
        // A transaction that puts back the same text leaves no step.
        if all_text(&after) != text {
            let reverted = document.undo().expect("a step to undo");
            prop_assert_eq!(all_text(&document.snapshot()), text);
            prop_assert_eq!(reverted.selections, Some(before));
        }
    }
}
