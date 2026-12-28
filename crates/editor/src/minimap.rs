//! The minimap at the right edge of a view: `docs/specs/minimap.md`. A job in the background makes the runs of the
//! lines around each view, and the buffer keeps them for all its views. A frame only turns runs into blocks.

use std::{cmp::Reverse, collections::HashMap, ops::Range, sync::Arc};

use gpui_kit::{App, EntityId, Global, Task};
use unicode_segmentation::UnicodeSegmentation;
use verstack_syntax::{Highlight, Syntax};
use verstack_text::{Patch, Snapshot, Version};

use crate::{
    buffer::moved,
    columns::{LONG_LINE, cluster_width, is_control},
    scroll::Scroll,
};

/// The columns of each line that the minimap draws. A column is 1 pt wide.
pub(crate) const COLUMNS: u32 = 100;
/// The height of a line, in points.
pub(crate) const LINE: f32 = 2.;
/// The space at each side of the blocks.
pub(crate) const PAD: f32 = 4.;
pub(crate) const WIDTH: f32 = COLUMNS as f32 + 2. * PAD;
/// A narrower view has no minimap: five times the minimap.
pub(crate) const MIN_VIEW: f32 = 5. * WIDTH;
/// The most lines in the runs of one view, so that the memory does not grow with the length of the file.
const PART: usize = 1500;

/// Show Minimap: off for all views. `app` owns the state, the editor reads it in each frame.
#[derive(Default)]
struct Hidden(bool);

impl Global for Hidden {}

pub fn minimap_shown(cx: &App) -> bool {
    !cx.try_global::<Hidden>().is_some_and(|hidden| hidden.0)
}

/// Turns the minimap of all views on or off. The caller refreshes the windows.
pub fn show_minimap(shown: bool, cx: &mut App) {
    cx.set_global(Hidden(!shown));
}

/// The version of the text and of the syntax that runs come from.
pub(crate) type Key = (Version, Option<Version>);

/// Non-space characters next to each other with one kind of highlight, in columns from 0 to [`COLUMNS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub start: u8,
    pub end: u8,
    pub kind: Option<Highlight>,
}

/// The runs of some lines of one version of the text.
pub(crate) struct Runs {
    key: Key,
    lines: Range<usize>,
    /// The end of the runs of each line in `runs`.
    ends: Vec<u32>,
    runs: Vec<Run>,
}

impl Runs {
    /// The runs of `line`, if these runs have it.
    pub fn line(&self, line: usize) -> Option<&[Run]> {
        let i = line
            .checked_sub(self.lines.start)
            .filter(|_| line < self.lines.end)?;
        let start = i.checked_sub(1).map_or(0, |i| self.ends[i] as usize);
        Some(&self.runs[start..self.ends[i] as usize])
    }

    fn covers(&self, lines: &Range<usize>, key: Key) -> bool {
        self.key == key && self.lines.start <= lines.start && lines.end <= self.lines.end
    }
}

/// The columns of the start of a line, for the marks of one frame. The walk stops at column `COLUMNS - 1`, so its
/// cost does not depend on the length of the line or on the count of marks.
pub(crate) struct LineCells {
    /// The offset and the column of each cluster before column `COLUMNS - 1`.
    clusters: Vec<(usize, u32)>,
    /// The column after them.
    end: u32,
    /// The offset where the walk stopped, if the line goes on after it. A mark from there takes the last 2 columns.
    edge: Option<usize>,
    /// The end of the spaces and tabs at the start of the line, at most `edge`.
    indent: usize,
}

impl LineCells {
    pub fn new(snapshot: &Snapshot, line: usize) -> Self {
        let range = snapshot.line_range(line);
        // 4 bytes for each column are enough for most text. A line that needs more is walked again, up to
        // [`LONG_LINE`] bytes, as the runs are.
        for limit in [4 * COLUMNS as usize, LONG_LINE] {
            let end = snapshot.clip(range.end.min(range.start + limit));
            let text = snapshot.text(range.start..end);
            // In ASCII each byte is a cluster, and the walk needs no segmentation.
            let mut cells = if text.is_ascii() {
                Self::walk(range.start, (0..text.len()).map(|i| (i, &text[i..=i])))
            } else {
                Self::walk(range.start, text.grapheme_indices(true))
            };
            if cells.edge.is_none() && end < range.end {
                if limit < LONG_LINE {
                    continue;
                }
                cells.edge = Some(end);
            }
            if cells.indent == usize::MAX {
                cells.indent = cells.edge.unwrap_or(end);
            }
            return cells;
        }
        unreachable!("the last limit always returns")
    }

