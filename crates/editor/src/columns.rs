//! Columns on the screen, counted in cells: a narrow grapheme cluster is one cell, a wide one two, and a tab
//! reaches the next tab stop. The rules are in `docs/specs/editor.md`, "Remembered column" and "Edges".
//!
//! A line of at most [`LONG_LINE`] bytes is counted directly. A longer line has an index of pieces of about
//! [`PIECE`] bytes, so that the cost of a column does not depend on the length of the line.

use std::{cell::RefCell, ops::Range};

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use verstack_text::{Hunk, Patch, Side, Snapshot, Version};

pub(crate) const TAB_WIDTH: u32 = 4;
/// A line with more bytes is drawn on a grid of cells, in parts.
pub(crate) const LONG_LINE: usize = 4096;
const PIECE: usize = 4096;
/// A change of a long line with more new bytes drops its index.
const SPLICE_LIMIT: usize = 16 * PIECE;
const PHASES: usize = TAB_WIDTH as usize;

/// The cells of one grapheme cluster that starts at `column`.
pub(crate) fn cluster_width(cluster: &str, column: u32) -> u32 {
    match cluster.as_bytes().first() {
        Some(b'\t') => TAB_WIDTH - column % TAB_WIDTH,
        Some(&byte) if is_control(byte) => 1,
        _ => (cluster.width() as u32).clamp(1, 2),
    }
}

/// The start of the cluster that contains `offset`, or `offset` if a cluster starts there.
pub(crate) fn cluster_start(snapshot: &Snapshot, offset: usize) -> usize {
    if offset >= snapshot.len() {
        return offset;
    }
    snapshot.previous_caret(snapshot.next_caret(offset))
}

/// A character that is drawn as a box with its code: U+0000 to U+001F except tab and line feed, and U+007F.
pub(crate) fn is_control(byte: u8) -> bool {
    (byte < 0x20 && byte != b'\t' && byte != b'\n') || byte == 0x7f
}

/// The cells of `text` from column 0.
pub(crate) fn width(text: &str) -> u32 {
    advance(text, 0)
}

/// The cluster boundary of a line of `text` nearest to `column`. After the end of the line, its end.
pub(crate) fn offset_in(text: &str, column: u32) -> usize {
    find(text, 0, column).map_or(text.len(), |(offset, _)| offset)
}

/// The column after `text` if it starts at `column`.
fn advance(text: &str, column: u32) -> u32 {
    text.graphemes(true).fold(column, |column, cluster| {
        column + cluster_width(cluster, column)
    })
}

/// Finds the cluster boundary in `text` nearest to `goal`. `text` starts at `column`. Returns the offset in `text`
/// and the column there, or `None` if `goal` is after the end of `text`.
fn find(text: &str, mut column: u32, goal: u32) -> Option<(usize, u32)> {
    for (offset, cluster) in text.grapheme_indices(true) {
        let width = cluster_width(cluster, column);
        if goal < column + width {
            return Some(if 2 * (goal.saturating_sub(column)) <= width {
                (offset, column)
            } else {
                (offset + cluster.len(), column + width)
            });
        }
        column += width;
    }
    None
}

/// Counts columns of a snapshot. One for each buffer: views share it. It keeps the index of long lines and moves
/// it through each change.
#[derive(Default)]
pub(crate) struct Columns(RefCell<Index>);

#[derive(Default)]
struct Index {
    version: Option<Version>,
    /// Sorted by `start`.
    lines: Vec<LongLine>,
}

struct LongLine {
    /// The offset of the line start.
    start: usize,
    /// They cover the line. Each ends at a cluster boundary.
    pieces: Vec<Piece>,
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    len: usize,
    /// The cells of the piece if it starts at a column with this remainder of a division by `TAB_WIDTH`.
    cells: [u32; PHASES],
}

impl Piece {
    fn cells(&self, column: u32) -> u32 {
        self.cells[(column % TAB_WIDTH) as usize]
    }
}

