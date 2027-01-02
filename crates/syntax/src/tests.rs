use std::ops::Range;

use proptest::{collection::vec, prelude::*};
use verstack_text::{Document, Edit, Snapshot, StepId};

use crate::{Context, Highlight, Language, Parser, Syntax, plain_selection_steps};

const CODE: &str = r###"//! Модуль 😀
/// Документация
fn main() {
    let s = "строка 😀 text\n";
    let r = r#"raw "quoted" 👨‍👩‍👧"#;
    let c = 'я';
    /* outer /* inner */ still outer */
    println!("{}", s);
}

impl<'a> Foo<'a> {
    fn get(&self) -> &'a str { self.0 }
}
"###;

/// Pieces that open and close strings, comments and groups, so that random edits change much of the tree.
const PIECES: &[&str] = &[
    "",
    "x",
    "Ж",
    "😀",
    "👨‍👩‍👧",
    " ",
    "\n",
    "{",
    "}",
    "(",
    ")",
    "\"",
    "'",
    "r#\"",
    "\"#",
    "/*",
    "*/",
    "//",
    "///",
    "fn f() {}",
    "let s = \"строка 😀\";",
    "'a",
    "b'x'",
    "\\n",
    "#[test]",
    "x.y()",
    "1.5",
    "мир",
];

fn parse(text: &str) -> Syntax {
    Parser::new(Language::Rust)
        .parse(&Document::new(text).snapshot(), &[])
        .unwrap()
}

/// Each node of the tree with its kind, bytes and points, in the order of a walk.
fn nodes(syntax: &Syntax) -> Vec<String> {
    let mut list = Vec::new();
    let mut cursor = syntax.0.tree.walk();
    loop {
        let node = cursor.node();
        list.push(format!(
            "{}{} {:?} {}-{}{}",
            "  ".repeat(cursor.depth() as usize),
            node.kind(),
            node.byte_range(),
            node.start_position(),
            node.end_position(),
            if node.is_missing() { " missing" } else { "" },
        ));
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return list;
            }
        }
    }
}

/// Tokens without a name whose text is not their kind. A tree edited with wrong offsets puts old tokens on other text.
fn misplaced_tokens(syntax: &Syntax) -> Vec<String> {
    let mut misplaced = Vec::new();
    let mut cursor = syntax.0.tree.walk();
    loop {
        let node = cursor.node();
        let text = syntax.0.snapshot.text(node.byte_range());
        // A string can start with `b"` or `c"`, and its first token is still `"`.
        let prefixed = node.kind() == "\"" && matches!(&*text, "b\"" | "c\"");
        if node.child_count() == 0
            && !node.is_named()
            && !node.is_missing()
            && text != node.kind()
            && !prefixed
        {
            misplaced.push(format!(
                "{} at {:?}: {text:?}",
                node.kind(),
                node.byte_range()
            ));
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return misplaced;
            }
        }
    }
}

