//! The problems that language services find in a file: sections 1, 2, 4 and 8 of `docs/specs/diagnostics.md`.

use std::{ops::Range, sync::Arc};

use verstack_language::{Diagnostic, Severity};
use verstack_text::{Patch, Side, Snapshot, Version};

/// The height of a mark on the error stripe, in pixels.
pub(crate) const MARK_HEIGHT: f32 = 3.;

/// The problems of one service in one file, in the current text.
pub(crate) struct Problems {
    pub service: Arc<str>,
    items: Arc<[Diagnostic]>,
    /// The problems that still have text, sorted by start: the range in the current text and the index in `items`.
    moved: Vec<(Range<usize>, usize)>,
    /// The largest end in `moved[..=i]`. With it a search finds the problems that reach into a range from before it.
    reach: Vec<usize>,
    /// The counted problems of each kind, by [`Severity`] as index.
    counts: [usize; 3],
}

impl Problems {
    /// `patches` make the current text from the text of `items`.
    pub fn new<'a>(
        service: Arc<str>,
        items: Arc<[Diagnostic]>,
        patches: impl IntoIterator<Item = &'a Patch>,
    ) -> Self {
        let mut moved: Vec<_> = items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.range.clone(), i))
            .collect();
        moved.sort_by_key(|(range, _)| range.start);
        let mut problems = Self {
            service,
            items,
            moved,
            reach: Vec::new(),
            counts: [0; 3],
        };
        problems.move_through(patches);
        problems
    }

    /// Text inserted at the edges of a problem stays outside it, as for a selection. A problem whose whole text is
    /// deleted goes away.
    pub fn move_through<'a>(&mut self, patches: impl IntoIterator<Item = &'a Patch>) {
        for patch in patches {
            self.moved.retain_mut(|(range, _)| {
                let empty = range.start == range.end;
                let start = patch.move_offset(range.start, Side::After);
                let end = patch.move_offset(range.end, Side::Before).max(start);
                *range = start..end;
                empty || start < end
            });
        }
        let mut reach = 0;
        self.reach = self
            .moved
            .iter()
            .map(|(range, _)| {
                reach = reach.max(range.end);
                reach
            })
            .collect();
        self.counts = [0; 3];
        for (_, i) in &self.moved {
            let item = &self.items[*i];
            if counted(item) {
                self.counts[item.severity as usize] += 1;
            }
        }
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.counts[severity as usize]
    }

    /// The problems that touch `range`, in order of start. A problem of zero width at an edge touches it.
    pub fn touching(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, &Diagnostic)> + '_ {
        let first = self.reach.partition_point(|&end| end < range.start);
        self.moved[first..]
            .iter()
            .take_while(move |(found, _)| found.start <= range.end)
            .filter(move |(found, _)| found.end >= range.start)
            .map(|(found, i)| (found.clone(), &self.items[*i]))
    }

    fn all(&self) -> impl Iterator<Item = (Range<usize>, &Diagnostic)> + '_ {
        self.touching(0..usize::MAX)
    }
}

/// Counted, listed and visited by F2: all problems but inactive code, which is only grey.
pub(crate) fn counted(item: &Diagnostic) -> bool {
    !(item.severity == Severity::WeakWarning && item.unused)
}

/// Where Next (`forward`) or Previous Highlighted Error goes from `caret`: the start of the next problem of the
/// highest kind in the file, and after the last one the first one again. Problems that start at one place are one
/// stop.
pub(crate) fn next_stop(sets: &[Problems], caret: usize, forward: bool) -> Option<usize> {
    let counted = || {
        sets.iter()
            .flat_map(Problems::all)
            .filter(|(_, item)| counted(item))
    };
    let highest = counted().map(|(_, item)| item.severity).max()?;
    let mut starts: Vec<usize> = counted()
        .filter(|(_, item)| item.severity == highest)
        .map(|(range, _)| range.start)
        .collect();
    starts.sort_unstable();
    if forward {
        starts
            .iter()
            .find(|&&start| start > caret)
            .or(starts.first())
    } else {
        starts
            .iter()
            .rev()
            .find(|&&start| start < caret)
            .or(starts.last())
    }
    .copied()
}

/// What the marks of a view depend on: the version of the text, the number of the set of problems in the buffer, and
/// the heights of the stripe and of a line, as bits.
pub(crate) type StripeKey = (Version, u64, u32, u32);

/// A mark on the error stripe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StripeMark {
    /// From the top of the stripe, in pixels.
    pub top: f32,
    pub severity: Severity,
    /// The start of its first problem.
    pub offset: usize,
    /// The start of its last problem.
    pub last: usize,
}

/// The marks of the counted problems on a stripe of `height` pixels, where a line takes `line_scale` pixels. One mark
/// for each line; lines on one pixel row share a mark, and the highest kind gives its colour.
pub(crate) fn stripe(
    sets: &[Problems],
    snapshot: &Snapshot,
    height: f32,
    line_scale: f32,
) -> Vec<StripeMark> {
    let mut starts: Vec<(usize, Severity)> = sets
        .iter()
        .flat_map(Problems::all)
        .filter(|(_, item)| counted(item))
        .map(|(range, item)| (range.start, item.severity))
        .collect();
    starts.sort_unstable_by_key(|&(start, _)| start);
    let mut marks: Vec<StripeMark> = Vec::new();
    let mut rows = Rows::new(snapshot, height, line_scale);
    for (offset, severity) in starts {
        let top = rows.top(offset);
        match marks.last_mut() {
            Some(mark) if mark.top == top => {
                mark.severity = mark.severity.max(severity);
                mark.last = offset;
            }
            _ => marks.push(StripeMark {
                top,
                severity,
                offset,
                last: offset,
            }),
        }
    }
    marks
}

/// The pixel rows of offsets in the order of the text, on a stripe of `height` pixels where a line takes `line_scale`
/// pixels. The usage marks of `docs/specs/navigation.md` use them too.
pub(crate) struct Rows<'a> {
    snapshot: &'a Snapshot,
    height: f32,
    line_scale: f32,
    line: usize,
    /// The end of `line`. Many offsets can be on one line: the line is found again only after it.
    end: Option<usize>,
}

impl<'a> Rows<'a> {
    pub fn new(snapshot: &'a Snapshot, height: f32, line_scale: f32) -> Self {
        Self {
            snapshot,
            height,
            line_scale,
            line: 0,
            end: None,
        }
    }

    /// The top of the mark of `offset`, which is not before the last offset.
    pub fn top(&mut self, offset: usize) -> f32 {
        if self.end.is_none_or(|end| offset > end) {
            self.line = self.snapshot.point(offset).line;
            self.end = Some(self.snapshot.line_range(self.line).end);
        }
        (self.line as f32 * self.line_scale)
            .min(self.height - MARK_HEIGHT)
            .max(0.)
            .floor()
    }
}