impl Columns {
    /// The column of `offset`, which is at a cluster boundary.
    pub fn column(&self, snapshot: &Snapshot, offset: usize) -> u32 {
        let line = snapshot.line_range(snapshot.point(offset).line);
        if line.len() <= LONG_LINE {
            return advance(&snapshot.text(line.start..offset), 0);
        }
        self.with_pieces(snapshot, line.start, |pieces| {
            let (mut start, mut column) = (line.start, 0);
            for piece in pieces {
                if offset < start + piece.len {
                    break;
                }
                start += piece.len;
                column += piece.cells(column);
            }
            advance(&snapshot.text(start..offset), column)
        })
    }

    /// The cluster boundary of `line` nearest to `column`. After the end of the line, the line end.
    pub fn offset(&self, snapshot: &Snapshot, line: usize, column: u32) -> usize {
        let line = snapshot.line_range(line);
        if line.len() <= LONG_LINE {
            let text = snapshot.text(line.clone());
            return find(&text, 0, column).map_or(line.end, |(offset, _)| line.start + offset);
        }
        self.with_pieces(snapshot, line.start, |pieces| {
            let (mut start, mut at) = (line.start, 0);
            for piece in pieces {
                let cells = piece.cells(at);
                if column < at + cells {
                    let text = snapshot.text(start..start + piece.len);
                    if let Some((offset, _)) = find(&text, at, column) {
                        return start + offset;
                    }
                }
                start += piece.len;
                at += cells;
            }
            line.end
        })
    }

    /// The cells of a whole line.
    pub fn line_width(&self, snapshot: &Snapshot, line: usize) -> u32 {
        self.column(snapshot, snapshot.line_range(line).end)
    }

    /// The range of `line` from the cluster at or before `columns.start` to the cluster boundary at or after
    /// `columns.end`, and the column at its start.
    pub fn part(
        &self,
        snapshot: &Snapshot,
        line: usize,
        columns: Range<u32>,
    ) -> (Range<usize>, u32) {
        let end = snapshot.line_range(line).end;
        let (start, start_column) = self.floor(snapshot, line, columns.start);
        let last = self.floor(snapshot, line, columns.end).0;
        let last = if last < end {
            snapshot.next_caret(last).min(end)
        } else {
            last
        };
        (start..last, start_column)
    }

    /// The last cluster boundary at or before `column`, and its column.
    fn floor(&self, snapshot: &Snapshot, line: usize, column: u32) -> (usize, u32) {
        let offset = self.offset(snapshot, line, column);
        let at = self.column(snapshot, offset);
        if at > column && offset > snapshot.line_range(line).start {
            let previous = snapshot.previous_caret(offset);
            (previous, self.column(snapshot, previous))
        } else {
            (offset, at)
        }
    }

    /// Moves the index through a change. `snapshot` is the text after `patch`. Without it, the long lines that the
    /// change touches are counted again when a frame needs them. So are the lines that get more than
    /// [`SPLICE_LIMIT`] bytes or a line break: the cost of a change must not grow with the size of a paste.
    pub fn update(&self, patch: &Patch, snapshot: Option<&Snapshot>) {
        let mut index = self.0.borrow_mut();
        if index.version != Some(patch.before) {
            index.lines.clear();
            index.version = Some(patch.after);
            return;
        }
        index.version = Some(patch.after);
        index.lines.retain_mut(|line| {
            let end = line.start + line.pieces.iter().map(|piece| piece.len).sum::<usize>();
            let first = patch
                .hunks
                .partition_point(|hunk| hunk.old.end < line.start);
            let touching =
                &patch.hunks[first..patch.hunks.partition_point(|hunk| hunk.old.start <= end)];
            match (touching, snapshot) {
                ([], _) => {
                    line.start = patch.move_offset(line.start, Side::Before);
                    true
                }
                ([hunk], Some(snapshot))
                    if hunk.old.start >= line.start
                        && hunk.old.end <= end
                        && hunk.new.len() <= SPLICE_LIMIT
                        && snapshot.point(hunk.new.start).line
                            == snapshot.point(hunk.new.end).line =>
                {
                    line.splice(hunk, snapshot);
                    snapshot.line_range(snapshot.point(line.start).line).len() > LONG_LINE
                }
                _ => false,
            }
        });
    }