/// Edits that do not overlap, between characters, from random numbers.
fn edits(snapshot: &Snapshot, raw: &[(usize, usize, usize)]) -> Vec<Edit> {
    let len = snapshot.len();
    let mut edits: Vec<Edit> = raw
        .iter()
        .map(|&(at, delete, piece)| {
            let start = snapshot.clip(at % (len + 1));
            Edit {
                range: start..snapshot.clip((start + delete).min(len)),
                text: PIECES[piece % PIECES.len()].into(),
            }
        })
        .collect();
    edits.sort_by_key(|edit| (edit.range.start, edit.range.end));
    let mut end = 0;
    edits.retain(|edit| {
        let keep = edit.range.start >= end;
        if keep {
            end = edit.range.end;
        }
        keep
    });
    edits
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, failure_persistence: None, ..ProptestConfig::default() })]

    // Guards against a wrong edit of the old tree: wrong byte offsets, hunks of many transactions joined wrongly or
    // applied in the wrong order, and the use of patches that do not lead to the snapshot. Each of these gives a
    // wrong tree without an error. Also guards against a silent parse from the start when the patches connect.
    #[test]
    fn incremental_parse_gives_the_tree_of_a_full_parse(
        calls in vec((vec(vec((any::<usize>(), 0..8usize, any::<usize>()), 1..4), 1..4), any::<bool>()), 1..6),
    ) {
        let mut document = Document::new(CODE);
        let mut parser = Parser::new(Language::Rust);
        parser.parse(&document.snapshot(), &[]);
        for (transactions, lose_one) in calls {
            let mut patches = Vec::new();
            for raw in transactions {
                let edits = edits(&document.snapshot(), &raw);
                patches.push(document.apply(edits, StepId::new(), None));
            }
            // A lost patch that changed nothing does not break the chain.
            let connects = !lose_one || {
                let lost = patches.remove(0);
                lost.before == lost.after
            };
            let snapshot = document.snapshot();
            let last = parser.last.clone().unwrap();
            let edited = crate::parse::edited_tree(&last.0.tree, &last.0.snapshot, &snapshot, &patches);
            prop_assert_eq!(edited.is_some(), connects);
            check(&parser.parse(&snapshot, &patches).unwrap())?;
        }
        // Back to the code without errors, so that the whole trees must be equal.
        let mut patches = Vec::new();
        while let Some(reverted) = document.undo() {
            patches.extend(reverted.patches);
        }
        check(&parser.parse(&document.snapshot(), &patches).unwrap())?;
    }
}

/// Compares a tree with the tree of a parse from the start. After a syntax error, the recovery of tree-sitter can
/// take another way when it reuses old nodes, so then only the tokens are checked.
fn check(incremental: &Syntax) -> Result<(), TestCaseError> {
    let full = Parser::new(Language::Rust)
        .parse(&incremental.0.snapshot, &[])
        .unwrap();
    if full.0.tree.root_node().has_error() {
        prop_assert_eq!(misplaced_tokens(incremental), Vec::<String>::new());
    } else {
        prop_assert_eq!(nodes(incremental), nodes(&full));
    }
    Ok(())
}

/// The texts of the steps, for a caret after `before`.
fn steps(text: &str, before: &str) -> Vec<String> {
    let caret = text.find(before).unwrap() + before.len();
    parse(text)
        .selection_steps(caret..caret)
        .into_iter()
        .map(|range| text[range].to_string())
        .collect()
}

// Guards against steps that the specification does not have, that come in the wrong order or two times, and
// against a step that does not contain the one before it. This is check 6 of "Done when" in docs/specs/editor.md.
#[test]
fn extend_selection_goes_from_a_word_in_a_string_argument_to_the_file() {
    let text = "fn main() {\n    let n = 1;\n    greet(\"привет мир 😀\", n);\n}\n";
    let call = "greet(\"привет мир 😀\", n)";
    let body = format!("let n = 1;\n    {call};");
    assert_eq!(
        steps(text, "привет м"),
        [
            "мир",
            "привет мир 😀",
            "\"привет мир 😀\"",
            "\"привет мир 😀\", n",
            "(\"привет мир 😀\", n)",
            call,
            &format!("{call};"),
            &format!("    {call};\n"),
            // The content of the block without whitespace does not contain the line above, so it is not a step.
            &format!("    {body}\n"),
            &format!("{{\n    {body}\n}}"),
            &text[..text.len() - 1],
            text,
        ]
    );
}

// Guards against the mistakes of the first step: `run_at` takes the run after the caret, so a caret at the end of
// a word would select the `.` after it. The indentation is not a part of the statement after it, so the line of
// the statement could be lost. Also guards against an item without its attribute.
#[test]
fn extend_selection_starts_at_the_word_or_the_spaces_at_the_caret() {
    let item = "#[test]\nfn check() {\n    foo.bar();\n}\n";
    let text = format!("{item}\nfn other() {{}}\n");
    let steps_at_word = steps(&text, "foo");
    assert_eq!(steps_at_word[..2], ["foo", "foo.bar"]);
    assert_eq!(steps(&text, "{\n")[..2], ["    ", "    foo.bar();\n"]);
    assert_eq!(
        steps_at_word[steps_at_word.len() - 3..],
        [&item[8..], item, &text]
    );
}

