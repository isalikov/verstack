//! Verstack is always dark, with the theme One Dark Pro: `docs/specs/theme.md`.

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Hsla, WindowAppearance, rgb};

const FILE: &str = include_str!("../../../assets/themes/one-dark-pro.json");
const NAME: &str = "One Dark Pro";

/// Makes One Dark Pro the theme of the kit. The parts that macOS draws, such as the title bar and the questions,
/// become dark too, and nothing follows the mode of macOS.
pub fn init(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    registry
        .load_themes_from_str(FILE)
        .expect("the theme is a part of the program");
    let theme = registry.themes()[NAME].clone();
    Theme::global_mut(cx).dark_theme = theme;
    // Applies the dark theme again, also if the mode is dark already.
    Theme::change(ThemeMode::Dark, None, cx);
    cx.set_window_appearance(Some(WindowAppearance::Dark));
}

/// Behind the bracket at the caret and its match: `editorBracketMatch.background` of One Dark Pro. The theme format
/// of the kit has no key for it.
pub fn matching_bracket() -> Hsla {
    rgb(0x515a6b).into()
}
