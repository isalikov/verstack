use std::{
    iter,
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};

use proptest::prelude::*;
use regex_automata::{Input, meta, util::syntax};
use unicode_segmentation::UnicodeSegmentation;

use super::*;

/// One to four bytes for each character, line breaks, `\r`, a joined emoji, a flag, a combining mark.
const PIECES: [&str; 12] = [
    "a",
    "_",
    " ",
    "я",
    "日",
    "😀",
    "\n",
    "\r",
    "\r\n",
    "👨‍👩‍👧",
    "🇯🇵",
    "e\u{301}",
];

/// The pieces without a line break.
const LINE_PIECES: [usize; 10] = [0, 1, 2, 3, 4, 5, 7, 9, 10, 11];

fn caret(offset: usize) -> Selection {
    Selection {
        tail: offset,
        caret: offset,
        goal: None,
    }
}

fn edit(range: Range<usize>, text: &str) -> Edit {
    Edit {
        range,
        text: text.to_owned(),
    }
}

fn insert(document: &mut Document, offset: usize, text: &str, step: StepId) {
    document.apply(vec![edit(offset..offset, text)], step, None);
}

fn text(document: &Document) -> String {
    let snapshot = document.snapshot();
    snapshot.text(0..snapshot.len()).into_owned()
}

fn boundaries(text: &str) -> Vec<usize> {
    (0..=text.len())
        .filter(|&i| text.is_char_boundary(i))
        .collect()
}

/// The caret stops of UAX #29, with `\r\n` as two clusters.
fn caret_stops(text: &str) -> Vec<usize> {
    let mut stops: Vec<usize> = text
        .grapheme_indices(true)
        .flat_map(|(i, cluster)| {
            if cluster == "\r\n" {
                vec![i, i + 1]
            } else {
                vec![i]
            }
        })
        .collect();
    stops.push(text.len());
    stops
}

/// Where the pieces of the rope end.
fn piece_ends(snapshot: &Snapshot) -> Vec<usize> {
    snapshot
        .chunks(0..snapshot.len())
        .scan(0, |end, chunk| {
            *end += chunk.len();
            Some(*end)
        })
        .collect()
}

/// The offsets to check: all of a short text. In a long text, the offsets near `points` and some others, so that
/// each check stays fast.
fn sample(text: &str, points: &[usize]) -> Vec<usize> {
    if text.len() <= 600 {
        return boundaries(text);
    }
    let mut offsets: Vec<usize> = points
        .iter()
        .flat_map(|&point| point.saturating_sub(8)..point + 9)
        .chain((0..text.len()).step_by(97))
        .chain([text.len()])
        .filter(|&offset| text.is_char_boundary(offset))
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    offsets
}

#[derive(Clone, Debug)]
enum Op {
    /// Seeds of positions and texts. The positions become sorted ranges that can touch or be empty. `reverse`
    /// gives the edits in the other order. `step` chooses a new step, the current one or an old one.
    Edit {
        edits: Vec<(usize, usize, Vec<usize>)>,
        reverse: bool,
        step: usize,
    },
    Undo,
    Redo,
    /// Brings back the text before the open step with the same step, as a cancelled composition does.
    Revert,
    Snapshot,
    /// Marks an earlier snapshot or the current one as saved.
    Save(usize),
    Anchors(Vec<(usize, usize)>),
}

fn op() -> impl Strategy<Value = Op> {
    let edit = (
        any::<usize>(),
        any::<usize>(),
        prop::collection::vec(0..PIECES.len(), 0..3),
    );
    // Many edits build a new rope, a few go into the rope one by one.
    let edits = prop_oneof![
        5 => prop::collection::vec(edit.clone(), 1..4),
        1 => prop::collection::vec(edit, 32..40),
    ];
    prop_oneof![
        6 => (edits, any::<bool>(), any::<usize>())
            .prop_map(|(edits, reverse, step)| Op::Edit { edits, reverse, step }),
        3 => Just(Op::Undo),
        2 => Just(Op::Redo),
        1 => Just(Op::Revert),
        1 => Just(Op::Snapshot),
        1 => any::<usize>().prop_map(Op::Save),
        1 => prop::collection::vec((any::<usize>(), any::<usize>()), 1..4).prop_map(Op::Anchors),
    ]
}

/// A short text, or some lines of several pieces of the rope each.
fn initial_text() -> impl Strategy<Value = String> {
    let short = prop::collection::vec(0..PIECES.len(), 0..12)
        .prop_map(|pieces| pieces.iter().map(|&i| PIECES[i]).collect::<String>());
    let pattern = prop::collection::vec(prop::sample::select(LINE_PIECES.to_vec()), 1..6);
    let long = prop::collection::vec((pattern, 40..120usize), 1..4).prop_map(|lines| {
        let lines: Vec<String> = lines
            .iter()
            .map(|(pattern, times)| {
                let words: String = pattern.iter().map(|&i| PIECES[i]).chain([" "]).collect();
                words.repeat(*times)
            })
            .collect();
        lines.join("\n")
    });
    prop_oneof![7 => short, 1 => long]
}

/// The history as the specification says it, with whole texts.
#[derive(Default)]
struct Model {
    text: String,
    undo: Vec<ModelStep>,
    redo: Vec<ModelStep>,
    open: Option<StepId>,
    last: Option<StepId>,
}

struct ModelStep {
    id: StepId,
    text_before: String,
    text_after: String,
    before: Option<Selections>,
    after: Option<Selections>,
}

