//! Grapheme clusters in a rope, read piece by piece. A cluster can cross two pieces.

use ropey::Rope;
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

/// Walks from one offset to the next or previous cluster boundaries. UAX #29 keeps `\r\n` in one cluster;
/// the callers handle line breaks.
pub(crate) struct Clusters<'a> {
    rope: &'a Rope,
    cursor: GraphemeCursor,
    chunk: &'a str,
    /// Where `chunk` starts.
    start: usize,
}

impl<'a> Clusters<'a> {
    pub fn new(rope: &'a Rope, offset: usize) -> Self {
        let (chunk, start) = rope.chunk(offset);
        Self {
            rope,
            cursor: GraphemeCursor::new(offset, rope.len(), true),
            chunk,
            start,
        }
    }

    /// The next boundary, or `None` at the end of the text.
    pub fn forward(&mut self) -> Option<usize> {
        loop {
            match self.cursor.next_boundary(self.chunk, self.start) {
                Ok(boundary) => return boundary,
                Err(GraphemeIncomplete::NextChunk) => {
                    self.start += self.chunk.len();
                    self.chunk = self.rope.chunk(self.start).0;
                }
                Err(GraphemeIncomplete::PreContext(end)) => self.give_context(end),
                Err(error) => unreachable!("{error:?}"),
            }
        }
    }

    /// The previous boundary, or `None` at the start of the text.
    pub fn backward(&mut self) -> Option<usize> {
        loop {
            match self.cursor.prev_boundary(self.chunk, self.start) {
                Ok(boundary) => return boundary,
                Err(GraphemeIncomplete::PrevChunk) => {
                    (self.chunk, self.start) = self.rope.chunk(self.start - 1)
                }
                Err(GraphemeIncomplete::PreContext(end)) => self.give_context(end),
                Err(error) => unreachable!("{error:?}"),
            }
        }
    }

    /// The character that starts at `offset`. Fast near the last boundary.
    pub fn char_at(&self, offset: usize) -> Option<char> {
        match offset.checked_sub(self.start) {
            Some(local) if local < self.chunk.len() => self.chunk[local..].chars().next(),
            _ => self.rope.get_char(offset).ok(),
        }
    }

    fn give_context(&mut self, end: usize) {
        let (chunk, start) = self.rope.chunk(end - 1);
        self.cursor.provide_context(&chunk[..end - start], start);
    }
}