// A defect: the step to the line comments around the caret read the line of the last byte of the comment above it,
// and Verstack stopped when this byte was inside a Cyrillic letter.
#[test]
fn extend_selection_takes_a_comment_above_that_ends_with_a_cyrillic_letter() {
    let text = "// мир\n// x\nfn f() {}\n";
    assert_eq!(steps(text, "// x")[3], "// мир\n// x\n");
}

// A defect: tree-sitter gives no child at an offset if it goes into a hidden node whose visible children end before
// the offset, and it does not try the next node. A comment in a TOML table makes such a node, so the steps went from a
// key below the comment to the whole table.
#[test]
fn extend_selection_takes_a_toml_pair_below_a_comment() {
    let text = "[dependencies]\n# Logging\nlog = \"0.4\"\n";
    let caret = text.find("log ").unwrap() + "log".len();
    let syntax = Parser::new(Language::Toml)
        .parse(&Document::new(text).snapshot(), &[])
        .unwrap();
    let steps: Vec<_> = (syntax.selection_steps(caret..caret).into_iter())
        .map(|range| &text[range])
        .collect();
    assert_eq!(steps[..2], ["log", "log = \"0.4\""]);
}

// Guards against ranges of an inner tree that are not moved to the place of their paragraph, and against bold text
// without the step of its content.
#[test]
fn extend_selection_in_markdown_goes_through_the_inner_tree() {
    let text = "# Title\n\nSome **bold word** here\nand more.\n";
    let caret = text.find("bold w").unwrap() + 6;
    let syntax = Parser::new(Language::Markdown)
        .parse(&Document::new(text).snapshot(), &[])
        .unwrap();
    let steps: Vec<_> = (syntax.selection_steps(caret..caret).into_iter())
        .map(|range| &text[range])
        .collect();
    assert_eq!(
        steps[..4],
        [
            "word",
            "bold word",
            "**bold word**",
            "Some **bold word** here\nand more."
        ]
    );
}

/// The highlights of line `number`, from its start.
fn line_kinds(syntax: &Syntax, number: usize) -> Vec<(Range<usize>, Highlight)> {
    let line = syntax.0.snapshot.line_range(number);
    (syntax.highlights(line.clone()).into_iter())
        .map(|(range, kind)| (range.start - line.start..range.end - line.start, kind))
        .collect()
}

/// Applies one edit, then parses the text after the last parse and from the start.
fn edit_and_parse(
    document: &mut Document,
    parser: &mut Parser,
    range: Range<usize>,
    text: &str,
) -> (Syntax, Syntax) {
    let edits = vec![Edit {
        range,
        text: text.to_owned(),
    }];
    let patch = document.apply(edits, StepId::new(), None);
    let snapshot = document.snapshot();
    (
        parser.parse(&snapshot, &[patch]).unwrap(),
        Parser::new(parser.language).parse(&snapshot, &[]).unwrap(),
    )
}

// Guards against older colours that do not move with the edit or miss the lines above it, against the loss of them
// after a key far from the error, against older colours on the edited line, and against older colours after the
// error is gone, and against a screen that takes the wrong tree before a changed line. In YAML an item in a mapping
// makes an error from the first line down to it, and the lines below it change their meaning without an error.
#[test]
fn lines_of_a_large_new_error_keep_the_older_colours() {
    let job = |i| {
        format!("  job{i}:\n    runs-on: ubuntu\n    steps:\n      - name: a\n        run: x\n")
    };
    let mut document = Document::new(&format!("jobs:\n{}", (0..40).map(job).collect::<String>()));
    let mut parser = Parser::new(Language::Yaml);
    let before = parser.parse(&document.snapshot(), &[]).unwrap();
    let mut edit =
        |range: Range<usize>, text: &str| edit_and_parse(&mut document, &mut parser, range, text);
    let at = before.0.snapshot.line_range(103).start;
    let (broken, _) = edit(at..at, "    - x\n");
    assert_eq!(line_kinds(&broken, 0), line_kinds(&before, 0));
    assert_eq!(line_kinds(&broken, 151), line_kinds(&before, 150));
    let far = broken.0.snapshot.line_range(181).start + 13;
    let (typed, fresh) = edit(far..far, "y");
    assert_eq!(line_kinds(&typed, 151), line_kinds(&before, 150));
    assert_eq!(line_kinds(&typed, 181), line_kinds(&fresh, 181));
    let line = |number| typed.0.snapshot.line_range(number);
    let lines: Vec<_> = (170..=190)
        .flat_map(|number| typed.highlights(line(number)))
        .collect();
    assert_eq!(typed.highlights(line(170).start..line(190).end), lines);
    let (fixed, fresh) = edit(at..at + 8, "");
    let len = fresh.0.snapshot.len();
    assert_eq!(fixed.highlights(0..len), fresh.highlights(0..len));
}