impl Model {
    fn apply(&mut self, text: String, changed: bool, step: StepId, before: Option<Selections>) {
        self.last = Some(step);
        if !changed {
            return;
        }
        self.redo.clear();
        match self.undo.last_mut() {
            Some(top) if self.open == Some(step) && top.id == step => {
                top.text_after = text.clone();
                top.after = None;
            }
            _ => self.undo.push(ModelStep {
                id: step,
                text_before: self.text.clone(),
                text_after: text.clone(),
                before,
                after: None,
            }),
        }
        self.open = Some(step);
        if self.undo.last().is_some_and(|top| top.text_before == text) {
            self.undo.pop();
            self.open = None;
        }
        self.text = text;
    }

    /// Only the view of the last transaction stores its selections.
    fn set_after(&mut self, after: Selections) {
        if let Some(top) = self.undo.last_mut()
            && self.open == Some(top.id)
            && self.last == self.open
        {
            top.after = Some(after);
        }
    }

    fn undo(&mut self) -> Option<Option<Selections>> {
        let step = self.undo.pop()?;
        self.open = None;
        self.text = step.text_before.clone();
        let selections = step.before.clone();
        self.redo.push(step);
        Some(selections)
    }

    fn redo(&mut self) -> Option<Option<Selections>> {
        let step = self.redo.pop()?;
        self.open = None;
        self.text = step.text_after.clone();
        let selections = step.after.clone();
        self.undo.push(step);
        Some(selections)
    }
}

fn make_edits(text: &str, seeds: &[(usize, usize, Vec<usize>)], reverse: bool) -> Vec<Edit> {
    let b = boundaries(text);
    let mut positions: Vec<usize> = seeds
        .iter()
        .flat_map(|&(x, y, _)| [b[x % b.len()], b[y % b.len()]])
        .collect();
    positions.sort_unstable();
    let mut edits: Vec<Edit> = seeds
        .iter()
        .zip(positions.chunks(2))
        .map(|((_, _, pieces), pair)| Edit {
            range: pair[0]..pair[1],
            text: pieces.iter().map(|&i| PIECES[i]).collect(),
        })
        .collect();
    if reverse {
        edits.reverse();
    }
    edits
}

/// The text after the edits: sorted by range, insertions at one offset in the order of the list.
fn apply_model(text: &str, edits: &[Edit]) -> String {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|edit| (edit.range.start, edit.range.end));
    let mut out = String::new();
    let mut at = 0;
    for edit in sorted {
        out.push_str(&text[at..edit.range.start]);
        out.push_str(&edit.text);
        at = edit.range.end;
    }
    out.push_str(&text[at..]);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    Other,
    Space,
}

fn kind_at(text: &str, offset: usize) -> Kind {
    let c = text[offset..].chars().next().unwrap();
    if c.is_whitespace() {
        Kind::Space
    } else if c.is_alphanumeric() || c == '_' {
        Kind::Word
    } else {
        Kind::Other
    }
}

/// The line that has `offset`, and its clusters as (start, end, kind).
fn line_clusters(
    text: &str,
    stops: &[usize],
    offset: usize,
) -> (Range<usize>, Vec<(usize, usize, Kind)>) {
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
    let clusters = stops[stops.partition_point(|&stop| stop < start)..]
        .windows(2)
        .take_while(|pair| pair[0] < end)
        .map(|pair| (pair[0], pair[1].min(end), kind_at(text, pair[0])))
        .collect();
    (start..end, clusters)
}

/// After leading whitespace, the last cluster of the run of one kind.
fn last_of_run<'a>(
    clusters: impl Iterator<Item = &'a (usize, usize, Kind)>,
) -> Option<&'a (usize, usize, Kind)> {
    let mut clusters = clusters.skip_while(|c| c.2 == Kind::Space).peekable();
    let kind = clusters.peek().map(|c| c.2);
    clusters.take_while(|c| Some(c.2) == kind).last()
}

/// The words rules of `docs/specs/editor.md`, on a `String`. `offset` is a caret stop.
fn check_words(snapshot: &Snapshot, text: &str, stops: &[usize], offset: usize) {
    let (line, clusters) = line_clusters(text, stops, offset);
    let next = if offset == line.end {
        (offset + 1).min(text.len())
    } else {
        last_of_run(clusters.iter().filter(|c| c.0 >= offset)).map_or(line.end, |c| c.1)
    };
    assert_eq!(snapshot.next_word(offset), next, "next word from {offset}");
    let previous = if offset == line.start {
        offset.saturating_sub(1)
    } else {
        last_of_run(clusters.iter().rev().filter(|c| c.1 <= offset)).map_or(line.start, |c| c.0)
    };
    assert_eq!(
        snapshot.previous_word(offset),
        previous,
        "previous word from {offset}"
    );
    let run = if clusters.is_empty() {
        offset..offset
    } else {
        let i = clusters
            .iter()
            .position(|c| c.0 == offset)
            .unwrap_or(clusters.len() - 1);
        let kind = clusters[i].2;
        let same = |c: &&(usize, usize, Kind)| c.2 == kind;
        let start = clusters[..=i]
            .iter()
            .rev()
            .take_while(same)
            .last()
            .unwrap()
            .0;
        let end = clusters[i..].iter().take_while(same).last().unwrap().1;
        start..end
    };
    assert_eq!(snapshot.run_at(offset), run, "run at {offset}");
}

