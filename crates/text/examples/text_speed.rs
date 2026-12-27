//! Measures the text engine against the limits in `docs/specs/editor.md`, "Speed". Run it in release:
//!
//! ```sh
//! scripts/heavy cargo run --release -p verstack-text --example text_speed
//! ```

use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use verstack_text::{Anchors, Document, Edit, Selection, Selections, StepId};

const LINES: usize = 200_000;
const CARETS: usize = 1_000;

fn main() {
    let line = "    let s = \"строка 😀 text\"; // 50 bytes\n";
    let text = line.repeat(LINES);
    println!("{LINES} lines, {:.1} MB\n", text.len() as f64 / 1e6);

    let start = Instant::now();
    let mut document = Document::new(&text);
    report("load", start.elapsed());
    let mut random = Random(1);

    time("snapshot", 1_000_000, |_| {
        black_box(document.snapshot());
    });

    let snapshot = document.snapshot();
    let len = snapshot.len();
    time("line to offset", 1_000_000, |_| {
        black_box(snapshot.line_range(random.below(LINES)));
    });
    time("offset to line and column", 1_000_000, |_| {
        black_box(snapshot.point(snapshot.clip(random.below(len))));
    });
    time("offset to UTF-16", 1_000_000, |_| {
        black_box(snapshot.utf16_offset(snapshot.clip(random.below(len))));
    });
    time("UTF-16 to offset", 1_000_000, |_| {
        black_box(snapshot.offset_of_utf16(random.below(len)));
    });
    time("one cluster step", 1_000_000, |_| {
        black_box(snapshot.next_caret(snapshot.clip(random.below(len))));
    });
    time("edits_to, one changed line", 1, |_| {
        let mut new = text.clone();
        new.insert_str(len / 2 - len / 2 % line.len(), "// new\n");
        black_box(snapshot.edits_to(&new));
    });
    drop(snapshot);

    time("type one character, a new step each time", 100_000, |_| {
        let offset = document.snapshot().clip(random.below(len));
        black_box(document.apply(
            vec![Edit {
                range: offset..offset,
                text: "x".into(),
            }],
            StepId::new(),
            None,
        ));
    });

    // Typing at 1,000 carets in one step: each caret moves after its new character.
    let mut carets = random_offsets(&document, &mut random);
    let step = StepId::new();
    let mut patch = None;
    time("type at 1,000 carets, one step", 100, |_| {
        let edits = carets
            .iter()
            .map(|&offset| Edit {
                range: offset..offset,
                text: "y".into(),
            })
            .collect();
        patch = Some(document.apply(edits, step, None));
        for (i, caret) in carets.iter_mut().enumerate() {
            *caret += i + 1;
        }
    });
    time("undo and redo of this step, each", 100, |_| {
        black_box(document.undo());
        black_box(document.redo());
    });

    let patch = patch.expect("typed above");
    let selections = Selections::new(
        carets
            .iter()
            .map(|&offset| Selection {
                tail: offset,
                caret: offset,
                goal: Some(4),
            })
            .collect(),
        0,
    );
    time(
        "move 1,000 carets through a patch of 1,000 hunks",
        10_000,
        |_| {
            let mut moved = selections.clone();
            moved.move_through(&patch);
            black_box(moved);
        },
    );

    // A typing step of 100 characters at one place.
    let offset = document.snapshot().clip(len / 2);
    let step = StepId::new();
    for i in 0..100 {
        document.apply(
            vec![Edit {
                range: offset + i..offset + i,
                text: "z".into(),
            }],
            step,
            None,
        );
    }
    let mut undo = Duration::ZERO;
    time("undo of a typing step, with redo", 10_000, |_| {
        let start = Instant::now();
        black_box(document.undo());
        undo += start.elapsed();
        black_box(document.redo());
    });
    report("undo of a typing step, alone", undo / 10_000);

    let snapshot = document.snapshot();
    let ranges = (0..100_000)
        .map(|i| {
            let start = snapshot.clip(random.below(snapshot.len()));
            (start..snapshot.clip(start + 20), i)
        })
        .collect();
    drop(snapshot);
    let mut anchors = Anchors::new(document.version(), ranges);
    let mut moving = Duration::ZERO;
    time("type one character and move 100,000 anchors", 100, |_| {
        let offset = document.snapshot().clip(random.below(len));
        document.apply(
            vec![Edit {
                range: offset..offset,
                text: "x".into(),
            }],
            StepId::new(),
            None,
        );
        let start = Instant::now();
        assert!(anchors.advance(&document));
        moving += start.elapsed();
    });
    report(
        "move 100,000 anchors through one patch, alone",
        moving / 100,
    );

    let long = Document::new(&"a".repeat(1 << 20)).snapshot();
    time(
        "one cluster step in a line of 1 MB of `a`",
        1_000_000,
        |_| {
            black_box(long.next_caret(random.below(long.len())));
        },
    );
    time("Next Word over a word of 1 MB", 1, |_| {
        black_box(long.next_word(0));
    });
    let emoji = Document::new(&"👨‍👩‍👧".repeat((1 << 20) / 18)).snapshot();
    time(
        "one cluster step in a line of 1 MB of joined emoji",
        1_000_000,
        |_| {
            black_box(emoji.previous_caret(emoji.clip(random.below(emoji.len()))));
        },
    );
}

fn random_offsets(document: &Document, random: &mut Random) -> Vec<usize> {
    let snapshot = document.snapshot();
    let mut offsets: Vec<usize> = (0..CARETS)
        .map(|_| snapshot.clip(random.below(snapshot.len())))
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    offsets
}

fn time(name: &str, times: u32, mut action: impl FnMut(u32)) {
    let start = Instant::now();
    for i in 0..times {
        action(i);
    }
    report(name, start.elapsed() / times);
}

fn report(name: &str, time: Duration) {
    println!("{name:<52} {time:>10.2?}");
}

/// A small generator, so that the example needs no dependency.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}
