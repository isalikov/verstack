//! Edits from one text to another that leave equal lines alone.

use std::{
    iter,
    time::{Duration, Instant},
};

use similar::{
    DiffOp,
    algorithms::{Capture, myers},
};

use crate::Edit;

/// After this time the diff stops looking for the smallest edits. The edits stay correct, only larger.
const TIME: Duration = Duration::from_secs(1);

pub(crate) fn edits(old: &str, new: &str) -> Vec<Edit> {
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = new.split_inclusive('\n').collect();
    let old_starts = starts(&old_lines);
    let new_starts = starts(&new_lines);
    // Not `similar::capture_diff_slices`: its compaction can give an insertion inside a deletion before it.
    let mut capture = Capture::new();
    let Ok(()) = myers::diff_deadline(
        &mut capture,
        &old_lines[..],
        0..old_lines.len(),
        &new_lines[..],
        0..new_lines.len(),
        Instant::now().checked_add(TIME),
    );
    // The lines between two runs of equal lines changed.
    let equal = capture.into_ops().into_iter().filter_map(|op| match op {
        DiffOp::Equal {
            old_index,
            new_index,
            len,
        } => Some((old_index, new_index, len)),
        _ => None,
    });
    let mut edits = Vec::new();
    let (mut old_line, mut new_line) = (0, 0);
    for (old_index, new_index, len) in
        equal.chain(iter::once((old_lines.len(), new_lines.len(), 0)))
    {
        if old_line < old_index || new_line < new_index {
            let start = old_starts[old_line];
            let old_text = &old[start..old_starts[old_index]];
            let new_text = &new[new_starts[new_line]..new_starts[new_index]];
            // A caret before or after the change in a changed line keeps its place.
            let prefix = common_prefix(old_text, new_text);
            let suffix = common_suffix(&old_text[prefix..], &new_text[prefix..]);
            edits.push(Edit {
                range: start + prefix..start + old_text.len() - suffix,
                text: new_text[prefix..new_text.len() - suffix].to_owned(),
            });
        }
        (old_line, new_line) = (old_index + len, new_index + len);
    }
    edits
}

/// The offset of each line, and the length of the text at the end.
fn starts(lines: &[&str]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(lines.len() + 1);
    let mut offset = 0;
    starts.push(0);
    for line in lines {
        offset += line.len();
        starts.push(offset);
    }
    starts
}

/// The length of the equal start, in whole characters. Equal bytes before it make it a character boundary in
/// both texts.
fn common_prefix(a: &str, b: &str) -> usize {
    let mut n = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    while !a.is_char_boundary(n) {
        n -= 1;
    }
    n
}

/// The length of the equal end, in whole characters.
fn common_suffix(a: &str, b: &str) -> usize {
    let mut n = a
        .bytes()
        .rev()
        .zip(b.bytes().rev())
        .take_while(|(x, y)| x == y)
        .count();
    while !a.is_char_boundary(a.len() - n) {
        n -= 1;
    }
    n
}