/// Checks the snapshot against its text. `points` are places where the text changed.
fn check_snapshot(snapshot: &Snapshot, text: &str, points: &[usize]) {
    assert_eq!(snapshot.len(), text.len());
    assert_eq!(snapshot.text(0..text.len()), text);
    assert_eq!(snapshot.chunks(0..text.len()).collect::<String>(), text);
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(snapshot.line_count(), lines.len());
    let mut start = 0;
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(snapshot.line_range(i), start..start + line.len());
        start += line.len() + 1;
    }
    // (offset, point, UTF-16 offset) for each character boundary.
    let mut places = Vec::with_capacity(text.len() + 1);
    let (mut line, mut column, mut units) = (0, 0, 0);
    for (offset, c) in text
        .char_indices()
        .map(|(i, c)| (i, Some(c)))
        .chain(iter::once((text.len(), None)))
    {
        places.push((offset, Point { line, column }, units));
        if let Some(c) = c {
            (line, column) = if c == '\n' {
                (line + 1, 0)
            } else {
                (line, column + c.len_utf8())
            };
            units += c.len_utf16();
        }
    }
    let stops = caret_stops(text);
    let mut points = points.to_vec();
    points.extend(piece_ends(snapshot));
    let offsets = sample(text, &points);
    for &offset in &offsets {
        let &(_, point, units) = &places[places.partition_point(|place| place.0 < offset)];
        assert_eq!(snapshot.point(offset), point);
        assert_eq!(snapshot.utf16_offset(offset), units);
        // The second unit of a surrogate pair goes back to the start of the character.
        for u in [units, units + 1, units + 2] {
            let expected = places[places.partition_point(|place| place.2 <= u) - 1].0;
            assert_eq!(snapshot.offset_of_utf16(u), expected);
        }
        let chunk = snapshot.chunk_at(offset);
        assert!(text[offset..].starts_with(chunk) && chunk.is_empty() == (offset == text.len()));
        // Offsets in a character or after the end go back to the character start or the end.
        for byte in offset..offset + 4 {
            let expected = (0..=byte.min(text.len()))
                .rev()
                .find(|&i| text.is_char_boundary(i))
                .unwrap();
            assert_eq!(snapshot.clip(byte), expected);
        }
        let next = stops.get(stops.partition_point(|&stop| stop <= offset));
        assert_eq!(snapshot.next_caret(offset), *next.unwrap_or(&text.len()));
        let previous = stops.partition_point(|&stop| stop < offset).checked_sub(1);
        assert_eq!(
            snapshot.previous_caret(offset),
            previous.map_or(0, |i| stops[i])
        );
    }
    let at_stops: Vec<usize> = offsets
        .into_iter()
        .filter(|offset| stops.binary_search(offset).is_ok())
        .collect();
    for &offset in at_stops.iter().step_by(at_stops.len().div_ceil(24).max(1)) {
        check_words(snapshot, text, &stops, offset);
    }
}

/// The patch must describe the change from `old` to `new`, and move each offset as [`Patch::move_offset`] says.
fn check_patch(old: &str, new: &str, patch: &Patch) {
    let (mut old_end, mut new_end) = (0, 0);
    for hunk in &patch.hunks {
        assert!(
            old_end <= hunk.old.start && hunk.old.start <= hunk.old.end,
            "{patch:?}"
        );
        assert_eq!(
            &old[old_end..hunk.old.start],
            &new[new_end..hunk.new.start],
            "{patch:?}"
        );
        (old_end, new_end) = (hunk.old.end, hunk.new.end);
    }
    assert_eq!(&old[old_end..], &new[new_end..], "{patch:?}");
    let edges: Vec<usize> = patch
        .hunks
        .iter()
        .flat_map(|hunk| [hunk.old.start, hunk.old.end])
        .collect();
    for offset in sample(old, &edges) {
        for side in [Side::Before, Side::After] {
            let mut expected = offset;
            for hunk in &patch.hunks {
                if offset > hunk.old.end {
                    expected = hunk.new.end + (offset - hunk.old.end);
                } else {
                    if offset >= hunk.old.start {
                        expected = if side == Side::Before {
                            hunk.new.start
                        } else {
                            hunk.new.end
                        };
                    }
                    break;
                }
            }
            assert_eq!(
                patch.move_offset(offset, side),
                expected,
                "{offset} {side:?} {patch:?}"
            );
        }
    }
}

fn check_selections(selections: &Selections, text: &str) {
    let ends = |s: &Selection| (s.tail.min(s.caret), s.tail.max(s.caret));
    for pair in selections.all().windows(2) {
        let ((_, end), (start, _)) = (ends(&pair[0]), ends(&pair[1]));
        assert!(
            end < start
                || (end == start && pair[0].tail != pair[0].caret && pair[1].tail != pair[1].caret)
        );
    }
    for s in selections.all() {
        assert!(
            text.is_char_boundary(s.tail) && text.is_char_boundary(s.caret),
            "{s:?} in {text:?}"
        );
    }
}

