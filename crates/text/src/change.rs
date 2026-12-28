//! The text that one undo step removed and added, and how two steps join into one.

use std::{iter, mem, ops::Range};

use ropey::{Rope, iter::Chunks};

use crate::reader::Reader;

/// At `start`, the text `deleted` gives way to `inserted`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Replace {
    pub start: usize,
    pub deleted: String,
    pub inserted: String,
}

/// Replacements in positions of the text before the change. They are sorted, unchanged text separates each
/// two, and none has `deleted == inserted`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Change {
    replaces: Vec<Replace>,
}

impl Change {
    /// `replaces` must be sorted, with unchanged text between each two.
    pub fn new(mut replaces: Vec<Replace>) -> Self {
        replaces.retain(|r| r.deleted != r.inserted);
        Self { replaces }
    }

    /// The memory that the change holds, about.
    pub fn bytes(&self) -> usize {
        self.replaces
            .iter()
            .map(|r| r.deleted.len() + r.inserted.len() + mem::size_of::<Replace>())
            .sum()
    }

    /// The edits that make the text after the change: (start, length of the old text, new text).
    /// The positions are in the text before all of them.
    pub fn forward(&self) -> impl Iterator<Item = (usize, usize, &str)> + Clone {
        self.replaces
            .iter()
            .map(|r| (r.start, r.deleted.len(), r.inserted.as_str()))
    }

    /// The edits that give back the text before the change, in positions of the text after it.
    pub fn backward(&self) -> impl Iterator<Item = (usize, usize, &str)> + Clone {
        self.after_ranges()
            .zip(&self.replaces)
            .map(|(range, r)| (range.start, range.len(), r.deleted.as_str()))
    }

    /// Where the new text of each replacement is in the text after the change.
    fn after_ranges(&self) -> impl Iterator<Item = Range<usize>> + Clone {
        let (mut added, mut removed) = (0, 0);
        self.replaces.iter().map(move |r| {
            let start = r.start + added - removed;
            added += r.inserted.len();
            removed += r.deleted.len();
            start..start + r.inserted.len()
        })
    }

    /// The change that this change and then `next` make together. `next` has positions of the text after `self`.
    pub fn then(&self, next: &Change) -> Change {
        let (mut a, mut b) = (ops(self), ops(next));
        let (mut x, mut y) = (a.next(), b.next());
        let mut out = Builder::default();
        loop {
            match (x, y) {
                (Some(Op::Delete(text)), _) => {
                    out.delete(text);
                    x = a.next();
                }
                (_, Some(Op::Insert(text))) => {
                    out.insert(text);
                    y = b.next();
                }
                (Some(Op::Retain(ALL)), Some(Op::Retain(ALL))) => break,
                (Some(p), Some(q)) => {
                    let n = p.len().min(q.len());
                    let (p, p_rest) = p.split(n);
                    let (q, q_rest) = q.split(n);
                    match (p, q) {
                        (Op::Retain(_), Op::Retain(_)) => out.retain(n),
                        (Op::Retain(_), Op::Delete(text)) => out.delete(text),
                        (Op::Insert(text), Op::Retain(_)) => out.insert(text),
                        // `next` removes text that `self` added.
                        (Op::Insert(_), Op::Delete(_)) => {}
                        _ => unreachable!("deletes of `self` and inserts of `next` go first"),
                    }
                    x = p_rest.or_else(|| a.next());
                    y = q_rest.or_else(|| b.next());
                }
                _ => unreachable!("each list ends with an endless retain"),
            }
        }
        Change::new(out.replaces)
    }