    fn with_pieces<R>(
        &self,
        snapshot: &Snapshot,
        start: usize,
        f: impl FnOnce(&[Piece]) -> R,
    ) -> R {
        let mut index = self.0.borrow_mut();
        if index.version != Some(snapshot.version()) {
            index.lines.clear();
            index.version = Some(snapshot.version());
        }
        let i = index.lines.partition_point(|line| line.start < start);
        if index.lines.get(i).is_none_or(|line| line.start != start) {
            let range = snapshot.line_range(snapshot.point(start).line);
            index.lines.insert(
                i,
                LongLine {
                    start,
                    pieces: pieces(&snapshot.text(range)),
                },
            );
        }
        f(&index.lines[i].pieces)
    }
}

impl LongLine {
    /// Counts again the pieces that `hunk` touches, from the piece before it, because a cluster can join across a
    /// piece boundary. After the hunk it counts on until a piece ends at a cluster boundary of the new text: one
    /// regional indicator changes the pairs of all the flags after it.
    fn splice(&mut self, hunk: &Hunk, snapshot: &Snapshot) {
        let old_start = self.start;
        self.start = hunk.new.start - (hunk.old.start - old_start);
        let (from, to) = (hunk.old.start - old_start, hunk.old.end - old_start);
        let mut starts = Vec::with_capacity(self.pieces.len() + 1);
        let mut position = 0;
        for piece in &self.pieces {
            starts.push(position);
            position += piece.len;
        }
        starts.push(position);
        let first = starts[..self.pieces.len()]
            .partition_point(|&start| start < from)
            .saturating_sub(1);
        let mut last = starts
            .partition_point(|&start| start <= to)
            .min(self.pieces.len());
        // Where an old piece boundary after the hunk is in the new text.
        let end = |last: usize| hunk.new.end + starts[last] - to;
        let mut more = 1;
        while last < self.pieces.len() && cluster_start(snapshot, end(last)) != end(last) {
            last = (last + more).min(self.pieces.len());
            more *= 2;
        }
        let text = snapshot.text(self.start + starts[first]..end(last));
        self.pieces.splice(first..last, pieces(&text));
    }
}

/// Splits `text` into pieces at cluster boundaries. `text` starts at a boundary and has no line break.
fn pieces(text: &str) -> Vec<Piece> {
    let bytes = text.as_bytes();
    let mut pieces = Vec::with_capacity(text.len() / PIECE + 1);
    let mut start = 0;
    while start < text.len() {
        let end = (start + PIECE).min(text.len());
        // Between two ASCII bytes there is always a cluster boundary, because a line has no CR LF pair. Most long
        // lines are ASCII, and this path does not need to find clusters.
        if bytes[start..end].is_ascii() && bytes.get(end).is_none_or(u8::is_ascii) {
            pieces.push(ascii_piece(&bytes[start..end]));
            start = end;
            continue;
        }
        let mut piece = Piece {
            len: 0,
            cells: [0; PHASES],
        };
        for cluster in text[start..].graphemes(true) {
            if cluster.starts_with('\t') {
                for (phase, cells) in piece.cells.iter_mut().enumerate() {
                    *cells += cluster_width(cluster, phase as u32 + *cells);
                }
            } else {
                let width = cluster_width(cluster, 0);
                piece.cells.iter_mut().for_each(|cells| *cells += width);
            }
            piece.len += cluster.len();
            if piece.len >= PIECE {
                break;
            }
        }
        start += piece.len;
        pieces.push(piece);
    }
    if pieces.is_empty() {
        pieces.push(Piece {
            len: 0,
            cells: [0; PHASES],
        });
    }
    pieces
}

/// A piece of ASCII text: each byte is one cell, except a tab.
fn ascii_piece(bytes: &[u8]) -> Piece {
    let mut cells = [bytes.len() as u32; PHASES];
    if bytes.contains(&b'\t') {
        for (phase, cells) in cells.iter_mut().enumerate() {
            let phase = phase as u32;
            let end = bytes.iter().fold(phase, |column, &byte| {
                column
                    + if byte == b'\t' {
                        TAB_WIDTH - column % TAB_WIDTH
                    } else {
                        1
                    }
            });
            *cells = end - phase;
        }
    }
    Piece {
        len: bytes.len(),
        cells,
    }
}