fn run(initial: String, ops: Vec<Op>) {
    let mut document = Document::new(&initial);
    let mut model = Model {
        text: initial.clone(),
        ..Model::default()
    };
    let mut step = StepId::new();
    let mut steps = vec![step];
    let mut patches: Vec<Arc<Patch>> = Vec::new();
    let mut snapshots = vec![(document.snapshot(), initial.clone())];
    let mut saved = initial.clone();
    // With the number of patches when they were made.
    let mut anchors: Vec<(Anchors<usize>, usize)> = Vec::new();
    let b = boundaries(&initial);
    let mut other_view = Selections::new(
        vec![
            caret(0),
            Selection {
                tail: b[b.len() - 1],
                caret: b[b.len() / 2],
                goal: Some(3),
            },
        ],
        1,
    );
    check_snapshot(&document.snapshot(), &initial, &[]);

    for op in ops {
        let old = model.text.clone();
        let version = document.version();
        let mut new_patches = Vec::new();
        match op {
            Op::Edit {
                edits,
                reverse,
                step: choice,
            } => {
                // A new step, an old one again, or the current one.
                match choice % 4 {
                    0 => {
                        step = StepId::new();
                        steps.push(step);
                    }
                    1 => step = steps[steps.len() - 1 - choice / 4 % steps.len().min(3)],
                    _ => {}
                }
                let edits = make_edits(&old, &edits, reverse);
                let new = apply_model(&old, &edits);
                let changed = edits
                    .iter()
                    .any(|edit| !edit.range.is_empty() || !edit.text.is_empty());
                let before = Selections::new(
                    edits.iter().map(|edit| caret(edit.range.start)).collect(),
                    0,
                );
                let patch = document.apply(edits, step, Some(&before));
                let after = Selections::new(
                    vec![Selection {
                        goal: Some(7),
                        ..caret(new.len())
                    }],
                    0,
                );
                document.set_selections_after(&after);
                model.apply(new, changed, step, Some(before));
                model.set_after(after);
                if changed {
                    new_patches.push(patch);
                } else {
                    assert_eq!(
                        *patch,
                        Patch {
                            before: version,
                            after: version,
                            hunks: Vec::new()
                        }
                    );
                }
            }
            Op::Undo => {
                let reverted = document.undo();
                assert_eq!(
                    reverted.as_ref().map(|r| &r.selections),
                    model.undo().as_ref()
                );
                new_patches.extend(reverted.into_iter().flat_map(|r| r.patches));
            }
            Op::Redo => {
                let reverted = document.redo();
                assert_eq!(
                    reverted.as_ref().map(|r| &r.selections),
                    model.redo().as_ref()
                );
                new_patches.extend(reverted.into_iter().flat_map(|r| r.patches));
            }
            Op::Revert => {
                let target = match model.undo.last() {
                    Some(top) if model.open == Some(top.id) => top.text_before.clone(),
                    _ => initial.clone(),
                };
                let edits = document.snapshot().edits_to(&target);
                assert_eq!(apply_model(&old, &edits), target);
                let changed = !edits.is_empty();
                let patch = document.apply(edits, step, None);
                model.apply(target, changed, step, None);
                if changed {
                    new_patches.push(patch);
                }
            }
            Op::Snapshot => snapshots.push((document.snapshot(), old.clone())),
            Op::Save(choice) => {
                let (snapshot, text) = snapshots
                    .get(choice % (snapshots.len() + 1))
                    .cloned()
                    .unwrap_or_else(|| (document.snapshot(), old.clone()));
                document.mark_saved(&snapshot);
                saved = text;
            }
            Op::Anchors(seeds) => {
                let b = boundaries(&old);
                let ranges = seeds
                    .iter()
                    .enumerate()
                    .map(|(i, &(x, y))| {
                        let (x, y) = (b[x % b.len()], b[y % b.len()]);
                        (x.min(y)..x.max(y), i)
                    })
                    .collect();
                anchors.push((Anchors::new(version, ranges), patches.len()));
            }
        }

        // One transaction, one undo or one redo makes one patch, and the versions follow each other.
        assert!(new_patches.len() <= 1);
        let mut points = Vec::new();
        if let Some(patch) = new_patches.pop() {
            assert_eq!((patch.before, patch.after), (version, document.version()));
            assert!(patch.after > patch.before);
            check_patch(&old, &model.text, &patch);
            other_view.move_through(&patch);
            points.extend(
                patch
                    .hunks
                    .iter()
                    .flat_map(|hunk| [hunk.new.start, hunk.new.end]),
            );
            patches.push(patch);
        } else {
            assert_eq!(document.version(), version);
        }
        check_selections(&other_view, &model.text);
        check_snapshot(&document.snapshot(), &model.text, &points);
        assert_eq!(
            document
                .next_undo()
                .map(|next| (next.step, next.selections.cloned())),
            model.undo.last().map(|top| (top.id, top.after.clone()))
        );
        assert!(
            document.is_modified() || model.text == saved,
            "not modified, but the text differs from the saved one"
        );
    }

    for (snapshot, text) in &snapshots {
        check_snapshot(snapshot, text, &[]);
    }
    for (mut anchors, made_at) in anchors {
        let since = document.patches_since(anchors.version()).unwrap();
        assert_eq!(since, patches[made_at..]);
        let mut expected = anchors.ranges().to_vec();
        for patch in &since {
            for (range, _) in &mut expected {
                let start = patch.move_offset(range.start, Side::After);
                let end = patch.move_offset(range.end, Side::Before);
                *range = start.min(end)..end;
            }
        }
        assert!(anchors.advance(&document));
        assert_eq!(anchors.version(), document.version());
        let mut ranges = anchors.ranges().to_vec();
        assert!(ranges.is_sorted_by_key(|(range, _)| range.start));
        ranges.sort_by_key(|(range, i)| (range.start, range.end, *i));
        expected.sort_by_key(|(range, i)| (range.start, range.end, *i));
        assert_eq!(ranges, expected);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Mistakes: a wrong offset after an edit, undo or redo; undo that does not give back the exact text and
    /// selections; a step that changes nothing and stays in the history; an old step that joins again;
    /// patches that do not describe the change; anchors that miss a patch; an old snapshot that changes; wrong
    /// lines, points, UTF-16 offsets, caret stops or word moves where the text crosses two pieces of the rope;
    /// carets of another view that land inside a character; edits from `edits_to` that do not make the text;
    /// `is_modified` that is `false` while the text differs from the saved one; a transaction of many edits that
    /// builds a new rope and gives another text, other lines or other positions than edits one by one.
    #[test]
    fn edits_and_undo_agree_with_a_model_of_whole_texts(
        initial in initial_text(),
        ops in prop::collection::vec(op(), 1..40),
    ) {
        run(initial, ops);
    }
}

/// Mistakes: transactions of two views join into one step; a step goes on after undo or after an edit of
/// another view; an edit of another view that changes nothing ends a step; save ends a step; the stages of an
/// input method composition become steps of their own; a cancelled composition leaves a step that ⌘Z spends
/// without a change.
#[test]
fn undo_steps() {
    let mut document = Document::new("");
    // View A types, the file is saved, view B changes nothing, view A types on.
    let a = StepId::new();
    insert(&mut document, 0, "he", a);
    document.mark_saved(&document.snapshot());
    insert(&mut document, 2, "", StepId::new());
    insert(&mut document, 2, "llo", a);
    // View B types between two transactions of A.
    insert(&mut document, 0, ">", StepId::new());
    insert(&mut document, 6, "!", a);
    for expected in [">hello", "hello", ""] {
        document.undo();
        assert_eq!(text(&document), expected);
    }
    // A step on top that was reached by undo takes no more transactions.
    document.redo();
    insert(&mut document, 5, "?", a);
    document.undo();
    assert_eq!(text(&document), "hello");

    // A committed composition joins the typing step.
    let mut document = Document::new("");
    let typing = StepId::new();
    insert(&mut document, 0, "ab", typing);
    insert(&mut document, 2, "n", typing);
    document.apply(vec![edit(2..3, "に")], typing, None);
    document.apply(vec![edit(2..5, "日本")], typing, None);
    document.undo();
    assert_eq!(text(&document), "");
    document.redo();
    assert_eq!(text(&document), "ab日本");

    // A cancelled composition after typing leaves only the typing.
    let typing = StepId::new();
    insert(&mut document, 8, "c", typing);
    insert(&mut document, 9, "n", typing);
    document.apply(vec![edit(9..10, "に")], typing, None);
    document.apply(vec![edit(9..12, "")], typing, None);
    document.undo();
    assert_eq!(text(&document), "ab日本");

    // A cancelled composition on its own leaves no step.
    let composition = StepId::new();
    insert(&mut document, 8, "n", composition);
    document.apply(vec![edit(8..9, "")], composition, None);
    document.undo();
    assert_eq!(text(&document), "");
}

/// Mistake: edits made from an old snapshot go to the wrong places, for example a reload deletes what the
/// person typed while the file was read.
#[test]
fn apply_at_refuses_an_old_version() {
    let mut document = Document::new("abc");
    let snapshot = document.snapshot();
    let edits = snapshot.edits_to("abX");
    insert(&mut document, 0, "日", StepId::new());
    assert!(
        document
            .apply_at(snapshot.version(), edits.clone(), StepId::new(), None)
            .is_none()
    );
    assert_eq!(text(&document), "日abc");
    let snapshot = document.snapshot();
    let edits = snapshot.edits_to("日abX");
    assert!(
        document
            .apply_at(snapshot.version(), edits, StepId::new(), None)
            .is_some()
    );
    assert_eq!(text(&document), "日abX");
}

/// Mistakes: the saved state follows the text at the end of a save, not the saved snapshot; undo back to the
/// saved text still shows a change; save clears redo.
#[test]
fn is_modified_follows_the_saved_snapshot() {
    let mut document = Document::new("a");
    assert!(!document.is_modified());
    insert(&mut document, 1, "b", StepId::new());
    let saving = document.snapshot();
    // The save finishes after one more edit.
    insert(&mut document, 2, "c", StepId::new());
    document.mark_saved(&saving);
    assert!(document.is_modified());
    document.undo();
    assert!(!document.is_modified());
    document.undo();
    assert!(document.is_modified());
    document.redo();
    assert!(!document.is_modified());
    document.mark_saved(&document.snapshot());
    assert!(document.redo().is_some());
    assert!(document.is_modified());
}

/// Mistakes: trimming drops the newest steps instead of the oldest, keeps fewer than 100 steps, or gives patches
/// for a version that it no longer has.
#[test]
fn history_drops_the_oldest_entries() {
    let mut document = Document::new("");
    let mut anchors = Anchors::new(document.version(), vec![(0..0, ())]);
    let full: String = (0..1_100u32)
        .map(|i| char::from(b'a' + (i % 26) as u8))
        .collect();
    for i in 0..full.len() {
        insert(&mut document, i, &full[i..i + 1], StepId::new());
    }
    assert!(!anchors.advance(&document));
    let mut undone = 0;
    while document.undo().is_some() {
        undone += 1;
        assert_eq!(text(&document), full[..full.len() - undone]);
    }
    assert!(undone >= 100, "{undone}");
}

/// Mistakes: a caret stops inside a cluster where the cluster crosses two pieces of the rope; the walk loses the
/// context that flags need; a caret goes over `\n` after `\r` in one step.
#[test]
fn carets_step_over_whole_clusters() {
    let mut text = String::new();
    let mut seed = 1u32;
    while text.len() < 30_000 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        // Long runs of flags need the most context.
        if (seed >> 16).is_multiple_of(8) {
            text.push_str(&PIECES[10].repeat(40));
        } else {
            text.push_str(PIECES[(seed >> 8) as usize % PIECES.len()]);
        }
    }
    let snapshot = Document::new(&text).snapshot();
    let stops = caret_stops(&text);
    assert!(
        piece_ends(&snapshot)
            .iter()
            .any(|end| stops.binary_search(end).is_err()),
        "no cluster crosses two pieces"
    );
    for pair in stops.windows(2) {
        assert_eq!(snapshot.next_caret(pair[0]), pair[1]);
        assert_eq!(snapshot.previous_caret(pair[1]), pair[0]);
    }
}

