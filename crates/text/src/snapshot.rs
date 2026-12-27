use std::{borrow::Cow, ops::Range};

use ropey::{LineType::LF, Rope};

use crate::{Edit, Version, clusters::Clusters, diff};

/// A document at one version. A clone is cheap.
#[derive(Clone)]
pub struct Snapshot {
    pub(crate) rope: Rope,
    pub(crate) version: Version,
}

// Other threads read snapshots: a parser, a language server client, a save.
const _: () = {
    const fn send_and_sync<T: Send + Sync>() {}
    send_and_sync::<Snapshot>();
};

/// A place as a line and an offset in this line, both from 0. The offset is in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub line: usize,
    pub column: usize,
}

impl Snapshot {
    pub fn version(&self) -> Version {
        self.version
    }

    /// The length in bytes.
    #[expect(clippy::len_without_is_empty, reason = "nobody asks")]
    pub fn len(&self) -> usize {
        self.rope.len()
    }

    /// The number of `\n` plus one. An empty text has one line.
    pub fn line_count(&self) -> usize {
        self.rope.len_lines(LF)
    }

    /// The range of a line without its line break.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let count = self.line_count();
        assert!(
            line < count,
            "line {line} is not in a text of {count} lines"
        );
        let start = self.rope.line_to_byte_idx(line, LF);
        let end = if line + 1 < count {
            self.rope.line_to_byte_idx(line + 1, LF) - 1
        } else {
            self.len()
        };
        start..end
    }

    pub fn point(&self, offset: usize) -> Point {
        self.check(offset);
        let line = self.rope.byte_to_line_idx(offset, LF);
        Point {
            line,
            column: offset - self.rope.line_to_byte_idx(line, LF),
        }
    }

    /// Borrows if the text is in one piece.
    pub fn text(&self, range: Range<usize>) -> Cow<'_, str> {
        self.rope.slice(range).into()
    }

    /// The text of a range in pieces, without a copy.
    pub fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        self.rope.slice(range).chunks()
    }

    /// The piece of text that starts at `offset`. It is empty only at the end. This is what a parser reads.
    pub fn chunk_at(&self, offset: usize) -> &str {
        self.check(offset);
        let (chunk, start) = self.rope.chunk(offset);
        &chunk[offset - start..]
    }

    /// The nearest correct offset at or before `offset`: not after the end, and not inside a character.
    pub fn clip(&self, offset: usize) -> usize {
        self.rope.floor_char_boundary(offset.min(self.len()))
    }

    /// The offset in UTF-16 units. Only for programs and systems that count this way.
    pub fn utf16_offset(&self, offset: usize) -> usize {
        self.check(offset);
        self.rope.byte_to_utf16_idx(offset)
    }

    /// The reverse of [`Snapshot::utf16_offset`]. Clips a wrong offset.
    pub fn offset_of_utf16(&self, utf16_offset: usize) -> usize {
        self.rope
            .utf16_to_byte_idx(utf16_offset.min(self.rope.len_utf16()))
    }

    /// The next place for a caret: after one grapheme cluster, for example a whole emoji.
    /// A line break is always a cluster of its own, also after a `\r`.
    pub fn next_caret(&self, offset: usize) -> usize {
        self.check(offset);
        match self.rope.get_char(offset) {
            Ok('\r' | '\n') => offset + 1,
            Ok(_) => Clusters::new(&self.rope, offset)
                .forward()
                .unwrap_or(offset),
            Err(_) => offset,
        }
    }

    pub fn previous_caret(&self, offset: usize) -> usize {
        self.check(offset);
        if offset == 0 {
            return 0;
        }
        let (chunk, start) = self.rope.chunk(offset - 1);
        match chunk[..offset - start].chars().next_back() {
            Some('\r' | '\n') => offset - 1,
            _ => Clusters::new(&self.rope, offset).backward().unwrap_or(0),
        }
    }

    /// Where Next Word goes. The rules are in `docs/specs/editor.md`, "Words".
    pub fn next_word(&self, offset: usize) -> usize {
        self.check(offset);
        let end = self.line_range(self.rope.byte_to_line_idx(offset, LF)).end;
        if offset == end {
            return (offset + 1).min(self.len());
        }
        let mut clusters = Clusters::new(&self.rope, offset);
        let mut position = offset;
        let mut run = None;
        while position < end {
            let kind = clusters.char_at(position).map_or(Kind::Break, Kind::of);
            match run {
                None if kind == Kind::Space => {}
                None => run = Some(kind),
                Some(run) if run != kind => break,
                Some(_) => {}
            }
            // A `\r\n` cluster goes past the line end.
            position = clusters.forward().map_or(end, |next| next.min(end));
        }
        position
    }

    pub fn previous_word(&self, offset: usize) -> usize {
        self.check(offset);
        let start = self
            .rope
            .line_to_byte_idx(self.rope.byte_to_line_idx(offset, LF), LF);
        if offset == start {
            return offset.saturating_sub(1);
        }
        let mut clusters = Clusters::new(&self.rope, offset);
        let mut position = offset;
        let mut run = None;
        while position > start {
            // A line start is always a cluster boundary, so the walk stops there.
            let previous = clusters.backward().unwrap_or(0);
            let kind = clusters.char_at(previous).map_or(Kind::Break, Kind::of);
            match run {
                None if kind == Kind::Space => {}
                None => run = Some(kind),
                Some(run) if run != kind => break,
                Some(_) => {}
            }
            position = previous;
        }
        position
    }

    /// The run of characters of one kind that has the character after `offset`: a word, other visible characters,
    /// or whitespace. At the end of a line, the run before it. Never goes over a line break.
    pub fn run_at(&self, offset: usize) -> Range<usize> {
        self.check(offset);
        let line = self.line_range(self.rope.byte_to_line_idx(offset, LF));
        let at = if offset < line.end {
            offset
        } else if offset > line.start {
            self.previous_caret(offset)
        } else {
            return offset..offset;
        };
        let mut clusters = Clusters::new(&self.rope, at);
        let kind = clusters.char_at(at).map_or(Kind::Break, Kind::of);
        let mut end = at;
        while end < line.end && clusters.char_at(end).map(Kind::of) == Some(kind) {
            end = clusters
                .forward()
                .map_or(line.end, |next| next.min(line.end));
        }
        let mut clusters = Clusters::new(&self.rope, at);
        let mut start = at;
        while start > line.start {
            let previous = clusters.backward().unwrap_or(0);
            if clusters.char_at(previous).map(Kind::of) != Some(kind) {
                break;
            }
            start = previous;
        }
        start..end
    }

    /// Edits that make `text` from this snapshot and leave equal lines alone, so that carets stay in place.
    /// Can take long for a large text: call it from a background thread. Apply the edits with
    /// [`Document::apply_at`](crate::Document::apply_at) and the version of this snapshot, because the document
    /// can change in the meantime.
    pub fn edits_to(&self, text: &str) -> Vec<Edit> {
        diff::edits(&self.text(0..self.len()), text)
    }

    fn check(&self, offset: usize) {
        let len = self.len();
        assert!(
            offset <= len,
            "offset {offset} is after the end of a text of {len} bytes"
        );
        assert!(
            self.rope.is_char_boundary(offset),
            "offset {offset} is inside a character"
        );
    }
}

/// The kind of a grapheme cluster for word moves, from its first character.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Other,
    Space,
    Break,
}

impl Kind {
    fn of(c: char) -> Self {
        if c == '\n' {
            Kind::Break
        } else if c.is_whitespace() {
            Kind::Space
        } else if c.is_alphanumeric() || c == '_' {
            Kind::Word
        } else {
            Kind::Other
        }
    }
}
