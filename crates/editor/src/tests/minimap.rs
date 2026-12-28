//! The map between the lines, the minimap and its box: section 5 of `docs/specs/minimap.md`.

use gpui_kit::EntityId;
use verstack_text::Document;

use crate::{
    minimap::{Map, Source, Store},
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
/// end; and a view that asks for new runs only after it passes their edge, so that each second frame of a slow drag
/// shows empty rows.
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
            let (_, asked) = store.next(key, count).unwrap();
            store.done(view, source().runs(asked));
            assert!(
                !store.want(view, lines, key, count),
                "{rows} rows at {start}"
            );
            assert!(store.next(key, count).is_none(), "{rows} rows at {start}");
        }
    }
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
            let (_, asked) = store.next(key, count).unwrap();
            store.done(view, source().runs(asked));
        }
    }
}
