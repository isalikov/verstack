//! The map between the lines, the minimap and its box: section 5 of `docs/specs/minimap.md`.

use std::{cell::Cell, ops::Range};

use gpui_kit::EntityId;
use verstack_text::Document;

use crate::{
    minimap::{self, LineCells, Map, Marks, Source, Store},
    scroll::Scroll,
};

/// The mistakes: a box that goes out of the minimap at the end of a long file (Sublime Text issue 1946), a drag that
/// jumps when it starts, and a press that brings another line to the middle of the view.
#[test]
fn minimap_box_follows_the_scroll() {
    let (height, view) = (20., 660.);
    for lines in [30, 100, 200_000] {
        let map = Map::new(lines, height, view, 2.);
        let max = Scroll::max_y_of(lines, height, view);
        for y in [0., (max / 2.).round(), max] {
            let place = format!("{lines} lines at {y}");
            let top = map.box_top(y);
            assert!(top >= 0., "{place}");
            assert!(top + map.box_height() <= view as f64 + 1e-6, "{place}");
            assert!((map.y_for_box_top(top) - y).abs() <= 1e-6 * max, "{place}");
            let first = (y / height as f64) as usize;
            assert!(map.line_at(top, y).abs_diff(first) <= 1, "{place}");
            let rows = map.rows(y, lines);
            assert!(rows.contains(&first) && rows.end <= lines, "{place}");
            let pressed = (rows.start + rows.len() / 2).min(lines - 1);
            let middle = map.y_for_middle(pressed);
            if 0. < middle && middle < max {
                let line = (middle + view as f64 / 2.) / height as f64;
                assert_eq!(line, pressed as f64 + 0.5, "{place}");
            }
        }
        // At the end the box reaches the bottom of a minimap that the content fills.
        if lines == 200_000 {
            assert!((map.box_top(max) + map.box_height() - view as f64).abs() < 1e-6);
        }
    }
}

/// The mistakes: runs of a job that do not cover the lines that asked for them, so that jobs follow each other without
/// end; runs of a closed view that stay; and a view that asks for new runs only after it passes their edge, so that
/// each second frame of a slow drag shows empty rows.
#[test]
fn minimap_jobs_end_and_start_before_the_edge() {
    let snapshot = Document::new(&"fn main() {}\n".repeat(20_000)).snapshot();
    let count = snapshot.line_count();
    let source = || Source {
        snapshot: snapshot.clone(),
        syntax: None,
        patches: None,
    };
    let key = source().key();
    let view = EntityId::from(1);
    for rows in [37, 372, 1000, 1500] {
        for start in [0, count / 2, count - rows] {
            let mut store = Store::default();
            let lines = start..start + rows;
            assert!(store.want(view, lines.clone(), key, count));
            let asked = store.next(key, count).unwrap();
            store.done(source().runs(asked));
            assert!(
                !store.want(view, lines, key, count),
                "{rows} rows at {start}"
            );
            assert!(store.next(key, count).is_none(), "{rows} rows at {start}");
        }
    }
    // A view that closes while its job runs leaves no runs: they would stay as long as the document.
    let mut store = Store::default();
    store.want(view, 0..372, key, count);
    let asked = store.next(key, count).unwrap();
    store.drop_view(view);
    store.done(source().runs(asked));
    assert!(store.newest().is_empty());
    // A drag of the scrollbar thumb by 1 pt in each frame moves a minimap of 372 rows by about 270 lines. A job ends
    // before the next frame.
    let mut store = Store::default();
    for start in (0..count - 372).step_by(270) {
        let lines = start..start + 372;
        let newest = store.newest();
        let drawn = newest
            .iter()
            .any(|runs| runs.line(lines.start).is_some() && runs.line(lines.end - 1).is_some());
        assert!(start == 0 || drawn, "empty rows at {start}");
        if store.want(view, lines, key, count) {
            let asked = store.next(key, count).unwrap();
            store.done(source().runs(asked));
        }
    }
}

/// The mistakes: a mark at the bytes of its text instead of its cells after a tab or a wide character, an empty mark
/// that does not show, and a mark past the last column that goes out of the minimap.
#[test]
fn minimap_marks_take_the_cells_of_their_text() {
    let long = format!("{}x", "a".repeat(120));
    let snapshot = Document::new(&format!("\tlet x = 1;\n日本 x\n{long}\n")).snapshot();
    let cells = |line: usize, from: usize, to: usize| {
        let start = snapshot.line_range(line).start;
        LineCells::new(&snapshot, line).cells(start + from..start + to)
    };
    assert_eq!(cells(0, 5, 6), 8..9);
    assert_eq!(cells(1, 7, 8), 5..6);
    assert_eq!(cells(0, 5, 5), 8..10);
    assert_eq!(cells(2, 120, 121), 98..100);
    assert_eq!(cells(2, 95, 110), 95..100);
    assert_eq!(cells(0, 0, 11), 0..14);
}

/// The mistakes: work that grows with the count of marks, so that a line of 1.2 MB with a match every 3 bytes takes
/// most of a second in each frame; marks after the last column that stack into a bright column; and marks of one
/// kind that cover each other, so that their colour adds up.
#[test]
fn minimap_marks_cost_the_columns_not_the_count() {
    let snapshot = Document::new(&format!("{}\nab\n", "ab ".repeat(400_000))).snapshot();
    let matches: Vec<Range<usize>> = (0..400_000).map(|i| 3 * i..3 * i + 1).collect();
    let looked = Cell::new(0);
    let mut marks = Marks::new(&snapshot, 0..2);
    let count = |range: &Range<usize>| {
        looked.set(looked.get() + 1);
        range.clone()
    };
    marks.sorted(|line| {
        let list = minimap::from_line(&matches, count, line);
        list.iter().map(|range| (count(range), Some(())))
    });
    // A binary search, the 33 matches before the edge and one after it.
    assert!(
        looked.get() < 2 * (20 + 40),
        "{} ranges looked at",
        looked.get()
    );
    let edge: Vec<_> = (marks.marks.iter())
        .filter(|(line, cells, _)| *line == 0 && cells.end == minimap::COLUMNS)
        .collect();
    assert_eq!(edge.len(), 1);
    assert_eq!(marks.marks.len(), 34);

    // Problems that cover each other on a line are one mark.
    let mut marks = Marks::new(&snapshot, 1..2);
    let start = snapshot.line_range(1).start;
    for range in [start..start + 2, start..start + 1, start + 1..start + 2] {
        let cells = marks.cells(1).cells(range);
        marks.push(1, cells, ());
    }
    assert_eq!(marks.marks, [(1, 0..2, ())]);
}
