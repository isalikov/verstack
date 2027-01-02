//! Measures `verstack-syntax` against the limits in `docs/specs/editor.md`, "Speed". Run it in release:
//!
//! ```sh
//! scripts/heavy cargo run --release -p verstack-syntax --example syntax_speed
//! ```
//!
//! With the argument `unclosed` it measures only the runs of unclosed brackets.

use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use verstack_syntax::{Language, Parser, Syntax, plain_selection_steps};
use verstack_text::{Document, Edit, Snapshot, StepId};

const LINES: usize = 200_000;

fn main() {
    if std::env::args().all(|argument| argument != "unclosed") {
        rust_files();
        long_line();
    }
    let lines = |line: &str| line.repeat(100_000);
    unclosed(
        Language::Rust,
        "(",
        format!("fn main() {{\n{}", lines("    (\n")),
    );
    unclosed(Language::JavaScript, "`${", lines("    `${\n"));
    unclosed(
        Language::Go,
        "[]",
        format!("package a\n\nfunc f() {{\n{}", lines("    []\n")),
    );
}

fn rust_files() {
    let text = rust_file(LINES);
    let mut document = Document::new(&text);
    println!(
        "A Rust file of {} lines, {:.1} MB\n",
        document.snapshot().line_count(),
        text.len() as f64 / 1e6
    );
    println!("| Operation | Median | Slowest |\n|---|---|---|");

    let mut parser = Parser::new(Language::Rust);
    let mut syntax = None;
    time("first parse", 1, || {
        syntax = Some(parser.parse(&document.snapshot(), &[]).unwrap());
    });
    let lines = document.snapshot().line_count();
    let places = [("start", 10), ("middle", lines / 2), ("end", lines - 150)];

    for (place, line) in places {
        let at = after(&document.snapshot(), line, "let mut out");
        time(
            &format!("parse after one typed character, {place}"),
            20,
            || {
                let patch = type_at(&mut document, at, "x");
                syntax = Some(parser.parse(&document.snapshot(), &[patch]).unwrap());
            },
        );
    }
    let syntax = syntax.unwrap();
    let snapshot = document.snapshot();
    for (place, line) in places {
        let range = snapshot.line_range(line).start..snapshot.line_range(line + 99).end;
        time(&format!("highlights for 100 lines, {place}"), 200, || {
            black_box(syntax.highlights(range.clone()));
        });
    }
    for (place, line) in places {
        let at = after(&snapshot, line, "строка 😀 te");
        time(&format!("selection_steps, {place}"), 200, || {
            black_box(syntax.selection_steps(at..at));
        });
    }
    let at = after(&snapshot, lines / 2, "строка 😀 te");
    time("plain_selection_steps, middle", 200, || {
        black_box(plain_selection_steps(&snapshot, at..at));
    });

    // A quote that opens a string turns the rest of the file inside out: the worst case of one typed character.
    let at = snapshot.line_range(lines / 2).start;
    time("parse after a typed `\"`, middle", 1, || {
        let patch = type_at(&mut document, at, "\"");
        black_box(parser.parse(&document.snapshot(), &[patch]));
    });
}

/// 100,000 unclosed brackets, as after a paste of broken text: tree-sitter puts them in one error node. The rule is in
/// `docs/specs/languages-2.md`, section 6.
fn unclosed(language: Language, line: &str, text: String) {
    let mut document = Document::new(&text);
    println!(
        "\n{language:?}, 100,000 lines of {line:?}\n\n| Operation | Median | Slowest |\n|---|---|---|"
    );
    let mut parser = Parser::new(language);
    let mut syntax = parser.parse(&document.snapshot(), &[]).unwrap();
    let at = text.len();
    time("parse after one typed character, end", 20, || {
        let patch = type_at(&mut document, at, "x");
        syntax = parser.parse(&document.snapshot(), &[patch]).unwrap();
    });
    let snapshot = document.snapshot();
    let lines = snapshot.line_count();
    let range = snapshot.line_range(lines.saturating_sub(60)).start..snapshot.len();
    let at = snapshot.len();
    time("highlights for 60 lines, end", 20, || {
        black_box(syntax.highlights(range.clone()));
    });
    time("context and indent, end", 20, || {
        black_box((syntax.context(at), syntax.indent(at, None)));
    });
    time("selection_steps, end", 20, || {
        black_box(syntax.selection_steps(at..at));
    });
}

