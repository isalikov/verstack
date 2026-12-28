//! Reads a rope forward in pieces, so that many sorted edits cost one walk and not one search each.

use std::ops::Range;

use ropey::{Rope, RopeBuilder, iter::Chunks};

/// A step forward of up to this many bytes reads the pieces between. A longer step searches from the root.
const NEAR: usize = 4 << 10;
/// The rebuilt text goes to the rope in parts of about this size.
const PART: usize = 64 << 10;

/// Reads the pieces of a rope. A read near the last one costs O(1), another one O(log n).
pub(crate) struct Reader<'a> {
    rope: &'a Rope,
    chunks: Chunks<'a>,
    /// The current piece and its offset.
    chunk: &'a str,
    start: usize,
}

impl<'a> Reader<'a> {
    pub fn new(rope: &'a Rope) -> Self {
        let mut chunks = rope.chunks();
        let chunk = chunks.next().unwrap_or("");
        Self {
            rope,
            chunks,
            chunk,
            start: 0,
        }
    }

    /// `offset` must not be after the end.
    pub fn is_char_boundary(&mut self, offset: usize) -> bool {
        self.seek(offset);
        self.chunk.is_char_boundary(offset - self.start)
    }

    /// Gives the text of `range` to `f` in pieces. Both ends must be between two characters.
    pub fn read(&mut self, range: Range<usize>, mut f: impl FnMut(&'a str)) {
        let mut at = range.start;
        while at < range.end {
            self.seek(at);
            let end = (range.end - self.start).min(self.chunk.len());
            f(&self.chunk[at - self.start..end]);
            at = self.start + end;
        }
    }

    /// Goes to the piece that has the byte at `offset`, or to the last piece if `offset` is the end.
    fn seek(&mut self, offset: usize) {
        if offset < self.start || offset >= self.start + self.chunk.len() + NEAR {
            let (chunks, start) = self.rope.chunks_at(offset);
            self.chunks = chunks;
            self.start = start;
            self.chunk = self.chunks.next().unwrap_or("");
        }
        while offset >= self.start + self.chunk.len() {
            let Some(next) = self.chunks.next() else {
                break;
            };
            self.start += self.chunk.len();
            self.chunk = next;
        }
    }
}

/// The rope after the edits, built in one pass. Each edit is (start, length of the old text, new text), sorted,
/// with positions in `rope`.
pub(crate) fn rebuild<'a>(
    rope: &Rope,
    edits: impl Iterator<Item = (usize, usize, &'a str)>,
) -> Rope {
    let mut builder = RopeBuilder::new();
    let mut part = String::with_capacity(PART * 2);
    let mut add = |text: &str| {
        part.push_str(text);
        if part.len() >= PART {
            builder.append(&part);
            part.clear();
        }
    };
    let mut reader = Reader::new(rope);
    let mut position = 0;
    for (start, len, text) in edits {
        reader.read(position..start, &mut add);
        add(text);
        position = start + len;
    }
    reader.read(position..rope.len(), &mut add);
    builder.append(&part);
    builder.finish()
}
