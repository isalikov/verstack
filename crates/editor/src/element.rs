//! Draws an editor. All positions on the screen come from here: the line at a height, the pixels of an offset and
//! the offset at a point.

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    App, BorderStyle, Bounds, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId,
    LayoutId, LineLayout, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollEvent, ShapedGlyphs, ShapedLine, ShapedRun, StrikethroughStyle, Style, TextAlign,
    TextRun, UnderlineStyle, Window, fill, outline, point, px, relative, size, underline_y_offset,
};
use unicode_segmentation::UnicodeSegmentation;
use verstack_language::Severity;
use verstack_syntax::Highlight;
use verstack_text::{Selection, Snapshot};

use crate::{
    columns::{Columns, LONG_LINE, cluster_width, is_control},
    editor::{
        Editor, Hover,
        usages::{self, UsageMark},
    },
    minimap::{self, LINE, MIN_VIEW, Map, PAD, WIDTH},
    pairs,
    problems::{self, MARK_HEIGHT, StripeMark},
    scroll::Scroll,
    style::{EditorStyle, KindStyle},
};

/// The width of the caret bar.
const CARET_WIDTH: f32 = 2.;
const SCROLLBAR_WIDTH: f32 = 10.;
const MIN_THUMB: f32 = 24.;
/// Columns that the caret keeps to the left and right edges, and lines to the top and bottom edges.
const MARGIN_COLUMNS: f32 = 3.;
const MARGIN_LINES: f64 = 1.;
const EMPTY_MATCH_WIDTH: f32 = 2.;

/// One line as the frame shows it.
pub(crate) struct LineShape {
    pub line: usize,
    /// The part of the line that `shaped` shows: the whole line, or for a long line the visible part with one width
    /// of the view at each side.
    pub range: Range<usize>,
    /// For a long line, the column of `range.start`. Positions on a long line are cells of a grid, so that their cost
    /// does not depend on the length of the line.
    pub grid: Option<u32>,
    pub shaped: ShapedLine,
    /// Characters that the shaped text shows as other text, in order.
    subs: Vec<Sub>,
}

/// A tab shown as spaces, or a control character shown as its picture. Each such character has one byte.
#[derive(Clone, Copy, Debug)]
struct Sub {
    /// The offset of the character from `range.start`.
    offset: usize,
    /// Where its text starts in the shaped text, and the length of this text.
    display: usize,
    len: usize,
    /// How many bytes the shaped text has more than the line, up to the end of this character.
    shift: usize,
    /// A control character, not a tab.
    control: bool,
}

/// What gives the text of a line its look, besides the style of the editor.
#[derive(Clone, Copy, Default)]
pub(crate) struct Paint<'a> {
    /// Sorted by start.
    pub highlights: &'a [(Range<usize>, Highlight)],
    /// Unused and deprecated code. The ranges can overlap.
    pub looks: &'a [(Range<usize>, Look)],
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Look {
    pub grey: bool,
    pub strikethrough: bool,
    /// The name under the mouse while ⌘ is held: the link colour and an underline.
    pub link: bool,
}

impl LineShape {
    pub fn new(
        snapshot: &Snapshot,
        columns: &Columns,
        line: usize,
        visible: Range<u32>,
        paint: Paint,
        style: &EditorStyle,
        window: &Window,
    ) -> Self {
        let whole = snapshot.line_range(line);
        let (range, grid) = if whole.len() > LONG_LINE {
            let (range, column) = columns.part(snapshot, line, visible);
            (range, Some(column))
        } else {
            (whole, None)
        };
        let text = snapshot.text(range.clone());
        let (display, subs) = display_text(&text, grid.unwrap_or(0));
        let mut shape = Self {
            line,
            range,
            grid,
            shaped: ShapedLine::default(),
            subs,
        };
        let runs = shape.runs(paint, style);
        shape.shaped =
            window
                .text_system()
                .shape_line(display.into(), style.font_size, &runs, None);
        shape
    }

    /// On a long line, puts each cluster at its cell. The shaper gives some clusters, such as emoji, a width that is
    /// not a whole number of cells, and without this the error grows along the line. [`Self::x`] needs it.
    pub fn snap_to_grid(&mut self, cell: Pixels) {
        let Some(start) = self.grid else {
            return;
        };
        let mut column = start;
        let clusters: Vec<(usize, Pixels)> = self
            .shaped
            .text
            .grapheme_indices(true)
            .map(|(offset, cluster)| {
                let x = cell * (column - start) as f32;
                column += cluster_width(cluster, column);
                (offset, x)
            })
            .collect();
        // Glyphs of one cluster keep their places relative to its first glyph.
        let mut shifts = vec![None; clusters.len()];
        let runs = self
            .shaped
            .runs
            .iter()
            .map(|run| {
                let mut glyphs = run.glyphs.clone().into_vec();
                for glyph in &mut glyphs {
                    let i = clusters
                        .partition_point(|&(offset, _)| offset <= glyph.index)
                        .saturating_sub(1);
                    glyph.position.x += *shifts[i].get_or_insert(clusters[i].1 - glyph.position.x);
                }
                ShapedRun {
                    font_id: run.font_id,
                    glyphs: ShapedGlyphs::from_vec(glyphs),
                }
            })
            .collect();
        let layout = LineLayout {
            font_size: self.shaped.font_size,
            width: cell * (column - start) as f32,
            ascent: self.shaped.ascent,
            descent: self.shaped.descent,
            runs,
            len: self.shaped.len,
        };
        *self.shaped = Arc::new(layout);
    }

    /// The x of `offset` from the start of the line. On a long line, an offset in the shaped part does not need a
    /// walk along the line: the clusters of the part are at their cells.
    pub fn x(&self, offset: usize, snapshot: &Snapshot, columns: &Columns, cell: Pixels) -> Pixels {
        match self.grid {
            Some(start) if self.range.contains(&offset) || offset == self.range.end => {
                cell * start as f32 + self.shaped.x_for_index(self.display(offset))
            }
            Some(_) => cell * columns.column(snapshot, offset) as f32,
            None => self.shaped.x_for_index(self.display(offset)),
        }
    }

