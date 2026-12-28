//! Verstack is always dark, with the theme One Dark Pro: `docs/specs/theme.md`.

use std::sync::LazyLock;

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Hsla, WindowAppearance};

const FILE: &str = include_str!("../../../assets/themes/one-dark-pro.json");
const NAME: &str = "One Dark Pro";

/// The editor colours that the theme format of the kit has no key for. They are in the object `verstack` of the
/// file, with the values of One Dark Pro where it has them. The kit reads the colours of problems only with its own
/// tree-sitter, which Verstack does not use.
pub struct Colors {
    pub matching_bracket: Hsla,
    pub find_match: Hsla,
    pub find_current: Hsla,
    pub find_current_border: Hsla,
    pub find_scope: Hsla,
    pub error: Hsla,
    pub warning: Hsla,
    pub weak_warning: Hsla,
    /// A Markdown block quote.
    pub quote: Hsla,
}

static COLORS: LazyLock<Colors> = LazyLock::new(|| {
    let file: serde_json::Value =
        serde_json::from_str(FILE).expect("the theme is a part of the program");
    let color = |key: &str| {
        serde_json::from_value(file["verstack"][key].clone())
            .unwrap_or_else(|error| panic!("the colour verstack.{key} of the theme: {error}"))
    };
    Colors {
        matching_bracket: color("matching_bracket.background"),
        find_match: color("find_match.background"),
        find_current: color("find_current.background"),
        find_current_border: color("find_current.border"),
        find_scope: color("find_scope.background"),
        error: color("error"),
        warning: color("warning"),
        weak_warning: color("weak_warning"),
        quote: color("quote"),
    }
});

/// Makes One Dark Pro the theme of the kit. The parts that macOS draws, such as the title bar and the questions,
/// become dark too, and nothing follows the mode of macOS.
pub fn init(cx: &mut App) {
    // A missing or wrong colour stops the program at start, not when it opens the first file.
    LazyLock::force(&COLORS);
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

pub fn colors() -> &'static Colors {
    &COLORS
}