    fn walk<'a>(start: usize, clusters: impl Iterator<Item = (usize, &'a str)>) -> Self {
        let mut cells = Self {
            clusters: Vec::new(),
            end: 0,
            edge: None,
            indent: usize::MAX,
        };
        for (offset, cluster) in clusters {
            if cells.end >= COLUMNS - 1 {
                cells.edge = Some(start + offset);
                break;
            }
            if cells.indent == usize::MAX && cluster != " " && cluster != "\t" {
                cells.indent = start + offset;
            }
            cells.clusters.push((start + offset, cells.end));
            cells.end += cluster_width(cluster, cells.end);
        }
        cells
    }

    /// The column of the first cluster at or after `offset`.
    fn column(&self, offset: usize) -> u32 {
        let i = self.clusters.partition_point(|&(start, _)| start < offset);
        self.clusters.get(i).map_or(self.end, |&(_, column)| column)
    }

    /// The cells of `range`, a part of the line, at most [`COLUMNS`]. An empty range takes 2 columns, and a range that
    /// starts at the edge takes the last 2.
    pub fn cells(&self, range: Range<usize>) -> Range<u32> {
        let from = match self.edge {
            Some(edge) if range.start >= edge => COLUMNS,
            _ => self.column(range.start),
        };
        if from >= COLUMNS - 1 {
            return COLUMNS - 2..COLUMNS;
        }
        if range.is_empty() {
            return from..from + 2;
        }
        let to = match self.edge {
            Some(edge) if range.end > edge => COLUMNS,
            _ => self.column(range.end).min(COLUMNS),
        };
        from..to
    }

    pub fn edge(&self) -> Option<usize> {
        self.edge
    }

    pub fn indent(&self) -> usize {
        self.indent
    }
}

/// The marks of the rows of the minimap, in the order of paint. Marks of one kind that touch or cover each other on
/// a line are one mark, so that their colours do not add up.
pub(crate) struct Marks<'a, K> {
    snapshot: &'a Snapshot,
    rows: Range<usize>,
    cells: Vec<Option<LineCells>>,
    /// The line, the cells and the kind of each mark.
    pub marks: Vec<(usize, Range<u32>, K)>,
}

impl<'a, K: Copy + PartialEq> Marks<'a, K> {
    pub fn new(snapshot: &'a Snapshot, rows: Range<usize>) -> Self {
        Self {
            snapshot,
            cells: (0..rows.len()).map(|_| None).collect(),
            rows,
            marks: Vec::new(),
        }
    }

    /// The cells of a row, walked once in a frame.
    pub fn cells(&mut self, line: usize) -> &LineCells {
        let snapshot = self.snapshot;
        self.cells[line - self.rows.start].get_or_insert_with(|| LineCells::new(snapshot, line))
    }

    /// Adds a mark, or joins it to the mark before it.
    pub fn push(&mut self, line: usize, cells: Range<u32>, kind: K) {
        match self.marks.last_mut() {
            Some((last_line, last, last_kind))
                if *last_line == line && *last_kind == kind && cells.start <= last.end =>
            {
                last.end = last.end.max(cells.end)
            }
            _ => self.marks.push((line, cells, kind)),
        }
    }

    /// The marks of ranges that do not overlap, as Find matches, usages and selections are. For each row, `touching`
    /// gives the ranges sorted by start, from the first one that can touch the row ([`from_line`]). A row looks at
    /// the ranges before its edge only, and the first range after the edge stands for all others. A range without a
    /// kind has no mark.
    pub fn sorted<I>(&mut self, touching: impl Fn(&Range<usize>) -> I)
    where
        I: IntoIterator<Item = (Range<usize>, Option<K>)>,
    {
        for line in self.rows.clone() {
            let line_range = self.snapshot.line_range(line);
            let mut edge = None;
            for (found, kind) in touching(&line_range) {
                if found.start > line_range.end {
                    break;
                }
                // A range that ends where the line starts is on the line before, except an empty one.
                let a = found.start.max(line_range.start);
                let b = found.end.min(line_range.end);
                let Some(kind) = kind.filter(|_| a < b || found.is_empty()) else {
                    continue;
                };
                let edge = *edge.get_or_insert_with(|| self.cells(line).edge());
                let cells = self.cells(line).cells(a..b);
                self.push(line, cells, kind);
                if edge.is_some_and(|edge| a >= edge) {
                    break;
                }
            }
        }
    }
}

/// The part of a sorted list of ranges that do not overlap, from the first range that can touch `line`.
pub(crate) fn from_line<'b, T>(
    list: &'b [T],
    range: impl Fn(&T) -> Range<usize>,
    line: &Range<usize>,
) -> &'b [T] {
    &list[list.partition_point(|item| range(item).end < line.start)..]
}

/// The lines that a job adds above and below the lines of a view.
fn more(lines: &Range<usize>) -> usize {
    lines.len().min((PART - lines.len()) / 2)
}