// Guards against a parse that runs to its end in quadratic text, and against a parse after the stop: then each key
// would cost the whole budget again. A paste of unclosed tags makes the scanner of HTML quadratic.
#[test]
fn a_slow_parse_stops_and_the_document_gets_no_more_trees() {
    let mut parser = Parser::new(Language::Html);
    parser.budget = std::time::Duration::from_millis(1);
    let unclosed = Document::new(&"<div>".repeat(10_000)).snapshot();
    assert!(parser.parse(&unclosed, &[]).is_none());
    parser.budget = super::BUDGET;
    assert!(
        parser
            .parse(&Document::new("<p>").snapshot(), &[])
            .is_none()
    );
}

// Guards against new lines that take the colours of the older tree, which never parsed them. An open error far
// above new code is the normal state of a Rust file while a person writes.
#[test]
fn new_lines_below_an_open_error_take_the_new_colours() {
    let code: String = (0..80)
        .map(|i| format!("fn f{i}() {{\n    let a = {i};\n}}\n"))
        .collect();
    let mut document = Document::new(&code);
    let mut parser = Parser::new(Language::Rust);
    let at = parser
        .parse(&document.snapshot(), &[])
        .unwrap()
        .0
        .snapshot
        .line_range(13)
        .end;
    let mut edit =
        |range: Range<usize>, text: &str| edit_and_parse(&mut document, &mut parser, range, text);
    let (broken, _) = edit(at..at, " {");
    assert!(broken.0.older.is_some());
    let mut at = broken.0.snapshot.line_range(150).start;
    let mut typed = None;
    for c in "fn new() {\n    let s = \"text\"; // note\n}\n".chars() {
        typed = Some(edit(at..at, &c.to_string()));
        at += c.len_utf8();
    }
    let (typed, fresh) = typed.unwrap();
    assert!(typed.0.older.is_some());
    for line in 150..153 {
        assert_eq!(
            line_kinds(&typed, line),
            line_kinds(&fresh, line),
            "line {line}"
        );
    }
}

// Guards against a block that crosses an empty line or loses its last line break.
#[test]
fn plain_selection_goes_through_word_line_and_block() {
    let text = "one two\nthree\n\nfour\n";
    let snapshot = Document::new(text).snapshot();
    let steps: Vec<_> = plain_selection_steps(&snapshot, 5..5)
        .into_iter()
        .map(|range| &text[range])
        .collect();
    assert_eq!(steps, ["two", "one two\n", "one two\nthree\n", text]);
}

/// The kind of the text at `offset`, if any.
fn kind_at(spans: &[(Range<usize>, Highlight)], offset: usize) -> Option<Highlight> {
    spans
        .iter()
        .find(|(range, _)| range.contains(&offset))
        .map(|&(_, kind)| kind)
}