/// Mistakes: a word move stops inside a cluster, between two spaces, or goes over a line end; `run_at` takes the
/// wrong run at a line end.
#[test]
fn words() {
    let text = "foo_bar.baz(qux)  при_вет 1x\te\u{301}t👨‍👩‍👧!\nnext \r\n  end";
    let snapshot = Document::new(text).snapshot();
    let at = |part: &str| text.find(part).unwrap();
    let ends = [
        at("."),
        at("baz"),
        at("("),
        at("qux"),
        at(")"),
        at(")") + 1,
        at(" 1x"),
        at("\te"),
        at("👨"),
        at("\nnext"),
        at("next"),
        at(" \r\n"),
        at("\n  end"),
        at("  end"),
        text.len(),
    ];
    let mut offset = 0;
    for end in ends {
        offset = snapshot.next_word(offset);
        assert_eq!(offset, end);
    }
    let starts = [
        at("end"),
        at("  end"),
        at("\n  end"),
        at("next"),
        at("\nnext"),
        at("👨"),
        at("e\u{301}"),
        at("1x"),
        at("при"),
        at(")"),
        at("qux"),
        at("("),
        at("baz"),
        at("."),
        0,
    ];
    for start in starts {
        offset = snapshot.previous_word(offset);
        assert_eq!(offset, start);
    }
    assert_eq!(snapshot.run_at(at("oo_")), 0..at("."));
    assert_eq!(snapshot.run_at(at("  при") + 1), at("  при")..at("при"));
    assert_eq!(snapshot.run_at(at("\nnext")), at("👨")..at("\nnext"));
    assert_eq!(snapshot.run_at(at("\n  end")), at(" \r\n")..at("\n  end"));
    assert_eq!(Document::new("a\n\nb").snapshot().run_at(2), 2..2);
}