/// Makes the runs of `lines`. Without a syntax, no run has a kind. Only the first [`LONG_LINE`] bytes of a line
/// count, so the cost does not depend on the length of a line.
fn make(
    snapshot: &Snapshot,
    syntax: Option<(&Syntax, &[Arc<Patch>])>,
    key: Key,
    lines: Range<usize>,
) -> Runs {
    let parts: Vec<Range<usize>> = lines
        .clone()
        .map(|line| {
            let range = snapshot.line_range(line);
            if range.len() > LONG_LINE {
                range.start..snapshot.clip(range.start + LONG_LINE)
            } else {
                range
            }
        })
        .collect();
    // Short lines next to each other ask for highlights together.
    let mut asks: Vec<Range<usize>> = Vec::new();
    for part in &parts {
        match asks.last_mut() {
            Some(last) if last.end + 1 == part.start => last.end = part.end,
            _ => asks.push(part.clone()),
        }
    }
    // Only the outer tree: the inner trees of Markdown would parse whole paragraphs, and their cache would lose the
    // trees of the screen.
    let highlights: Vec<(Range<usize>, Highlight)> = match syntax {
        Some((syntax, patches)) => asks
            .into_iter()
            .flat_map(|range| moved(|old| syntax.outer_highlights(old), patches, snapshot, range))
            .collect(),
        None => Vec::new(),
    };
    let mut runs = Vec::new();
    let mut ends = Vec::with_capacity(parts.len());
    let mut next = 0;
    for part in parts {
        let text = snapshot.text(part.clone());
        let mut column = 0;
        let mut open: Option<Run> = None;
        for (offset, cluster) in text.grapheme_indices(true) {
            if column >= COLUMNS {
                break;
            }
            let width = cluster_width(cluster, column);
            let blank =
                !is_control(cluster.as_bytes()[0]) && cluster.chars().all(char::is_whitespace);
            if blank {
                runs.extend(open.take());
            } else {
                let at = part.start + offset;
                while highlights
                    .get(next)
                    .is_some_and(|(range, _)| range.end <= at)
                {
                    next += 1;
                }
                let kind = (highlights.get(next))
                    .filter(|(range, _)| range.start <= at)
                    .map(|&(_, kind)| kind);
                let end = (column + width).min(COLUMNS) as u8;
                match &mut open {
                    Some(run) if run.kind == kind => run.end = end,
                    _ => runs.extend(open.replace(Run {
                        start: column as u8,
                        end,
                        kind,
                    })),
                }
            }
            column += width;
        }
        runs.extend(open);
        ends.push(runs.len() as u32);
    }
    Runs {
        key,
        lines,
        ends,
        runs,
    }
}

/// What a job needs from the buffer.
pub(crate) struct Source {
    pub snapshot: Snapshot,
    pub syntax: Option<Syntax>,
    /// The changes since the version of the syntax.
    pub patches: Option<Vec<Arc<Patch>>>,
}

impl Source {
    pub fn key(&self) -> Key {
        (
            self.snapshot.version(),
            self.syntax.as_ref().map(Syntax::version),
        )
    }

    /// Makes the runs; other threads can call it.
    pub fn runs(self, lines: Range<usize>) -> Runs {
        let key = self.key();
        let syntax = self.syntax.as_ref().zip(self.patches.as_deref());
        make(&self.snapshot, syntax, key, lines)
    }
}

/// The runs of one document for the minimaps of its views. One job runs at a time. A view that asks while it runs
/// waits; its newer question replaces its older one.
#[derive(Default)]
pub(crate) struct Store {
    /// The newest runs that each view asked for.
    parts: HashMap<EntityId, Arc<Runs>>,
    /// The lines that each view waits for.
    wanted: HashMap<EntityId, Range<usize>>,
    job: Option<Task<()>>,
    /// The view of the running job, until it closes.
    running: Option<EntityId>,
}

impl Store {
    /// A view shows `lines` of the text at `key`. Returns whether a job must start.
    pub fn want(
        &mut self,
        view: EntityId,
        lines: Range<usize>,
        key: Key,
        line_count: usize,
    ) -> bool {
        let lines = lines.start.min(line_count)..lines.end.min(lines.start + PART).min(line_count);
        if self.covered(&lines, key, line_count) {
            self.wanted.remove(&view);
            return false;
        }
        self.wanted.insert(view, lines);
        self.job.is_none()
    }

    /// Whether runs cover `lines` and half of the part that a job adds above and below them. A view that comes near
    /// the edge of its runs thus asks for the next runs before it passes the edge, and a slow drag shows blocks in
    /// each frame.
    fn covered(&self, lines: &Range<usize>, key: Key, line_count: usize) -> bool {
        let half = more(lines) / 2;
        let near = lines.start.saturating_sub(half)..(lines.end + half).min(line_count);
        self.parts.values().any(|runs| runs.covers(&near, key))
    }