// Guards against the cases that go wrong easily: a lifetime and a character, a macro, a raw string with quotes and
// `//` in it, a nested comment, a doc comment with tokens of the grammar in it, names in an attribute, a path in a
// macro call, and a range that starts inside a string. Also checks that the spans are sorted, do not overlap and
// stay in the range.
#[test]
fn highlights_mark_the_tricky_tokens() {
    let text = r###"//! Inner.
#[derive(Debug)]
struct S<'a> { name: &'a str }
/// Outer.
fn f(x: char) -> char {
    let c = 'a';
    let r = r#"say "hi" // no comment"#;
    /* outer /* inner */ still outer */
    println!("{}", c);
    vec![Shape::Named(c), io::empty()];
    x
}
"###;
    let syntax = parse(text);
    let all = syntax.highlights(0..text.len());
    for pair in all.windows(2) {
        assert!(pair[0].0.end <= pair[1].0.start, "{pair:?}");
    }
    let at = |piece: &str, from: usize| kind_at(&all, text[from..].find(piece).unwrap() + from);
    assert_eq!(at("!", 0), Some(Highlight::DocComment));
    assert_eq!(at("/ Outer", 0), Some(Highlight::DocComment));
    assert_eq!(at("Debug", 0), Some(Highlight::Attribute));
    let lifetime = text.find("'a>").unwrap();
    assert_eq!(kind_at(&all, lifetime), Some(Highlight::Lifetime));
    assert_eq!(kind_at(&all, lifetime + 1), Some(Highlight::Lifetime));
    assert_eq!(at("'a'", 0), Some(Highlight::String));
    assert_eq!(at("a';", 0), Some(Highlight::String));
    assert_eq!(at("fn f", 0), Some(Highlight::Keyword));
    assert_eq!(at("f(x", 0), Some(Highlight::FunctionDeclaration));
    assert_eq!(at("x:", 0), Some(Highlight::Parameter));
    assert_eq!(at("no comment", 0), Some(Highlight::String));
    assert_eq!(at("\"#;", 0), Some(Highlight::String));
    assert_eq!(at("still outer", 0), Some(Highlight::Comment));
    assert_eq!(at("println", 0), Some(Highlight::Macro));
    assert_eq!(at("!(", 0), Some(Highlight::Macro));
    assert_eq!(at("Shape", 0), Some(Highlight::Type));
    assert_eq!(at("Named", 0), Some(Highlight::Variant));
    assert_eq!(at("io", 0), Some(Highlight::Module));
    assert_eq!(
        at("{}", text.find("println").unwrap()),
        Some(Highlight::String)
    );

    let middle = text.find("hi\"").unwrap();
    let range = middle..text.find("still").unwrap();
    let part = syntax.highlights(range.clone());
    assert_eq!(
        part[0],
        (middle..text.find(";\n    /*").unwrap(), Highlight::String)
    );
    assert!(
        part.iter()
            .all(|(span, _)| range.start <= span.start && span.end <= range.end)
    );
}

/// The syntax of `text` without `‸`, and the offset of `‸`.
fn at(text: &str) -> (Syntax, usize) {
    let offset = text.find('‸').expect("the case marks the offset");
    (parse(&text.replace('‸', "")), offset)
}

