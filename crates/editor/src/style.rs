use std::collections::HashMap;

use gpui_kit::{Font, Hsla, Pixels};
use verstack_syntax::Highlight;

/// Colours, the font and the sizes of an editor. `app` makes it from the theme.
#[derive(Clone, Debug)]
pub struct EditorStyle {
    pub background: Hsla,
    pub text: Hsla,
    pub selection: Hsla,
    pub current_line: Hsla,
    pub gutter: Hsla,
    pub line_number: Hsla,
    pub current_line_number: Hsla,
    pub caret: Hsla,
    /// Behind the bracket at the caret and its match.
    pub matching_bracket: Hsla,
    /// The scrollbar thumb, and the box of the visible lines in the minimap.
    pub scrollbar: Hsla,
    /// The box of the minimap while the pointer is over the minimap or drags it.
    pub minimap_box_hover: Hsla,
    /// The line between the text and the minimap.
    pub border: Hsla,
    /// Behind each match of Find while the bar is open.
    pub find_match: Hsla,
    /// Behind the current match, over the selection.
    pub find_current: Hsla,
    /// The border of the current match.
    pub find_current_border: Hsla,
    /// Behind the scope of In Selection.
    pub find_scope: Hsla,
    /// Behind the usages of the name at the caret that read it, and that write it, with a border.
    pub usage_read: Hsla,
    pub usage_write: Hsla,
    pub usage_border: Hsla,
    /// The marks of these usages on the scrollbar, below the marks of problems.
    pub usage_read_mark: Hsla,
    pub usage_write_mark: Hsla,
    /// The waves and the stripe marks of problems. Unused code has the colour of a weak warning.
    pub error: Hsla,
    pub warning: Hsla,
    pub weak_warning: Hsla,
    /// The text and the underline of a name under the mouse while ⌘ is held.
    pub link: Hsla,
    /// A kind without a style has the colour of `text`.
    pub highlights: HashMap<Highlight, KindStyle>,
    /// Use a monospace font with an italic and a bold of the same width: the remembered column counts cells.
    pub font: Font,
    pub font_size: Pixels,
    pub line_height: Pixels,
}

/// How the editor draws one kind of code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KindStyle {
    pub color: Hsla,
    pub italic: bool,
    pub bold: bool,
    pub underline: bool,
}