    /// The lines of the next job, with a part above and below the lines of the view, if no job runs and a view waits
    /// for runs that nothing covers.
    pub fn next(&mut self, key: Key, line_count: usize) -> Option<Range<usize>> {
        if self.job.is_some() {
            return None;
        }
        let wanted = std::mem::take(&mut self.wanted);
        self.wanted = (wanted.into_iter())
            .map(|(view, lines)| (view, lines.start.min(line_count)..lines.end.min(line_count)))
            .filter(|(_, lines)| !self.covered(lines, key, line_count))
            .collect();
        let view = *self.wanted.keys().next()?;
        let lines = self.wanted.remove(&view)?;
        let more = more(&lines);
        self.running = Some(view);
        Some(lines.start.saturating_sub(more)..(lines.end + more).min(line_count))
    }

    pub fn start(&mut self, job: Task<()>) {
        self.job = Some(job);
    }

    /// The runs of the running job. If its view closed, they go.
    pub fn done(&mut self, runs: Runs) {
        if let Some(view) = self.running.take() {
            self.parts.insert(view, Arc::new(runs));
        }
        self.job = None;
    }

    /// The runs of all views, the newest text first.
    pub fn newest(&self) -> Vec<Arc<Runs>> {
        let mut all: Vec<_> = self.parts.values().cloned().collect();
        all.sort_by_key(|runs| Reverse(runs.key));
        all
    }

    pub fn drop_view(&mut self, view: EntityId) {
        self.parts.remove(&view);
        self.wanted.remove(&view);
        if self.running == Some(view) {
            self.running = None;
        }
    }
}

/// The map between the scroll of the text, the minimap and its box: section 5 of the specification. The content of
/// the minimap has [`LINE`] points for each line and the space below the last line that the scrollbar counts. If it
/// is higher than the minimap, it moves up by the fraction of the text scroll. All sizes are in points.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Map {
    /// The pixels of lines that the view can scroll, as for the scrollbar.
    max: f64,
    /// The height of the view, and of the minimap.
    view: f64,
    line_height: f64,
    /// Device pixels in a point.
    scale: f64,
}

impl Map {
    pub fn new(lines: usize, line_height: f32, view: f32, scale: f32) -> Self {
        Self {
            max: Scroll::max_y_of(lines, line_height, view),
            view: view as f64,
            line_height: line_height as f64,
            scale: scale as f64,
        }
    }

    /// Points of the minimap for a point of the text.
    fn ratio(&self) -> f64 {
        LINE as f64 / self.line_height
    }

    /// The view in the scale of the minimap.
    pub fn box_height(&self) -> f64 {
        self.view * self.ratio()
    }

    /// How much higher than the minimap its content is.
    fn room(&self) -> f64 {
        ((self.max + self.view) * self.ratio() - self.view).max(0.)
    }

    fn exact_shift(&self, y: f64) -> f64 {
        if self.max == 0. {
            0.
        } else {
            y / self.max * self.room()
        }
    }

    /// How far the content moves up at the text scroll `y`: whole device pixels, so that lines do not strobe.
    pub fn shift(&self, y: f64) -> f64 {
        (self.exact_shift(y) * self.scale).round() / self.scale
    }

    /// The top of the box at the scroll `y`, from the top of the minimap. The mouse uses it: no rounding.
    pub fn box_top(&self, y: f64) -> f64 {
        y * self.ratio() - self.exact_shift(y)
    }

    /// The top of the box on the screen, on the device pixels of the lines.
    pub fn painted_box_top(&self, y: f64) -> f64 {
        ((y * self.ratio() - self.shift(y)) * self.scale).round() / self.scale
    }

    /// The scroll that puts the top of the box at `top`: the reverse of [`Self::box_top`].
    pub fn y_for_box_top(&self, top: f64) -> f64 {
        let speed = self.ratio()
            - if self.max == 0. {
                0.
            } else {
                self.room() / self.max
            };
        if speed <= 0. {
            return 0.;
        }
        (top / speed).clamp(0., self.max)
    }

    /// The line at `top` points below the top of the minimap at the scroll `y`. It can be past the last line.
    pub fn line_at(&self, top: f64, y: f64) -> usize {
        ((top + self.shift(y)) / LINE as f64).floor().max(0.) as usize
    }

    /// The lines that the minimap shows at the scroll `y`, in a text of `lines` lines.
    pub fn rows(&self, y: f64, lines: usize) -> Range<usize> {
        let shift = self.shift(y);
        let first = (shift / LINE as f64).floor() as usize;
        let last = ((shift + self.view) / LINE as f64).ceil() as usize;
        first.min(lines)..last.min(lines)
    }

    /// The scroll that puts `line` in the middle of the view.
    pub fn y_for_middle(&self, line: usize) -> f64 {
        let y = (line as f64 + 0.5) * self.line_height - self.view / 2.;
        y.clamp(0., self.max)
    }
}
