use std::ops::Range;

use proptest::{collection::vec, prelude::*};
use verstack_text::{Document, Edit, Snapshot, StepId};

use crate::{Highlight, Language, Parser, Syntax, plain_selection_steps};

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
    Parser::new(Language::Rust).parse(&Document::new(text).snapshot(), &[])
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
            check(&parser.parse(&snapshot, &patches))?;
        }
        // Back to the code without errors, so that the whole trees must be equal.
        let mut patches = Vec::new();
        while let Some(reverted) = document.undo() {
            patches.extend(reverted.patches);
        }
        check(&parser.parse(&document.snapshot(), &patches))?;
    }
}

/// Compares a tree with the tree of a parse from the start. After a syntax error, the recovery of tree-sitter can
/// take another way when it reuses old nodes, so then only the tokens are checked.
fn check(incremental: &Syntax) -> Result<(), TestCaseError> {
    let full = Parser::new(Language::Rust).parse(&incremental.0.snapshot, &[]);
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
// `//` in it, a nested comment, names in an attribute, and a range that starts inside a string. Also checks that
// the spans are sorted, do not overlap and stay in the range.
#[test]
fn highlights_mark_the_tricky_tokens() {
    let text = r###"#[derive(Debug)]
struct S<'a> { name: &'a str }
fn f(x: char) -> char {
    let c = 'a';
    let r = r#"say "hi" // no comment"#;
    /* outer /* inner */ still outer */
    println!("{}", c);
    x
}
"###;
    let syntax = parse(text);
    let all = syntax.highlights(0..text.len());
    for pair in all.windows(2) {
        assert!(pair[0].0.end <= pair[1].0.start, "{pair:?}");
    }
    let at = |piece: &str, from: usize| kind_at(&all, text[from..].find(piece).unwrap() + from);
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