// Each row is a case that a person meets while typing Rust, with `‸` at the offset. Guards against literals and
// comments whose ends count as inside, a doc comment line break, lifetimes taken for characters, brackets in
// strings and comments, missing tokens taken for closers, error nodes, token trees of macros, and each rule of
// section 5 of docs/specs/editing.md.
#[test]
fn context_brackets_and_indent_follow_the_code() {
    let contexts = [
        ("let s = \"a‸b\";", Context::String),
        ("let s = \"‸ab\";", Context::String),
        ("let s = ‸\"ab\";", Context::Code),
        ("let s = \"ab\"‸;", Context::Code),
        ("let s = r#\"a \"‸\" b\"#;", Context::String),
        ("let s = b\"a‸\";", Context::String),
        ("let s = \"// no comment‸\";", Context::String),
        ("println!(\"{}‸\", x);", Context::String),
        ("let c = '‸x';", Context::Char),
        ("let s: &'a‸ str;", Context::Code),
        ("x(); // note‸\nfn f() {}", Context::LineComment("//")),
        ("/// Doc‸\nfn f() {}", Context::LineComment("///")),
        ("/// Doc\n‸fn f() {}", Context::Code),
        ("//! Module‸", Context::LineComment("//!")),
        ("//// Not doc‸", Context::LineComment("//")),
        ("‸// note", Context::Code),
        ("/* a /* b */ c‸ */", Context::BlockComment),
        ("/* a */‸ x", Context::Code),
    ];
    for (text, expected) in contexts {
        let (syntax, offset) = at(text);
        assert_eq!(syntax.context(offset), expected, "{text}");
    }
    // In TOML a comment and its line break are in a hidden node. `goto_first_child_for_byte` goes into it for the
    // line break and does not come back, so a walk down with it does not find the comment on the next line.
    let toml = Parser::new(Language::Toml)
        .parse(&Document::new("# a\n#\n# b\n").snapshot(), &[])
        .unwrap();
    assert_eq!(toml.context(7), Context::LineComment("#"));

    // The text from the pair to the end, if there is a pair.
    let matches = [
        ("fn f() ‸{ g(a) }", Some("}")),
        ("fn f() { g(a) ‸}", Some("{ g(a) }")),
        ("fn f() { g‸(a, }", None),
        ("fn f() ‸{ g(a, }", Some("}")),
        ("fn f‸() {\n    g(a, ", Some(") {\n    g(a, ")),
        ("fn f() {\n    g‸(a, ", None),
        ("let s = \"‸(\";", None),
        ("let v = vec!‸[1, 2];", Some("];")),
    ];
    for (text, expected) in matches {
        let (syntax, offset) = at(text);
        let text = text.replace('‸', "");
        let found = syntax.matching(offset).map(|other| &text[other..]);
        let expected = expected.map(|rest| &text[text.len() - rest.len()..]);
        assert_eq!(found, expected, "{text}");
    }

    // The first character of the new line, and its indent in spaces.
    let indents = [
        ("‸", None, 0),
        ("fn f() {‸}", None, 4),
        ("fn f() {‸}", Some('}'), 0),
        ("fn f() {\n    let x = 1;‸\n}", None, 4),
        ("fn f() {\n    let x = 1; // done\n‸}", Some('}'), 0),
        ("fn f() {\n    // A note.‸\n}", None, 4),
        ("fn f() {\n    x(); /* done */‸\n}", None, 4),
        ("fn f() {\n    let v = items‸\n}", None, 8),
        ("fn f() {\n    let v = items\n        .iter()‸\n}", None, 8),
        (
            "fn f() {\n    let v = items\n        .iter()\n        .count();‸\n}",
            None,
            4,
        ),
        ("fn f() {\n    match x {\n        A =>‸\n    }\n}", None, 12),
        (
            "fn f() {\n    match x {\n        A => 1,‸\n    }\n}",
            None,
            8,
        ),
        (
            "fn f() {\n    match x {\n        A => {‸}\n    }\n}",
            Some('}'),
            8,
        ),
        (
            "fn f() {\n    if a {\n        b();\n    } else {‸\n}",
            None,
            8,
        ),
        ("fn f() {\n    if a {\n        b();\n    }‸\n}", None, 4),
        ("fn f() {\n    g(|x| {‸});\n}", None, 8),
        ("fn f() {\n    g(|x| {‸});\n}", Some('}'), 4),
        ("fn f() {\n    let s = S {‸\n}", None, 8),
        (
            "fn f() {\n    let s = S {\n        a: 1,‸\n    };\n}",
            None,
            8,
        ),
        ("fn f() {\n    g(‸)\n}", Some(')'), 4),
        ("fn f() {\n    g(‸)\n}", Some('}'), 8),
        ("fn f<T>(t: T)\nwhere‸", None, 4),
        ("#[derive(Debug)]‸\nstruct S;", None, 0),
        ("impl S {\n    #[inline]‸\n}", None, 4),
        ("fn f() {\n    let v = vec![‸];\n}", None, 8),
        (
            "fn f() {\n    let v = vec![\n        1, 2,‸\n    ];\n}",
            None,
            8,
        ),
        ("fn f() {\n    println!(\"{}\",‸\n}", None, 8),
        ("macro_rules! m {\n    ($x:expr) => {‸\n}", None, 8),
        ("fn f() {\n    g(a,‸", None, 8),
        ("fn f() {\n    g(a,\n    h();‸\n}", None, 8),
        ("fn f() {\n    let s = \"(\";‸\n}", None, 4),
        ("fn f() {\n}‸", None, 0),
        ("fn f() {\n    g(\n        a,\n    )‸\n}", None, 4),
        ("fn f() {\n    g(|| {\n        x();\n    })‸\n}", None, 4),
        ("fn f() {\n    if a\n        && b‸\n}", None, 8),
        ("fn f() {\n    if a\n        && b‸\n}", Some('{'), 4),
    ];
    for (text, first, expected) in indents {
        let (syntax, offset) = at(text);
        assert_eq!(syntax.indent(offset, first), " ".repeat(expected), "{text}");
    }
    let (syntax, offset) = at("fn f() {\n\tif a {‸}\n}");
    assert_eq!(syntax.indent(offset, None), "\t\t");
    assert_eq!(syntax.indent(offset, Some('}')), "\t");

    // In an error node of more than 256 brackets the opener is 5 KB above the offset, and the comment between them
    // has the offset and the place 4 KiB above it.
    let (syntax, offset) = at(&format!(
        "{}/* {} ‸*/",
        "(\n".repeat(300),
        "x".repeat(5_000)
    ));
    assert_eq!(syntax.opener(offset), Some(598));
}