    /// The cluster boundary nearest to `x`, from the start of the line.
    pub fn offset(&self, x: Pixels, snapshot: &Snapshot, columns: &Columns, cell: Pixels) -> usize {
        if self.grid.is_some() {
            let column = (x / cell).round().max(0.) as u32;
            return columns.offset(snapshot, self.line, column);
        }
        let display = self.shaped.closest_index_for_x(x);
        let i = self.subs.partition_point(|sub| sub.display <= display);
        let relative = match i.checked_sub(1).map(|i| self.subs[i]) {
            Some(sub) if display >= sub.display + sub.len => display - sub.shift,
            Some(sub) if display == sub.display => sub.offset,
            Some(sub) => {
                let left = self.shaped.x_for_index(sub.display);
                let right = self.shaped.x_for_index(sub.display + sub.len);
                sub.offset + usize::from(x - left > right - x)
            }
            None => display,
        };
        let offset = (self.range.start + relative).min(self.range.end);
        if offset == self.range.end {
            return offset;
        }
        let start = snapshot.previous_caret(snapshot.next_caret(offset));
        if start == offset {
            return offset;
        }
        let end = snapshot.next_caret(start);
        let (left, right) = (
            self.x(start, snapshot, columns, cell),
            self.x(end, snapshot, columns, cell),
        );
        if x - left <= right - x { start } else { end }
    }

    /// The offset in the shaped text.
    fn display(&self, offset: usize) -> usize {
        let relative = offset.clamp(self.range.start, self.range.end) - self.range.start;
        let i = self.subs.partition_point(|sub| sub.offset < relative);
        relative + i.checked_sub(1).map_or(0, |i| self.subs[i].shift)
    }

    /// Runs for the shaped text: a new one at each edge of a highlight or a look. Text without a highlight has the
    /// text colour, and grey code has the colour of a weak warning.
    fn runs(&self, paint: Paint, style: &EditorStyle) -> Vec<TextRun> {
        let (start, end) = (self.range.start, self.range.end);
        let plain = KindStyle {
            color: style.text,
            italic: false,
            bold: false,
            underline: false,
        };
        let mut cuts = vec![start, end];
        let ranges = paint.highlights.iter().map(|(range, _)| range);
        for range in ranges.chain(paint.looks.iter().map(|(range, _)| range)) {
            cuts.extend([range.start, range.end]);
        }
        cuts.retain(|&cut| start <= cut && cut <= end);
        cuts.sort_unstable();
        cuts.dedup();
        let mut highlights = paint.highlights.iter().peekable();
        cuts.windows(2)
            .filter_map(|pair| {
                let (from, to) = (pair[0], pair[1]);
                let len = self.display(to) - self.display(from);
                while highlights.next_if(|(range, _)| range.end <= from).is_some() {}
                let kind = highlights
                    .peek()
                    .filter(|(range, _)| range.start <= from)
                    .and_then(|(_, kind)| style.highlights.get(kind).copied())
                    .unwrap_or(plain);
                let look = paint
                    .looks
                    .iter()
                    .filter(|(range, _)| range.start <= from && to <= range.end)
                    .fold(Look::default(), |all, (_, look)| Look {
                        grey: all.grey || look.grey,
                        strikethrough: all.strikethrough || look.strikethrough,
                        link: all.link || look.link,
                    });
                let mut font = style.font.clone();
                if kind.italic {
                    font = font.italic();
                }
                if kind.bold {
                    font = font.bold();
                }
                (len > 0).then(|| TextRun {
                    len,
                    font,
                    color: if look.link {
                        style.link
                    } else if look.grey {
                        style.weak_warning
                    } else {
                        kind.color
                    },
                    background_color: None,
                    underline: (kind.underline || look.link).then_some(UnderlineStyle {
                        thickness: px(1.),
                        color: None,
                        wavy: false,
                    }),
                    strikethrough: look.strikethrough.then_some(StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                })
            })
            .collect()
    }

    /// Boxes around control characters, from the start of the shaped text.
    fn control_boxes(&self) -> impl Iterator<Item = Range<Pixels>> + '_ {
        self.subs.iter().filter(|sub| sub.control).map(|sub| {
            self.shaped.x_for_index(sub.display)..self.shaped.x_for_index(sub.display + sub.len)
        })
    }
}

/// The text to shape: tabs become spaces to the next tab stop and control characters their pictures. `column` is
/// the column where `text` starts.
fn display_text(text: &str, mut column: u32) -> (String, Vec<Sub>) {
    if !text.bytes().any(|byte| byte == b'\t' || is_control(byte)) {
        return (text.to_owned(), Vec::new());
    }
    let mut display = String::with_capacity(text.len() + 16);
    let mut subs = Vec::new();
    let mut shift = 0;
    for (offset, cluster) in text.grapheme_indices(true) {
        let width = cluster_width(cluster, column);
        column += width;
        let byte = cluster.as_bytes()[0];
        let start = display.len();
        if byte == b'\t' {
            display.extend((0..width).map(|_| ' '));
        } else if is_control(byte) {
            let code = if byte == 0x7f { 0x21 } else { u32::from(byte) };
            display.push(char::from_u32(0x2400 + code).expect("a control picture"));
        } else {
            display.push_str(cluster);
            continue;
        }
        let len = display.len() - start;
        shift += len - 1;
        subs.push(Sub {
            offset,
            display: start,
            len,
            shift,
            control: byte != b'\t',
        });
    }
    (display, subs)
}