/// Mistakes: a reload replaces whole lines or the whole text, so carets and anchors in unchanged text jump to the
/// change; the edits overlap.
#[test]
fn edits_to_leaves_equal_text_alone() {
    let old = "fn a() {}\nlet x = 1;\nlet y = 2;\n";
    let new = "fn a() {}\nlet x = 10;\nlet y = 2;\nend\n";
    let x = old.find("1;").unwrap() + 1;
    let edits = Document::new(old).snapshot().edits_to(new);
    assert_eq!(
        edits,
        [edit(x..x, "0"), edit(old.len()..old.len(), "end\n")]
    );
    // Equal lines next to the change once made an insertion inside the deletion before it.
    let (old, new) = ("\n\n\n\r\n", "\n\r\n\r\n\r\n");
    let edits = Document::new(old).snapshot().edits_to(new);
    assert_eq!(apply_model(old, &edits), new);
}

/// Mistakes: the sides of `move_through` are swapped, so text that another view types at a caret or at an edge
/// of a selection goes into it; a replaced selection stays selected; carets that meet stay two; a caret keeps
/// its remembered column after it was moved to another place, or loses it when it only moved with its text;
/// joined carets lose the remembered column of the primary caret.
#[test]
fn selections_follow_an_edit_of_another_view() {
    let mut document = Document::new("0123456789");
    let selection = |tail, caret, goal| Selection { tail, caret, goal };
    let mut view = Selections::new(
        vec![
            selection(2, 2, Some(1)),
            selection(4, 6, Some(2)),
            selection(9, 7, Some(3)),
        ],
        0,
    );
    let patch = document.apply(
        vec![edit(2..2, "x"), edit(4..4, "y"), edit(6..6, "z")],
        StepId::new(),
        None,
    );
    view.move_through(&patch);
    assert_eq!(text(&document), "01x23y45z6789");
    assert_eq!(
        view.all(),
        [
            selection(2, 2, Some(1)),
            selection(6, 8, Some(2)),
            selection(12, 10, Some(3))
        ]
    );
    let patch = document.apply(vec![edit(6..8, "AB"), edit(9..11, "")], StepId::new(), None);
    view.move_through(&patch);
    assert_eq!(text(&document), "01x23yABz89");
    assert_eq!(
        view.all(),
        [selection(2, 2, Some(1)), caret(6), selection(10, 9, None)]
    );
    let patch = document.apply(vec![edit(2..6, "")], StepId::new(), None);
    view.move_through(&patch);
    assert_eq!(
        view.all(),
        [selection(2, 2, Some(1)), selection(6, 5, None)]
    );
    assert_eq!(view.primary(), &selection(2, 2, Some(1)));
    // Joined carets keep the goal of the primary caret, else of the first one.
    let carets = vec![selection(5, 5, Some(9)), selection(5, 5, Some(8)), caret(1)];
    let view = Selections::new(carets.clone(), 1);
    assert_eq!(view.all(), [caret(1), selection(5, 5, Some(8))]);
    let view = Selections::new(carets, 2);
    assert_eq!(view.all(), [caret(1), selection(5, 5, Some(9))]);
}

/// Texts for searches: words, a Russian letter in two cases, an emoji, a single `\r` and line breaks.
const SEARCH_PIECES: [&str; 10] = ["a", "aa", "b", "_", " ", "я", "Я", "😀", "\r", "\n"];
/// Regex patterns: overlaps, empty matches, line starts and ends, words, case folding. Then texts for Words
/// without Regex and with Match Case off: with and without a word character at each end, and with overlaps.
const QUERIES: [(&str, bool); 12] = [
    ("aa", true),
    ("a*", true),
    ("^", true),
    ("$", true),
    (r"\w+", true),
    ("a|", true),
    ("(?i)я", true),
    (r"\s*$", true),
    ("я", false),
    ("aa", false),
    ("a a", false),
    ("😀_", false),
];