// A defect: after `#[` at the top of a long file, tree-sitter nests the rest of the file 2,000 levels deep, and one
// query down this chain took seconds in each frame. A query stops after a limit of work, so a slow query shows here as
// a string without its colour at the bottom of the screen.
#[test]
fn an_error_at_the_top_of_a_long_file_leaves_the_screen_coloured() {
    let text: String = std::iter::once("#[".to_owned())
        .chain((0..2_000).map(|i| format!("fn f{i}() -> u32 {{ \"\" }}\n")))
        .collect();
    let syntax = parse(&text);
    let bottom = text.match_indices("\"\"").nth(39).unwrap().0;
    let spans = syntax.highlights(0..bottom + 10);
    assert_eq!(kind_at(&spans, bottom), Some(Highlight::String));
}

// A defect: tree-sitter puts a run of unclosed brackets in one error node with a child for each, and a query through
// this node costs the square of their count, 7.5 s in each frame for 100,000. Its progress callback comes too rarely
// to stop it. So the queries of a screen start at the children of such a node: they do almost no work, and the
// brackets keep their colour.
#[test]
fn a_screen_in_a_run_of_unclosed_brackets_needs_no_query_through_it() {
    let text = "[\n".repeat(5_000);
    let syntax = Parser::new(Language::Json)
        .parse(&Document::new(&text).snapshot(), &[])
        .unwrap();
    let rules = crate::highlight::rules(Language::Json);
    let (spans, work) = rules.highlights_and_work(&syntax.0.tree, &syntax.0.snapshot, 5_000..5_100);
    assert_eq!(work, 0);
    for at in (5_000..5_100).step_by(2) {
        assert_eq!(kind_at(&spans, at), Some(Highlight::Punctuation));
    }
}

fn parse_as(language: Language, text: &str) -> Syntax {
    Parser::new(language)
        .parse(&Document::new(text).snapshot(), &[])
        .unwrap()
}