/// The geometry of the last frame. Mouse and input methods use it between frames.
pub(crate) struct Frame {
    /// The text that the frame shows.
    pub snapshot: Snapshot,
    pub bounds: Bounds<Pixels>,
    /// The bounds without the gutter.
    pub text_bounds: Bounds<Pixels>,
    pub line_height: Pixels,
    pub cell: Pixels,
    pub first_line: usize,
    /// The part of the first line above the top edge.
    pub top_offset: Pixels,
    pub left: Pixels,
    /// The columns that are shaped on long lines.
    pub visible: Range<u32>,
    pub lines: Vec<LineShape>,
    /// The right edge of the text: the error stripe, and the scrollbar if the text is higher than the view.
    pub track: Bounds<Pixels>,
    pub scrollbar: Option<Scrollbar>,
    pub stripe: Rc<[StripeMark]>,
    /// The marks of the usages at the caret, below the marks of problems.
    pub usage_stripe: Rc<[UsageMark]>,
    /// Between the text and the track, if the view is wide enough and the person did not turn it off.
    pub minimap: Option<MinimapFrame>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MinimapFrame {
    pub bounds: Bounds<Pixels>,
    pub map: Map,
    /// The scroll of the text in the frame: the pixels of lines above the top edge.
    pub y: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Scrollbar {
    pub track: Bounds<Pixels>,
    pub thumb: Bounds<Pixels>,
    /// The pixels of lines that the view can scroll.
    pub max: f64,
}

impl Frame {
    /// The window y of the top of `line`.
    pub fn line_top(&self, line: usize) -> Pixels {
        let rows = line as f32 - self.first_line as f32;
        self.text_bounds.top() - self.top_offset + self.line_height * rows
    }

    /// The line at a window y. Above the first line, the first line; below the last, the last.
    pub fn line_at(&self, y: Pixels) -> usize {
        let rows = ((y - self.text_bounds.top() + self.top_offset) / self.line_height).floor();
        let last = self.snapshot.line_count() - 1;
        (self.first_line as f32 + rows).clamp(0., last as f32) as usize
    }

    /// The window x of the start of each line.
    pub fn line_left(&self) -> Pixels {
        self.text_bounds.left() - self.left
    }

    /// The index of the mark of the error stripe at a point of the window. A mark is small: a point 2 px away from it
    /// still hits it.
    pub fn mark_at(&self, position: Point<Pixels>) -> Option<usize> {
        if !self.track.contains(&position) {
            return None;
        }
        let y = f32::from(position.y - self.track.top());
        self.stripe
            .iter()
            .position(|mark| mark.top - 2. <= y && y < mark.top + MARK_HEIGHT + 2.)
    }

    pub fn shape(&self, line: usize) -> Option<&LineShape> {
        line.checked_sub(self.first_line)
            .and_then(|i| self.lines.get(i))
    }
}

pub(crate) struct EditorElement {
    pub editor: Entity<Editor>,
}

pub(crate) struct Prepaint {
    hitbox: Hitbox,
    text_hitbox: Hitbox,
    /// Over the link, for the hand.
    link_hitbox: Option<Hitbox>,
    frame: Rc<Frame>,
    colors: Colors,
    current_line: Option<Bounds<Pixels>>,
    find: FindMarks,
    /// Behind the usages at the caret: the bounds, and whether the usage writes.
    usages: Vec<(Bounds<Pixels>, bool)>,
    selections: Vec<Bounds<Pixels>>,
    /// Behind the bracket at the primary caret and its match.
    brackets: Vec<Bounds<Pixels>>,
    /// Under the marked text of a composition.
    underlines: Vec<Bounds<Pixels>>,
    carets: Vec<Bounds<Pixels>>,
    controls: Vec<Bounds<Pixels>>,
    numbers: Vec<(Point<Pixels>, ShapedLine)>,
    /// The start and the width of each wave.
    waves: Vec<(Point<Pixels>, Pixels, Severity)>,
    minimap: Option<MinimapPaint>,
    minimap_hitbox: Option<Hitbox>,
}

struct MinimapPaint {
    bounds: Bounds<Pixels>,
    /// In the order of paint.
    quads: Vec<(Bounds<Pixels>, Hsla)>,
}

/// Find in the visible lines.
#[derive(Default)]
struct FindMarks {
    scope: Vec<Bounds<Pixels>>,
    matches: Vec<Bounds<Pixels>>,
    current: Vec<Bounds<Pixels>>,
}

#[derive(Clone, Copy)]
struct Colors {
    background: Hsla,
    text: Hsla,
    gutter: Hsla,
    current_line: Hsla,
    selection: Hsla,
    matching_bracket: Hsla,
    find_match: Hsla,
    find_current: Hsla,
    find_current_border: Hsla,
    find_scope: Hsla,
    usage_read: Hsla,
    usage_write: Hsla,
    usage_border: Hsla,
    usage_read_mark: Hsla,
    usage_write_mark: Hsla,
    caret: Hsla,
    control: Hsla,
    scrollbar: Hsla,
    border: Hsla,
    error: Hsla,
    warning: Hsla,
    weak_warning: Hsla,
}

impl Colors {
    fn of(&self, severity: Severity) -> Hsla {
        match severity {
            Severity::Error => self.error,
            Severity::Warning => self.warning,
            Severity::WeakWarning => self.weak_warning,
        }
    }
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        self.editor
            .update(cx, |editor, cx| layout(editor, bounds, window, cx))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        paint(prepaint, window, cx);
        listen(&self.editor, prepaint, window);
    }
}

/// Scrolls as asked, shapes the visible lines and keeps the geometry in the editor.
fn layout(
    editor: &mut Editor,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Prepaint {
    editor.sync(cx);
    editor.watch_caret(window, cx);
    let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
    editor.drag_outside(window, cx);
    let buffer = editor.buffer.read(cx);
    let snapshot = buffer.snapshot();
    let columns = buffer.columns();
    let style = &editor.style;
    let line_height = style.line_height;
    let font = window.text_system().resolve_font(&style.font);
    let cell = window
        .text_system()
        .advance(font, style.font_size, 'm')
        .map_or(style.font_size * 0.6, |advance| advance.width);
    let line_count = snapshot.line_count();
    let digits = line_count.to_string().len().max(2);
    let gutter_width = cell * (digits + 3) as f32;
    let minimap_bounds =
        (minimap::minimap_shown(cx) && bounds.size.width >= px(MIN_VIEW)).then(|| {
            Bounds::new(
                point(bounds.right() - px(SCROLLBAR_WIDTH + WIDTH), bounds.top()),
                size(px(WIDTH), bounds.size.height),
            )
        });
    let minimap_width = minimap_bounds.map_or(px(0.), |minimap| minimap.size.width);
    if minimap_width != editor.minimap_width {
        editor.minimap_width = minimap_width;
        // The owner puts its signs left of the minimap in its next render.
        window.request_animation_frame();
    }
    // No text under the minimap.
    let text_bounds = Bounds::from_corners(
        point(bounds.left() + gutter_width, bounds.top()),
        point(
            minimap_bounds.map_or(bounds.right(), |minimap| minimap.left()),
            bounds.bottom(),
        ),
    );
    let text_bounds = Bounds {
        origin: text_bounds.origin,
        size: size(text_bounds.size.width.max(px(0.)), text_bounds.size.height),
    };
    let view_height = f32::from(text_bounds.size.height);
    let height = f32::from(line_height);

    let primary = *editor.selections.primary();
    let primary_line = snapshot.point(primary.caret).line;
    let current_y = editor.scroll.y(&snapshot, height);
    let mut y = current_y;
    if editor.autoscroll {
        let line_top = primary_line as f64 * height as f64;
        let hidden = line_top < y || line_top + height as f64 > y + view_height as f64;
        if let Some(below) = editor.height {
            // A smaller view, or a caret line that was off the screen, still shows the whole line.
            let below = f32::from(below).min(view_height - height).max(0.);
            y = line_top - below as f64;
        } else if editor.center && hidden {
            y = line_top + (height - view_height) as f64 / 2.;
        } else {
            let top = (primary_line as f64 - MARGIN_LINES) * height as f64;
            let bottom =
                (primary_line as f64 + 1. + MARGIN_LINES) * height as f64 - view_height as f64;
            y = y.max(bottom).min(top.max(0.));
        }
        // The space below the last line is only for the wheel and the scrollbar: a caret at the end keeps the last
        // line at the bottom edge.
        let fit = line_count as f64 * height as f64 - view_height as f64;
        y = y.min(fit.max(current_y));
    }
    editor.scroll.set_y(y, &snapshot, height, view_height);
    let first_line = editor.scroll.top_line(&snapshot);
    let top_offset = px(editor.scroll.top_offset);
    // At least one line, also in a view of no height, so that the carets always have a line.
    let rows = ((view_height + editor.scroll.top_offset) / height)
        .ceil()
        .max(1.) as usize;
    let lines = first_line..(first_line + rows).min(line_count);

    let view_width = text_bounds.size.width;
    if editor.autoscroll {
        let paint = Paint::default();
        let mut shape =
            LineShape::new(&snapshot, columns, primary_line, 0..0, paint, style, window);
        shape.snap_to_grid(cell);
        let x = shape.x(primary.caret, &snapshot, columns, cell);
        let margin = cell * MARGIN_COLUMNS;
        let left = px(editor.scroll.left);
        let left = left
            .max(x + margin - view_width)
            .min((x - margin).max(px(0.)));
        editor.scroll.left = f32::from(left);
        editor.autoscroll = false;
        editor.center = false;
        editor.height = None;
    }
    let widest = cell * buffer.widest() as f32;
    let max_left = (widest + cell * MARGIN_COLUMNS - view_width).max(px(0.));
    // A visible line can be wider than the widest line that is known yet.
    let max_left = lines.clone().fold(max_left, |max, line| {
        let range = snapshot.line_range(line);
        if range.len() > LONG_LINE {
            max
        } else {
            max.max(cell * (range.len() as f32 + MARGIN_COLUMNS) - view_width)
        }
    });
    editor.scroll.left = editor.scroll.left.clamp(0., f32::from(max_left));
    let left = px(editor.scroll.left);
    let screen = (view_width / cell).ceil() as u32 + 1;
    let first_column = (left / cell).floor() as u32;
    let visible = first_column.saturating_sub(screen)..first_column + 2 * screen;

    // Short lines next to each other ask for highlights together; a long line asks only for its visible part.
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for line in lines.clone() {
        let range = snapshot.line_range(line);
        let range = if range.len() > LONG_LINE {
            columns.part(&snapshot, line, visible.clone()).0
        } else {
            range
        };
        match ranges.last_mut() {
            Some(last) if last.end + 1 == range.start && range.len() <= LONG_LINE => {
                last.end = range.end
            }
            _ => ranges.push(range),
        }
    }
    let highlights: Vec<_> = ranges
        .iter()
        .flat_map(|range| buffer.highlights(range.clone()))
        .collect();
    let visible_range =
        snapshot.line_range(lines.start).start..snapshot.line_range(lines.end - 1).end;
    // A problem that touches two of the ranges comes two times. Its looks add nothing, and its second wave is cut
    // away below.
    let problems: Vec<_> = buffer
        .problems()
        .iter()
        .flat_map(|set| ranges.iter().flat_map(|range| set.touching(range.clone())))
        .collect();
    let link = (editor.link.as_ref())
        .filter(|link| link.version == snapshot.version())
        .map(|link| link.range.clone());
    let mut looks: Vec<(Range<usize>, Look)> = problems
        .iter()
        .filter(|(_, item)| item.unused || item.deprecated)
        .map(|(range, item)| {
            let look = Look {
                grey: item.unused,
                strikethrough: item.deprecated,
                link: false,
            };
            (range.clone(), look)
        })
        .collect();
    if let Some(link) = &link {
        let look = Look {
            link: true,
            ..Look::default()
        };
        looks.push((link.clone(), look));
    }
    let shapes: Vec<LineShape> = lines
        .clone()
        .map(|line| {
            let range = snapshot.line_range(line);
            let first = highlights.partition_point(|(span, _)| span.end <= range.start);
            let last = highlights.partition_point(|(span, _)| span.start < range.end);
            let line_looks: Vec<_> = looks
                .iter()
                .filter(|(look, _)| look.start < range.end && look.end > range.start)
                .cloned()
                .collect();
            let paint = Paint {
                highlights: &highlights[first..last.max(first)],
                looks: &line_looks,
            };
            let mut shape = LineShape::new(
                &snapshot,
                columns,
                line,
                visible.clone(),
                paint,
                style,
                window,
            );
            shape.snap_to_grid(cell);
            shape
        })
        .collect();

    let track = Bounds::new(
        point(bounds.right() - px(SCROLLBAR_WIDTH), text_bounds.top()),
        size(px(SCROLLBAR_WIDTH), text_bounds.size.height),
    );
    // The marks change only with the text, a new set or a height.
    let key = (
        snapshot.version(),
        buffer.problems_set(),
        f32::from(track.size.height).to_bits(),
        height.to_bits(),
    );
    let view = f32::from(track.size.height);
    // The scale of the scrollbar, which also shows the space below the last line.
    let scale = || {
        let content = Scroll::max_y(&snapshot, height, view) + view as f64;
        (height as f64 * view as f64 / content) as f32
    };
    let stripe = match &editor.stripe {
        Some((old, stripe)) if *old == key => stripe.clone(),
        _ => {
            let stripe: Rc<[StripeMark]> =
                problems::stripe(buffer.problems(), &snapshot, view, scale()).into();
            editor.stripe = Some((key, stripe.clone()));
            stripe
        }
    };
    let usages = editor.usages.as_ref();
    let usage_stripe = match usages {
        None => Rc::from([]),
        Some(usages) => {
            let key = (key.0, usages.id, key.2, key.3);
            match &editor.usage_stripe {
                Some((old, stripe)) if *old == key => stripe.clone(),
                _ => {
                    let stripe: Rc<[UsageMark]> =
                        usages::stripe(&usages.list, &snapshot, view, scale()).into();
                    editor.usage_stripe = Some((key, stripe.clone()));
                    stripe
                }
            }
        }
    };
    let frame = Frame {
        snapshot: snapshot.clone(),
        bounds,
        text_bounds,
        line_height,
        cell,
        first_line,
        top_offset,
        left,
        visible,
        lines: shapes,
        track,
        scrollbar: scrollbar(&snapshot, &editor.scroll, track, height),
        stripe,
        usage_stripe,
        minimap: minimap_bounds.map(|bounds| MinimapFrame {
            bounds,
            map: Map::new(line_count, height, view_height, window.scale_factor()),
            y: editor.scroll.y(&snapshot, height),
        }),
    };

    // The text that the frame shapes: whole short lines, next ones together, and the shaped part of each long line.
    // Marks outside it are not on the screen, and on a long line each position outside it costs a walk along the
    // line.
    let mut shown: Vec<Range<usize>> = Vec::new();
    for shape in &frame.lines {
        match shown.last_mut() {
            Some(last) if last.end + 1 == shape.range.start => last.end = shape.range.end,
            _ => shown.push(shape.range.clone()),
        }
    }
    // The shape of the line at `offset`, if the offset is in its shaped part.
    let shown_at = |offset: usize| {
        if offset < visible_range.start || offset > visible_range.end {
            return None;
        }
        let shape = frame
            .shape(snapshot.point(offset).line)
            .expect("a visible line");
        (shape.range.start..=shape.range.end)
            .contains(&offset)
            .then_some(shape)
    };
    // The bounds of `start..end` on each visible line, with the height of the line.
    let parts = |start: usize, end: usize| {
        let mut parts = Vec::new();
        if start >= end || end < visible_range.start || start > visible_range.end {
            return parts;
        }
        let from = snapshot.point(start.max(visible_range.start)).line;
        let to = snapshot.point(end.min(visible_range.end)).line;
        for shape in &frame.lines[from - first_line..=to - first_line] {
            let line = snapshot.line_range(shape.line);
            let (a, b) = (start.max(shape.range.start), end.min(shape.range.end));
            if a > b {
                continue;
            }
            let x0 = shape.x(a, &snapshot, columns, cell);
            let x1 = if end > line.end {
                left + view_width
            } else {
                shape.x(b, &snapshot, columns, cell)
            };
            if x1 > x0 {
                parts.push(Bounds::new(
                    point(frame.line_left() + x0, frame.line_top(shape.line)),
                    size(x1 - x0, line_height),
                ));
            }
        }
        parts
    };
    let usages: Vec<(Bounds<Pixels>, bool)> = usages.map_or_else(Vec::new, |usages| {
        (usages.touching(visible_range.clone()).iter())
            .flat_map(|usage| {
                let parts = parts(usage.range.start, usage.range.end);
                parts.into_iter().map(|bounds| (bounds, usage.write))
            })
            .collect()
    });
    let mut selections = Vec::new();
    let mut carets = Vec::new();
    let show_carets = editor.caret_visible && editor.focus.is_focused(window);
    for selection in editor.selections.all() {
        let (start, end) = (
            selection.tail.min(selection.caret),
            selection.tail.max(selection.caret),
        );
        if end < visible_range.start || start > visible_range.end {
            continue;
        }
        if show_carets && let Some(shape) = shown_at(selection.caret) {
            let x = frame.line_left() + shape.x(selection.caret, &snapshot, columns, cell);
            carets.push(Bounds::new(
                point(x, frame.line_top(shape.line)),
                size(px(CARET_WIDTH), line_height),
            ));
        }
        selections.extend(parts(start, end));
    }
    let link_bounds = link.and_then(|link| parts(link.start, link.end).first().copied());

    // A bar 2 px wide at an offset of a visible line, as for an empty match.
    let bar = |offset: usize| {
        shown_at(offset).map(|shape| {
            let x = frame.line_left() + shape.x(offset, &snapshot, columns, cell);
            Bounds::new(
                point(x, frame.line_top(shape.line)),
                size(px(EMPTY_MATCH_WIDTH), line_height),
            )
        })
    };
    let marked_range = |range: &Range<usize>| {
        if range.is_empty() {
            bar(range.start).into_iter().collect()
        } else {
            parts(range.start, range.end)
        }
    };
    let (marks, ask) = editor.find_marks(&shown).unzip();
    let mut find = FindMarks::default();
    if let Some(marks) = &marks {
        find.scope = marks
            .scope
            .as_ref()
            .map_or_else(Vec::new, |scope| parts(scope.start, scope.end));
        find.matches = marks.matches.iter().flat_map(marked_range).collect();
        find.current = marks.current.as_ref().map_or_else(Vec::new, marked_range);
    }

    // A wave under each line part of a problem, or under the next character for a problem of zero width. Unused and
    // deprecated code has no wave. Where waves overlap, only the highest kind draws.
    let mut wave_parts = Vec::new();
    for (range, item) in problems
        .iter()
        .filter(|(_, item)| !item.unused && !item.deprecated)
    {
        let mut part = |shape: &LineShape, a: usize, b: usize| {
            let x0 = frame.line_left() + shape.x(a, &snapshot, columns, cell);
            let x1 = if b > a {
                frame.line_left() + shape.x(b, &snapshot, columns, cell)
            } else {
                x0 + cell
            };
            let y = underline_y_offset(line_height, shape.shaped.ascent, shape.shaped.descent);
            let y = frame.line_top(shape.line) + y;
            wave_parts.push((shape.line, x0, x1, y, item.severity));
        };
        if range.is_empty() {
            if let Some(shape) = shown_at(range.start) {
                let end = snapshot.line_range(shape.line).end.min(shape.range.end);
                part(
                    shape,
                    range.start,
                    snapshot.next_caret(range.start).min(end),
                );
            }
            continue;
        }
        let from = snapshot.point(range.start.max(visible_range.start)).line;
        let to = snapshot.point(range.end.min(visible_range.end)).line;
        for shape in &frame.lines[from - first_line..=to - first_line] {
            let line = snapshot.line_range(shape.line);
            let mut a = range.start.max(line.start).max(shape.range.start);
            let b = range.end.min(line.end).min(shape.range.end);
            // On the next lines of a problem, the wave starts after the indent.
            if range.start < line.start && a == line.start {
                a = indent_end(&snapshot, a..b);
            }
            if a < b {
                part(shape, a, b);
            }
        }
    }
    wave_parts.sort_by_key(|part| std::cmp::Reverse(part.4));
    let mut waves = Vec::new();
    for (i, &(line, x0, x1, y, severity)) in wave_parts.iter().enumerate() {
        let mut pieces = vec![(x0, x1)];
        for &(_, a, b, _, _) in wave_parts[..i].iter().filter(|part| part.0 == line) {
            pieces = pieces
                .into_iter()
                .flat_map(|(c, d)| [(c, d.min(a)), (c.max(b), d)])
                .filter(|(c, d)| c < d)
                .collect();
        }
        waves.extend(
            pieces
                .into_iter()
                .map(|(c, d)| (point(c, y), d - c, severity)),
        );
    }

    let brackets = pairs::matching(&snapshot, buffer.code(), primary.caret)
        .into_iter()
        .flatten()
        .flat_map(|bracket| parts(bracket, bracket + 1))
        .collect();

    // Only the view that composes shows the marked text: a thin line under it, and a thick one under the part that
    // the input method selects. Other views show plain text.
    let marked = buffer.marked_by(cx.entity_id());
    let mut underlines = Vec::new();
    if let Some(marked) = &marked {
        let selected = primary.tail.min(primary.caret).max(marked.start)
            ..primary.tail.max(primary.caret).min(marked.end);
        for (range, thickness) in [(marked.clone(), px(1.)), (selected, px(2.))] {
            underlines.extend(parts(range.start, range.end).into_iter().map(|part| {
                Bounds::new(
                    point(part.left(), part.bottom() - thickness),
                    size(part.size.width, thickness),
                )
            }));
        }
    }
    // The candidate window of the input method follows the caret when the view scrolls or the caret moves.
    let ime_position = marked.map(|_| {
        let x = frame.shape(primary_line).map_or(px(0.), |shape| {
            shape.x(primary.caret, &snapshot, columns, cell)
        });
        point(frame.line_left() + x, frame.line_top(primary_line))
    });
    if ime_position.is_some() && ime_position != editor.ime_position {
        window.invalidate_character_coordinates();
    }
    editor.ime_position = ime_position;

    let current_line = lines.contains(&primary_line).then(|| {
        Bounds::new(
            point(bounds.left(), frame.line_top(primary_line)),
            size(bounds.size.width, line_height),
        )
    });
    let mut controls = Vec::new();
    for shape in &frame.lines {
        let origin_x = frame.line_left() + shape.grid.map_or(px(0.), |column| cell * column as f32);
        for xs in shape.control_boxes() {
            controls.push(Bounds::new(
                point(
                    origin_x + xs.start + px(1.),
                    frame.line_top(shape.line) + px(2.),
                ),
                size(xs.end - xs.start - px(2.), line_height - px(4.)),
            ));
        }
    }
    let numbers = lines
        .clone()
        .map(|line| {
            let color = if line == primary_line {
                style.current_line_number
            } else {
                style.line_number
            };
            let text = (line + 1).to_string();
            let run = TextRun {
                len: text.len(),
                font: style.font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped =
                window
                    .text_system()
                    .shape_line(text.into(), style.font_size, &[run], None);
            let x = bounds.left() + gutter_width - cell * 2. - shaped.width();
            (point(x, frame.line_top(line)), shaped)
        })
        .collect();

    let colors = Colors {
        background: style.background,
        text: style.text,
        gutter: style.gutter,
        current_line: style.current_line,
        selection: style.selection,
        matching_bracket: style.matching_bracket,
        find_match: style.find_match,
        find_current: style.find_current,
        find_current_border: style.find_current_border,
        find_scope: style.find_scope,
        usage_read: style.usage_read,
        usage_write: style.usage_write,
        usage_border: style.usage_border,
        usage_read_mark: style.usage_read_mark,
        usage_write_mark: style.usage_write_mark,
        caret: style.caret,
        control: style.line_number,
        scrollbar: style.scrollbar,
        border: style.border,
        error: style.error,
        warning: style.warning,
        weak_warning: style.weak_warning,
    };
    let (minimap, minimap_ask) = (frame.minimap)
        .map(|minimap| minimap_paint(editor, minimap, &snapshot, window, cx))
        .unzip();
    let text_hitbox = window.insert_hitbox(text_bounds, HitboxBehavior::Normal);
    let link_hitbox =
        link_bounds.map(|bounds| window.insert_hitbox(bounds, HitboxBehavior::Normal));
    let minimap_hitbox =
        minimap_bounds.map(|bounds| window.insert_hitbox(bounds, HitboxBehavior::Normal));
    let frame = Rc::new(frame);
    editor.frame = Some(frame.clone());
    let mut ask = ask.unwrap_or_default();
    ask.extend(minimap_ask.into_iter().flatten());
    ask.sort_by_key(|part| part.start);
    editor.find_frame(ask, &snapshot, cx);
    if let Some((offset, version)) = editor.visited.take()
        && version == snapshot.version()
    {
        cx.emit(Hover::Visited(offset));
    }
    Prepaint {
        hitbox,
        text_hitbox,
        link_hitbox,
        frame,
        colors,
        current_line,
        find,
        usages,
        selections,
        brackets,
        underlines,
        carets,
        controls,
        numbers,
        waves,
        minimap,
        minimap_hitbox,
    }
}

/// The quads of the minimap in the order of paint, section 3 of `docs/specs/minimap.md`: the box, caret lines,
/// selection, blocks, usages, Find matches and problems. A line without runs has no blocks until a job makes them.
/// Also returns the parts of the text where Find must ask for more matches.
fn minimap_paint(
    editor: &Editor,
    minimap: MinimapFrame,
    snapshot: &Snapshot,
    window: &Window,
    cx: &mut Context<Editor>,
) -> (MinimapPaint, Vec<Range<usize>>) {
    let MinimapFrame { bounds, map, y } = minimap;
    let rows = map.rows(y, snapshot.line_count());
    let view = cx.entity_id();
    let parts =
        (editor.buffer).update(cx, |buffer, cx| buffer.minimap_runs(view, rows.clone(), cx));
    let style = &editor.style;
    let scale = window.scale_factor();
    let left = bounds.left() + px(PAD);
    let top = bounds.top() - px(map.shift(y) as f32);
    let row_top = |line: usize| top + px(LINE * line as f32);
    let block_height = px(LINE - 1. / scale);
    let across = |line: usize, height: Pixels| {
        Bounds::new(
            point(bounds.left() + px(1.), row_top(line)),
            size(bounds.size.width - px(1.), height),
        )
    };
    let cells = |line: usize, cells: Range<u32>| {
        Bounds::new(
            point(left + px(cells.start as f32), row_top(line)),
            size(px((cells.end - cells.start) as f32), block_height),
        )
    };

    let box_top = bounds.top() + px(map.painted_box_top(y) as f32);
    let box_height = px(map.box_height() as f32);
    let box_color = if editor.minimap_hover || editor.minimap_dragging() {
        style.minimap_box_hover
    } else {
        style.scrollbar
    };
    let mut quads = vec![(
        Bounds::new(
            point(bounds.left() + px(1.), box_top),
            size(bounds.size.width - px(1.), box_height),
        ),
        box_color,
    )];
    if rows.is_empty() {
        return (MinimapPaint { bounds, quads }, Vec::new());
    }
    let selections = editor.selections.all();
    for line in rows.clone() {
        let line_range = snapshot.line_range(line);
        let i = selections.partition_point(|selection| selection.caret < line_range.start);
        if selections
            .get(i)
            .is_some_and(|selection| selection.caret <= line_range.end)
        {
            quads.push((across(line, px(LINE)), style.text.alpha(0.16)));
        }
    }
    // Each kind of mark costs at most the first columns of each row, whatever the count of its ranges.
    let mut marks = minimap::Marks::new(snapshot, rows.clone());
    let selection_color = style.selection.alpha(1.);
    let selected = |selection: &Selection| {
        selection.tail.min(selection.caret)..selection.tail.max(selection.caret)
    };
    marks.sorted(|line| {
        minimap::from_line(selections, selected, line)
            .iter()
            .map(|selection| {
                let range = selected(selection);
                let color = (!range.is_empty()).then_some(selection_color);
                (range, color)
            })
    });
    let quads_of = |marks: &mut minimap::Marks<Hsla>, quads: &mut Vec<_>| {
        quads.extend((marks.marks.drain(..)).map(|(line, span, color)| (cells(line, span), color)));
    };
    quads_of(&mut marks, &mut quads);

    // A block outside the box has 70% of its colour, so that the visible part stands out. The middle of its row
    // decides, so that no block splits.
    let first_block = quads.len();
    for line in rows.clone() {
        let Some(runs) = parts.iter().find_map(|runs| runs.line(line)) else {
            continue;
        };
        let middle = row_top(line) + px(LINE / 2.);
        let inside = box_top <= middle && middle < box_top + box_height;
        for run in runs {
            let color = (run.kind.and_then(|kind| style.highlights.get(&kind)))
                .map_or(style.text, |kind| kind.color);
            let color = if inside { color } else { color.opacity(0.7) };
            let block = cells(line, u32::from(run.start)..u32::from(run.end));
            let after_block = quads.len() > first_block;
            match quads.last_mut() {
                // Kinds of one colour make one block.
                Some((last, last_color))
                    if after_block
                        && *last_color == color
                        && last.top() == block.top()
                        && last.right() == block.left() =>
                {
                    last.size.width += block.size.width
                }
                _ => quads.push((block, color)),
            }
        }
    }

    if let Some(usages) = &editor.usages {
        marks.sorted(|line| {
            usages.touching(line.clone()).iter().map(|usage| {
                let color = if usage.write {
                    style.usage_write_mark
                } else {
                    style.usage_read_mark
                };
                (usage.range.clone(), Some(color))
            })
        });
    }
    let lines = rows.clone().map(|line| snapshot.line_range(line));
    let (lists, ask) = editor.find_lists(lines).unzip();
    if let Some(lists) = lists {
        // The kept matches and the matches after them make one list, so that their marks on one row join.
        let found = Some(style.find_match.alpha(0.55));
        marks.sorted(|line| {
            let kept = minimap::from_line(lists.kept, |(range, _)| range.clone(), line);
            let beyond = minimap::from_line(lists.beyond, Range::clone, line);
            (kept.iter().map(|(range, _)| range))
                .chain(beyond)
                .map(|range| (range.clone(), found))
        });
        let current = Some(style.find_current.alpha(0.9));
        marks.sorted(|_| lists.current.clone().map(|range| (range, current)));
    }
    // The highest kind on top. Problems can overlap, so the marks of each row are sorted before they join. A set of
    // problems is short, so each row looks at all problems that touch it.
    let buffer = editor.buffer.read(cx);
    for severity in [Severity::WeakWarning, Severity::Warning, Severity::Error] {
        let color = match severity {
            Severity::Error => style.error,
            Severity::Warning => style.warning,
            Severity::WeakWarning => style.weak_warning,
        };
        let mut spans = Vec::new();
        for line in rows.clone() {
            let line_range = snapshot.line_range(line);
            spans.clear();
            for (range, _) in (buffer.problems().iter())
                .flat_map(|set| set.touching(line_range.clone()))
                .filter(|(_, item)| item.severity == severity && problems::counted(item))
            {
                let line_cells = marks.cells(line);
                // The next lines of a problem start after their indent, as its waves do.
                let a = if range.start < line_range.start {
                    line_cells.indent()
                } else {
                    range.start
                };
                let b = range.end.min(line_range.end);
                if a < b || range.is_empty() {
                    spans.push(line_cells.cells(a..b.max(a)));
                }
            }
            spans.sort_by_key(|span| span.start);
            for span in spans.drain(..) {
                marks.push(line, span, color);
            }
        }
    }
    quads_of(&mut marks, &mut quads);
    (MinimapPaint { bounds, quads }, ask.unwrap_or_default())
}

/// The end of the spaces and tabs at the start of `range`.
fn indent_end(snapshot: &Snapshot, range: Range<usize>) -> usize {
    let mut end = range.start;
    for chunk in snapshot.chunks(range) {
        let blank = chunk
            .bytes()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        end += blank;
        if blank < chunk.len() {
            break;
        }
    }
    end
}

fn scrollbar(
    snapshot: &Snapshot,
    scroll: &Scroll,
    track: Bounds<Pixels>,
    line_height: f32,
) -> Option<Scrollbar> {
    let view = f32::from(track.size.height) as f64;
    let max = Scroll::max_y(snapshot, line_height, view as f32);
    if max == 0. {
        return None;
    }
    let content = max + view;
    let thumb_height = (view * view / content).max(MIN_THUMB as f64).min(view);
    let thumb_top = scroll.y(snapshot, line_height) / max * (view - thumb_height);
    let thumb = Bounds::new(
        point(track.left() + px(2.), track.top() + px(thumb_top as f32)),
        size(px(SCROLLBAR_WIDTH - 4.), px(thumb_height as f32)),
    );
    Some(Scrollbar { track, thumb, max })
}

fn paint(prepaint: &mut Prepaint, window: &mut Window, cx: &mut App) {
    let frame = prepaint.frame.clone();
    let colors = prepaint.colors;
    window.paint_quad(fill(frame.bounds, colors.background));
    window.paint_quad(fill(
        Bounds::from_corners(
            frame.bounds.origin,
            point(frame.text_bounds.left(), frame.bounds.bottom()),
        ),
        colors.gutter,
    ));
    if let Some(bounds) = prepaint.current_line {
        window.paint_quad(fill(bounds, colors.current_line));
    }
    let mask = ContentMask {
        bounds: frame.text_bounds,
    };
    window.with_content_mask(Some(mask), |window| {
        for bounds in &prepaint.find.scope {
            window.paint_quad(fill(*bounds, colors.find_scope));
        }
        // Below the matches of Find.
        for &(bounds, write) in &prepaint.usages {
            let background = if write {
                colors.usage_write
            } else {
                colors.usage_read
            };
            let quad = fill(bounds, background).border_widths(px(1.));
            window.paint_quad(quad.border_color(colors.usage_border));
        }
        for bounds in &prepaint.find.matches {
            window.paint_quad(fill(*bounds, colors.find_match));
        }
        for bounds in &prepaint.selections {
            window.paint_quad(fill(*bounds, colors.selection));
        }
        for bounds in &prepaint.find.current {
            window.paint_quad(fill(*bounds, colors.find_current));
        }
        for bounds in &prepaint.brackets {
            window.paint_quad(fill(*bounds, colors.matching_bracket));
        }
        for shape in &frame.lines {
            let x = frame.line_left()
                + shape
                    .grid
                    .map_or(px(0.), |column| frame.cell * column as f32);
            let origin = point(x, frame.line_top(shape.line));
            shape
                .shaped
                .paint(origin, frame.line_height, TextAlign::Left, None, window, cx)
                .ok();
        }
        for bounds in &prepaint.controls {
            window.paint_quad(outline(*bounds, colors.control, BorderStyle::Solid));
        }
        for bounds in &prepaint.underlines {
            window.paint_quad(fill(*bounds, colors.text));
        }
        for &(origin, width, severity) in &prepaint.waves {
            let wave = UnderlineStyle {
                thickness: px(1.),
                color: Some(colors.of(severity)),
                wavy: true,
            };
            window.paint_underline(origin, width, &wave);
        }
        for bounds in &prepaint.find.current {
            window.paint_quad(outline(
                *bounds,
                colors.find_current_border,
                BorderStyle::Solid,
            ));
        }
        for bounds in &prepaint.carets {
            window.paint_quad(fill(*bounds, colors.caret));
        }
    });
    let gutter = Bounds::from_corners(
        frame.bounds.origin,
        point(frame.text_bounds.left(), frame.bounds.bottom()),
    );
    window.with_content_mask(Some(ContentMask { bounds: gutter }), |window| {
        for (origin, shaped) in &prepaint.numbers {
            shaped
                .paint(
                    *origin,
                    frame.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
        }
    });
    let mark_bounds = |top: f32| {
        Bounds::new(
            point(frame.track.left() + px(2.), frame.track.top() + px(top)),
            size(px(SCROLLBAR_WIDTH - 4.), px(MARK_HEIGHT)),
        )
    };
    // Below the marks of problems, so that an error always shows.
    for mark in frame.usage_stripe.iter() {
        let color = if mark.write {
            colors.usage_write_mark
        } else {
            colors.usage_read_mark
        };
        window.paint_quad(fill(mark_bounds(mark.top), color));
    }
    for mark in frame.stripe.iter() {
        window.paint_quad(fill(mark_bounds(mark.top), colors.of(mark.severity)));
    }
    if let Some(minimap) = &prepaint.minimap {
        let bounds = minimap.bounds;
        window.paint_quad(fill(bounds, colors.background));
        let line = Bounds::new(bounds.origin, size(px(1.), bounds.size.height));
        window.paint_quad(fill(line, colors.border));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            // In one layer the quads share one draw order: five times cheaper (section 6 of the specification).
            // GPUI keeps the order of insertion inside it.
            window.paint_layer(|window| {
                for &(bounds, color) in &minimap.quads {
                    window.paint_quad(fill(bounds, color));
                }
            });
        });
    }
    // Over the marks, so that a file with many problems still shows where it is.
    if let Some(scrollbar) = frame.scrollbar {
        window.paint_quad(fill(scrollbar.thumb, colors.scrollbar).corner_radii(px(3.)));
    }
}

fn listen(editor: &Entity<Editor>, prepaint: &Prepaint, window: &mut Window) {
    window.set_cursor_style(CursorStyle::IBeam, &prepaint.text_hitbox);
    if let Some(link) = &prepaint.link_hitbox {
        window.set_cursor_style(CursorStyle::PointingHand, link);
    }
    if let Some(minimap) = &prepaint.minimap_hitbox {
        window.set_cursor_style(CursorStyle::Arrow, minimap);
    }
    let hitbox = prepaint.hitbox.clone();
    window.on_mouse_event({
        let editor = editor.clone();
        let hitbox = hitbox.clone();
        let text = prepaint.text_hitbox.clone();
        move |event: &MouseDownEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            if event.button == MouseButton::Left && hitbox.is_hovered(window) {
                editor.update(cx, |editor, cx| editor.mouse_down(event, window, cx));
                cx.stop_propagation();
            } else if event.button == MouseButton::Middle && text.is_hovered(window) {
                editor.update(cx, |editor, cx| {
                    editor.middle_click(event.position, window, cx)
                });
                cx.stop_propagation();
            }
        }
    });
    // Only while the view has the focus: GPUI gives a change of the keys to the focused elements.
    window.on_modifiers_changed({
        let editor = editor.clone();
        move |event, _, cx| editor.update(cx, |editor, cx| editor.link_keys(event.modifiers, cx))
    });
    window.on_mouse_event({
        let editor = editor.clone();
        let hitbox = hitbox.clone();
        let minimap = prepaint.minimap_hitbox.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            // A drag that selects text does not light the box.
            let over = minimap
                .as_ref()
                .is_some_and(|minimap| minimap.is_hovered(window))
                && (!event.dragging() || editor.read(cx).minimap_dragging());
            if over != editor.read(cx).minimap_hover {
                editor.update(cx, |editor, cx| {
                    editor.minimap_hover = over;
                    cx.notify();
                });
            }
            if event.dragging() && editor.read(cx).dragging() {
                editor.update(cx, |editor, cx| {
                    editor.mouse_drag(event.position, window, cx)
                });
                return;
            }
            let hovered = hitbox.is_hovered(window) && !event.dragging();
            if hovered || editor.read(cx).hovering() {
                editor.update(cx, |editor, cx| {
                    editor.mouse_move(event.position, event.modifiers, hovered, window, cx)
                });
            }
        }
    });
    window.on_mouse_event({
        let editor = editor.clone();
        move |event: &MouseUpEvent, phase, _, cx| {
            if phase.bubble() && event.button == MouseButton::Left && editor.read(cx).dragging() {
                editor.update(cx, |editor, cx| editor.mouse_up(event.position, cx));
            }
        }
    });
    window.on_mouse_event({
        let editor = editor.clone();
        move |event: &ScrollEvent, phase, window, cx| {
            if phase.bubble() && hitbox.is_hovered(window) {
                editor.update(cx, |editor, cx| editor.scroll_wheel(event, cx));
                cx.stop_propagation();
            }
        }
    });
}