fn query(text: &str, regex: bool, match_case: bool, words: bool) -> Query {
    Query {
        text: text.to_owned(),
        regex,
        match_case,
        words,
    }
}

/// The texts of the matches in `scope`.
fn found<'a>(query: &Query, text: &'a str, scope: Range<usize>) -> Vec<&'a str> {
    let matches = Search::new(query)
        .unwrap()
        .find_all(text, scope, usize::MAX, &AtomicBool::new(false))
        .unwrap();
    assert!(!matches.more);
    matches
        .ranges
        .into_iter()
        .map(|range| &text[range])
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Mistakes: the matches differ from those of the regex library, for example an empty match directly after
    /// a match, a lost empty match at the end, or a search that does not move on; Words without Regex differs
    /// from word boundaries in the pattern; a scope drops a match that crosses its start or its end instead of
    /// cutting it, or cuts the text around it; Next or Previous disagree with the list, also from an offset
    /// inside a match; a limit loses matches or the flag.
    #[test]
    fn matches_agree_with_the_regex_library(
        pieces in prop::collection::vec(0..SEARCH_PIECES.len(), 0..30),
        choice in 0..QUERIES.len(),
        start in any::<usize>(),
        end in any::<usize>(),
        offset in any::<usize>(),
        limit in 0..5usize,
    ) {
        let text: String = pieces.iter().map(|&i| SEARCH_PIECES[i]).collect();
        let (pattern, regex) = QUERIES[choice];
        let search = Search::new(&query(pattern, regex, regex, !regex)).unwrap();
        let model = if regex {
            pattern.to_owned()
        } else {
            let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            let side = |c, half| if word(c) { half } else { "" };
            format!(
                "(?i){}{}{}",
                side(pattern.chars().next(), r"\b{start-half}"),
                regex_syntax::escape(pattern),
                side(pattern.chars().next_back(), r"\b{end-half}"),
            )
        };
        let model = meta::Regex::builder()
            .syntax(syntax::Config::new().multi_line(true))
            .build(&model)
            .unwrap();
        let find = |scope: Range<usize>| -> Vec<Range<usize>> {
            let next_line = |m: &Range<usize>| {
                m.is_empty() && m.start == scope.end && scope.start < scope.end && text[..scope.end].ends_with('\n')
            };
            model.find_iter(Input::new(&text).span(scope.clone())).map(|m| m.range()).filter(|m| !next_line(m)).collect()
        };
        let stop = AtomicBool::new(false);
        let all = 0..text.len();
        let expected = find(all.clone());
        let b = boundaries(&text);
        let (start, end, offset) = (b[start % b.len()], b[end % b.len()], b[offset % b.len()]);
        let scope = start.min(end)..start.max(end);
        assert_eq!(search.find_all(&text, scope.clone(), usize::MAX, &stop).unwrap().ranges, find(scope));
        let limited = search.find_all(&text, all.clone(), limit, &stop).unwrap();
        assert_eq!(limited.ranges, expected[..limit.min(expected.len())]);
        assert_eq!(limited.more, expected.len() > limit);
        let next = expected
            .iter()
            .find(|m| m.start > offset || (m.start == offset && !m.is_empty()));
        assert_eq!(search.find_next(&text, all.clone(), offset, &stop).as_ref(), next);
        let previous = expected.iter().rev().find(|m| m.start < offset);
        assert_eq!(search.find_previous(&text, all, offset, &stop).as_ref(), previous);
    }
}

/// Mistakes: the search cuts the text at the scope, so that `^` matches at its start, `$` at its end, and a cut
/// word counts as a whole word. Spaces at the end of the last selected line stay, because their match runs into
/// the next line and crosses the end of the scope. `^` in selected lines also finds the start of the line after
/// them.
#[test]
fn a_scope_keeps_the_text_around_it() {
    assert_eq!(
        found(&query(r"\s+$", true, true, false), "a  \n    \nb", 0..4),
        ["  "]
    );
    assert_eq!(
        found(&query(r"\w+", true, true, false), "foo bar", 1..6),
        ["oo", "ba"]
    );
    let text = "ab cd\nef";
    assert_eq!(
        found(&query(r"^\w+", true, true, false), text, 3..8),
        ["ef"]
    );
    assert!(found(&query(r"\w+$", true, true, false), text, 0..4).is_empty());
    assert_eq!(
        found(&query(r"\w+$", true, true, false), text, 0..5),
        ["cd"]
    );
    assert_eq!(
        found(&query("^", true, true, false), "a\nb\nc", 0..4),
        ["", ""]
    );
    assert!(found(&query("c", false, true, true), text, 3..4).is_empty());
    assert_eq!(found(&query("c", false, true, false), text, 3..4), ["c"]);
}