/// A file of one line of 1 MB between two functions.
fn long_line() {
    let words: Vec<String> = (0..50_000).map(|i| format!("\"строка {i} 😀\"")).collect();
    let text = format!(
        "fn before() {{}}\nconst WORDS: &[&str] = &[{}];\nfn after() {{}}\n",
        words.join(", ")
    );
    let mut document = Document::new(&text);
    println!(
        "\nA line of {:.1} MB\n\n| Operation | Median | Slowest |\n|---|---|---|",
        document.snapshot().line_range(1).len() as f64 / 1e6
    );
    let mut parser = Parser::new(Language::Rust);
    let mut syntax: Option<Syntax> = None;
    time("first parse", 1, || {
        syntax = Some(parser.parse(&document.snapshot(), &[]).unwrap());
    });
    let middle = text.len() / 2;
    let at = middle + text[middle..].find("строка").unwrap() + "ст".len();
    time("parse after one typed character, middle", 20, || {
        let patch = type_at(&mut document, at, "x");
        syntax = Some(parser.parse(&document.snapshot(), &[patch]).unwrap());
    });
    let syntax = syntax.unwrap();
    let start = document.snapshot().clip(middle);
    time("highlights for 300 bytes, middle", 200, || {
        black_box(syntax.highlights(start..start + 300));
    });
    time("selection_steps, middle", 200, || {
        black_box(syntax.selection_steps(at..at));
    });
}

/// The offset after the first `piece` at or after the start of `line`.
fn after(snapshot: &Snapshot, line: usize, piece: &str) -> usize {
    let start = snapshot.line_range(line).start;
    let rest = snapshot.text(start..snapshot.len());
    start + rest.find(piece).unwrap() + piece.len()
}

fn type_at(document: &mut Document, at: usize, text: &str) -> std::sync::Arc<verstack_text::Patch> {
    document.apply(
        vec![Edit {
            range: at..at,
            text: text.into(),
        }],
        StepId::new(),
        None,
    )
}

fn time(name: &str, runs: usize, mut f: impl FnMut()) {
    let mut times: Vec<Duration> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "| {name} | {:.3?} | {:.3?} |",
        times[runs / 2],
        times[runs - 1]
    );
}

/// Functions with doc comments, attributes, strings in Russian with emoji, comments, generics and a match: about 50
/// bytes per line.
fn rust_file(lines: usize) -> String {
    let mut text =
        String::from("//! A file for the speed check.\n\nuse std::collections::HashMap;\n\n");
    let mut count = 4;
    for i in 0.. {
        let block = format!(
            r#"/// Документация для функции {i}: что она делает, зачем она нужна и когда её вызывать. 😀
#[inline]
pub fn function_{i}(value: &str, count: usize) -> Result<String, Error> {{
    let mut out = String::with_capacity(count + value.len());
    // A comment in Russian: строка {i} 😀, and some more words here to make the line longer.
    for (index, ch) in value.chars().enumerate() {{
        if index % 2 == 0 && ch.is_alphanumeric() {{
            out.push(ch);
        }} else {{
            out.push_str("строка 😀 text with a few more words in it");
        }}
    }}
    let map: HashMap<&'static str, usize> = HashMap::from([("one", 1), ("two", 2), ("three", 3)]);
    match count {{
        0 => Err(Error::Empty {{ index: {i} }}),
        1..=9 => Ok(format!("{{out}} {{}} {{:?}}", count, map.get("one").copied().unwrap_or_default())),
        _ => Ok(out.repeat(map.len()).trim_end().to_string()),
    }}
}}

"#
        );
        count += block.matches('\n').count();
        text.push_str(&block);
        if count >= lines {
            break;
        }
    }
    text
}