    /// Whether the text before the change was the same as `after`, the text after it.
    pub fn is_identity(&self, after: &Rope) -> bool {
        let deleted: usize = self.replaces.iter().map(|r| r.deleted.len()).sum();
        let inserted: usize = self.replaces.iter().map(|r| r.inserted.len()).sum();
        if deleted != inserted {
            return false;
        }
        // If each replacement keeps its length, all positions stay. `new` left out the ones that change nothing.
        if self
            .replaces
            .iter()
            .all(|r| r.deleted.len() == r.inserted.len())
        {
            return self.replaces.is_empty();
        }
        // Only the part from the first to the last replacement can differ. Before the change, it is the deleted
        // texts with the unchanged text of `after` between them.
        let ranges: Vec<Range<usize>> = self.after_ranges().collect();
        let mut expected = Expected {
            chunks: after
                .slice(ranges[0].start..ranges[ranges.len() - 1].end)
                .chunks(),
            rest: &[],
        };
        let mut gaps = Reader::new(after);
        for (i, r) in self.replaces.iter().enumerate() {
            let mut same = expected.take(r.deleted.as_bytes());
            if let Some(next) = ranges.get(i + 1) {
                gaps.read(ranges[i].end..next.start, |piece| {
                    same = same && expected.take(piece.as_bytes());
                });
            }
            if !same {
                return false;
            }
        }
        true
    }
}

/// The text of a rope slice, compared piece by piece.
struct Expected<'a> {
    chunks: Chunks<'a>,
    rest: &'a [u8],
}

impl Expected<'_> {
    /// Whether the text goes on with `piece`. Moves past it.
    fn take(&mut self, mut piece: &[u8]) -> bool {
        while !piece.is_empty() {
            if self.rest.is_empty() {
                match self.chunks.next() {
                    Some(chunk) => self.rest = chunk.as_bytes(),
                    None => return false,
                }
            }
            let n = piece.len().min(self.rest.len());
            if piece[..n] != self.rest[..n] {
                return false;
            }
            (piece, self.rest) = (&piece[n..], &self.rest[n..]);
        }
        true
    }
}

/// A retain of the rest of the text.
const ALL: usize = usize::MAX;

/// A change as a walk over the text before it.
#[derive(Clone, Copy)]
enum Op<'a> {
    Retain(usize),
    Delete(&'a str),
    Insert(&'a str),
}

impl<'a> Op<'a> {
    fn len(self) -> usize {
        match self {
            Op::Retain(n) => n,
            Op::Delete(text) | Op::Insert(text) => text.len(),
        }
    }

    /// The first `n` bytes and the rest. `n` is a position where the other change has an edge, so it is between
    /// two characters.
    fn split(self, n: usize) -> (Self, Option<Self>) {
        match self {
            Op::Retain(ALL) => (Op::Retain(n), Some(Op::Retain(ALL))),
            Op::Retain(m) => (Op::Retain(n), (m > n).then(|| Op::Retain(m - n))),
            Op::Delete(text) => (
                Op::Delete(&text[..n]),
                (text.len() > n).then(|| Op::Delete(&text[n..])),
            ),
            Op::Insert(text) => (
                Op::Insert(&text[..n]),
                (text.len() > n).then(|| Op::Insert(&text[n..])),
            ),
        }
    }
}

fn ops(change: &Change) -> impl Iterator<Item = Op<'_>> {
    let mut position = 0;
    change
        .replaces
        .iter()
        .flat_map(move |r| {
            let gap = r.start - position;
            position = r.start + r.deleted.len();
            [
                Op::Retain(gap),
                Op::Delete(&r.deleted),
                Op::Insert(&r.inserted),
            ]
        })
        .filter(|op| op.len() > 0)
        .chain(iter::once(Op::Retain(ALL)))
}

/// Collects replacements in positions of the text before the change.
#[derive(Default)]
struct Builder {
    replaces: Vec<Replace>,
    position: usize,
}

impl Builder {
    fn retain(&mut self, n: usize) {
        self.position += n;
    }

    fn delete(&mut self, text: &str) {
        self.current().deleted.push_str(text);
        self.position += text.len();
    }

    fn insert(&mut self, text: &str) {
        self.current().inserted.push_str(text);
    }

    /// The replacement that ends at the current position. Deletes and inserts at one position join in it.
    fn current(&mut self) -> &mut Replace {
        let position = self.position;
        if !matches!(self.replaces.last(), Some(r) if r.start + r.deleted.len() == position) {
            self.replaces.push(Replace {
                start: position,
                deleted: String::new(),
                inserted: String::new(),
            });
        }
        self.replaces.last_mut().expect("pushed above")
    }
}
