//! The parts of the tool windows at the bottom, Problems and Find: the frame, the list, a group of a file and a row. Both
//! windows look the same and take clicks in the same way.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, IconName, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::navigate;

pub const ROW_HEIGHT: Pixels = px(24.);
pub const FONT_SIZE: Pixels = px(13.);
pub const INDENT: Pixels = px(18.);

/// The tool window: its name and `bar` above the content.
pub fn frame(
    name: &'static str,
    bar: impl IntoIterator<Item = AnyElement>,
    content: AnyElement,
    theme: &Theme,
) -> Div {
    v_flex()
        .size_full()
        .bg(theme.sidebar)
        .border_t_1()
        .border_color(theme.sidebar_border)
        .text_size(FONT_SIZE)
        .child(
            h_flex()
                .h(px(32.))
                .flex_none()
                .px_3()
                .gap_3()
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .children(bar),
        )
        .child(content)
}

/// The rows of `list`, with a scrollbar.
pub fn list(list: UniformList, scroll: &UniformListScrollHandle) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .child(list.size_full().track_scroll(scroll))
        .vertical_scrollbar(scroll)
        .into_any_element()
}

/// The text in place of the rows.
pub fn note(text: impl Into<SharedString>, theme: &Theme) -> AnyElement {
    div()
        .p_4()
        .text_color(theme.muted_foreground)
        .child(text.into())
        .into_any_element()
}

/// A group of a file: the arrow of a group that collapses, the file icon, the name, the folder and the count in grey.
pub fn group(
    arrow: Option<AnyElement>,
    name: SharedString,
    folder: SharedString,
    count: usize,
    theme: &Theme,
) -> Div {
    h_flex()
        .gap_1()
        .children(arrow)
        .child(
            Icon::new(IconName::File)
                .size_4()
                .flex_none()
                .text_color(theme.muted_foreground),
        )
        .child(div().flex_none().child(name))
        .when(!folder.is_empty(), |group| {
            group.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(folder),
            )
        })
        .child(
            div()
                .flex_none()
                .text_color(theme.muted_foreground)
                .child(navigate::number(count)),
        )
}

/// One row. The whole width takes clicks, as in JetBrains IDEs, and the selected row has the colour of the selection.
/// The content keeps its own padding, for example the indent of a row in a group.
pub fn row(ix: usize, content: Div, selected: bool, focused: bool, theme: &Theme) -> Stateful<Div> {
    let frame = div().size_full().px_2().rounded(px(4.));
    let frame = frame.when(selected, |frame| {
        frame.bg(if focused {
            theme.selection
        } else {
            theme.sidebar_accent
        })
    });
    (div().id(ix).w_full().h(ROW_HEIGHT).px_1()).child(frame.child(content.size_full()))
}