// Guards against the tokens of group 2 that go wrong easily: code in a template, whose node is in the string node; a
// tag with a capital letter; a name in capitals after `new`; the slashes of a regular expression, which are also
// operators; a built-in type, which is a keyword of the grammar; `<` of type arguments; a pseudo-class, whose name is
// also a class name; a variable in a class name, which keeps one colour; `*` of a pointer and of a product.
#[test]
fn highlights_of_group_2_mark_the_tricky_tokens() {
    use Highlight::*;
    use Language::*;
    let jsx = "<Menu.Item a={1}><div/></Menu.Item>;";
    let cases = [
        (JavaScript, "x = `a ${b + 1}`;", "a $", Some(String)),
        (JavaScript, "x = `a ${b + 1}`;", "${", Some(Keyword)),
        (JavaScript, "x = `a ${b + 1}`;", " + 1", None),
        (JavaScript, jsx, "Item a", Some(Type)),
        (JavaScript, jsx, "div", Some(Variable)),
        (JavaScript, jsx, "a=", Some(Attribute)),
        (JavaScript, jsx, "{1", Some(Keyword)),
        (Tsx, jsx, "Item a", Some(Type)),
        (JavaScript, "new URL(a, B_C);", "URL", Some(FunctionCall)),
        (JavaScript, "new URL(a, B_C);", "B_C", Some(Constant)),
        (JavaScript, "r = /a+/g;", "/a", Some(Variable)),
        (JavaScript, "r = /a+/g;", "g;", Some(Keyword)),
        (TypeScript, "let s: string = f<T>(x);", "string", Some(Type)),
        (
            TypeScript,
            "let s: string = f<T>(x);",
            "<T",
            Some(Punctuation),
        ),
        (Css, "div.a:hover {}", "div", Some(Variable)),
        (Css, "div.a:hover {}", ".a", Some(Attribute)),
        (Css, "div.a:hover {}", "hover", Some(Variant)),
        (Scss, ".t-#{$k} {}", "$k", Some(Variable)),
        (Go, "var p *T = a * b", "*T", Some(Keyword)),
        (Go, "var p *T = a * b", "* b", Some(Operator)),
        (Go, "var s string", "string", Some(Keyword)),
        (Protobuf, "message A { B b = 1; }", "B b", Some(Type)),
        (Protobuf, "message A { B b = 1; }", "b =", Some(Field)),
    ];
    for (language, text, piece, kind) in cases {
        let spans = parse_as(language, text).highlights(0..text.len());
        let offset = text.find(piece).expect("the case has the piece");
        assert_eq!(kind_at(&spans, offset), kind, "{language:?} {text} {piece}");
    }
}

// Each row is a case of group 2, with `‸` at the offset. Guards against code in a template taken for text, the keyword
// `string` of TypeScript and protobuf taken for a string, comments of other kinds, and the steps of a continuation
// after a line without `;`. A JSX line gets the JSX comment only between the tags of an element.
#[test]
fn group_2_gives_contexts_jsx_children_and_indent() {
    use Language::*;
    let at = |language, text: &str| {
        let offset = text.find('‸').expect("the case marks the offset");
        (parse_as(language, &text.replace('‸', "")), offset)
    };
    let contexts = [
        (JavaScript, "x = `a‸ ${b}`;", Context::String),
        (JavaScript, "x = `a ${‸b}`;", Context::Code),
        (TypeScript, "let s: str‸ing;", Context::Code),
        (Protobuf, "message A { str‸ing s = 1; }", Context::Code),
        (Go, "r := 'a‸'", Context::Char),
        (Css, "a { /* b‸ */ }", Context::BlockComment),
        (Scss, "a { // b‸\n}", Context::LineComment("//")),
    ];
    for (language, text, expected) in contexts {
        let (syntax, offset) = at(language, text);
        assert_eq!(syntax.context(offset), expected, "{text}");
    }

    let jsx = "x = (\n  <div\n    a={1}>\n    <b>c</b>\n    text\n    {d}\n  </div>\n);\n";
    let syntax = parse_as(JavaScript, jsx);
    let children: Vec<bool> = (0..9)
        .map(|line| {
            let start = jsx
                .split_inclusive('\n')
                .take(line)
                .map(str::len)
                .sum::<usize>();
            let code = jsx.len() - jsx[start..].trim_start_matches(' ').len();
            syntax.in_jsx_children(code)
        })
        .collect();
    assert_eq!(
        children,
        [false, false, false, true, true, true, false, false, false]
    );

    let (syntax, offset) = at(JavaScript, "function f() {\n  g()‸\n}");
    assert_eq!(syntax.indent(offset, None), "  ");
    let (syntax, _) = at(Go, "‸package a");
    assert_eq!(syntax.indent_unit(), "\t");
    let (syntax, _) = at(Css, "‸a {\n\tb: c;\n}\nd {\n\te: f;\n}\n");
    assert_eq!(syntax.indent_unit(), "\t");
}