/// Mistakes: Match Case off does not fold Russian letters, or folds `ß` into `SS`; Words checks a side where the
/// text has no word character, or misses a whole word inside a part, or behind a shorter match; `.` or `$` take a
/// single `\r` for a line break; a wrong pattern, also one too large for the library, panics, or becomes correct
/// with Words; a comment of `(?x)` hides the word check.
#[test]
fn search_options() {
    let all = |query: &Query, text: &'static str| found(query, text, 0..text.len());
    assert_eq!(
        all(&query("строка", false, false, false), "Строка строка").len(),
        2
    );
    assert_eq!(
        all(&query("строка", false, true, false), "Строка строка").len(),
        1
    );
    assert_eq!(all(&query("ß", false, false, false), "SS ß"), ["ß"]);
    assert_eq!(
        all(&query(".len", false, true, true), "v.len() x.lens"),
        [".len"]
    );
    let text = "counter count recount";
    assert_eq!(all(&query("count", false, true, true), text), ["count"]);
    assert_eq!(all(&query("a a", false, true, true), "ba a a"), ["a a"]);
    assert_eq!(
        all(&query("ab|abc", true, true, true), "abc ab"),
        ["abc", "ab"]
    );
    assert_eq!(
        all(&query("(?x) foo # the word", true, true, true), "foo food"),
        ["foo"]
    );
    assert_eq!(all(&query("x.y", true, true, false), "x\ry").len(), 1);
    assert!(all(&query("x$", true, true, false), "x\ry").is_empty());
    assert_eq!(all(&query(r"a\nb", true, true, false), "a\nb").len(), 1);
    for (pattern, words) in [
        ("(", false),
        ("(?=a)", false),
        (r"(a)\1", false),
        (r"\w{1000}", false),
        ("a)|(b", true),
    ] {
        assert!(
            Search::new(&query(pattern, true, true, words)).is_err(),
            "{pattern}"
        );
    }
}

/// Mistakes: a digit after a group number joins it although the longer group does not exist; `${1}` is a name;
/// `$$`, `\$`, `\n` or `\t` stay as typed; a group that took no part leaves text; a wrong replacement gives text,
/// not an error; the groups of a cut match come from the whole match; without Regex, `$1` is not literal.
#[test]
fn replacement_rules() {
    let text = "key: value";
    let search = Search::new(&query(r"(\w+): (?P<v>\w+)(x)?", true, true, false)).unwrap();
    let replace = |replacement: &str| {
        search
            .replacement(replacement)
            .map(|r| r.text(text, 0..text.len()))
    };
    assert_eq!(
        replace(r"$2=$1$$\$\n\t\q$3${v}$10${1}0[$0]").unwrap(),
        "value=key$$\n\tqvaluekey0key0[key: value]"
    );
    for wrong in ["$", "$x", "$4", "${4}", "${w}", "${v"] {
        assert!(replace(wrong).is_err(), "{wrong}");
    }
    // The groups of a match that the end of the scope cuts stay inside the cut.
    let cut = Search::new(&query(r"(\w+)", true, true, false)).unwrap();
    assert_eq!(
        cut.replacement("[$1]").unwrap().text("foo bar", 0..2),
        "[fo]"
    );
    let literal = Search::new(&query("key", false, true, false)).unwrap();
    assert_eq!(
        literal.replacement(r"$1\n").unwrap().text(text, 0..3),
        r"$1\n"
    );
}

/// Section 2.4 of `docs/specs/actions.md` and section 4 of `docs/specs/completion.md`. The mistakes: a greedy search
/// of word starts, which does not find "abc" in "Ab Bc"; a search without a bound, which takes exponential time on
/// many equal words; case folding for ASCII only; marks that are not byte ranges at character borders.
#[test]
fn a_typed_text_matches_names_by_the_rules() {
    use Way::*;
    let many_words = format!("{}b", "a_".repeat(40));
    let many_letters = format!("{}c", "a".repeat(20));
    // The marks are pairs of byte offsets: start and end.
    type Case<'a> = (&'a str, &'a str, Option<Way>, &'a [(usize, usize)]);
    let cases: [Case; 19] = [
        ("Save", "Save", Some(Exact), &[(0, 4)]),
        ("save", "Save", Some(Prefix), &[(0, 4)]),
        ("sa", "Save All", Some(Prefix), &[(0, 2)]),
        (
            "dup",
            "Duplicate Line or Selection",
            Some(Prefix),
            &[(0, 3)],
        ),
        (
            "line",
            "Duplicate Line or Selection",
            Some(WordStart),
            &[(10, 14)],
        ),
        ("savall", "Save All", Some(WordStarts), &[(0, 3), (5, 8)]),
        (
            "clc",
            "Comment with Line Comment",
            Some(WordStarts),
            &[(0, 1), (13, 14), (18, 19)],
        ),
        ("abc", "Ab Bc", Some(WordStarts), &[(0, 1), (3, 5)]),
        ("plic", "Duplicate Line or Selection", Some(Part), &[(2, 6)]),
        ("dpl", "Duplicate Line or Selection", None, &[]),
        (
            "gsf",
            "get_some_field",
            Some(WordStarts),
            &[(0, 1), (4, 5), (9, 10)],
        ),
        (
            "g_s_f",
            "get_some_field",
            Some(WordStarts),
            &[(0, 1), (4, 5), (9, 10)],
        ),
        (
            "gSF",
            "getSomeField",
            Some(WordStarts),
            &[(0, 1), (3, 4), (7, 8)],
        ),
        ("ield", "get_some_field", Some(Part), &[(10, 14)]),
        ("gtsmf", "get_some_field", None, &[]),
        ("aaaaaaaaaaac", "a_a_a_a_a_a_a_a_a_a_a_a_b", None, &[]),
        (&many_letters, &many_words, None, &[]),
        ("пр", "Мой_Проект", Some(WordStart), &[(7, 11)]),
        ("ÖL", "öl", Some(Prefix), &[(0, 3)]),
    ];
    for (text, name, way, marks) in cases {
        let matcher = Matcher::new(text);
        assert_eq!(matcher.way(name), way, "{text} in {name}");
        let marks: Vec<_> = marks.iter().map(|&(start, end)| start..end).collect();
        assert_eq!(matcher.marks(name), marks, "{text} in {name}");
    }
}
