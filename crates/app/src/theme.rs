//! Verstack is always dark, with the theme One Dark Pro: `docs/specs/theme.md`.

use std::{collections::HashMap, sync::LazyLock};

use gpui_kit::base::TextViewDefaults;
use gpui_kit::base::text::CodeBlock;
use gpui_kit::component::{Icon, IconName, Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{
    App, FontStyle, FontWeight, HighlightStyle, Hsla, Styled as _, UnderlineStyle, WindowAppearance,
};
use verstack_editor::KindStyle;
use verstack_language::Severity;
use verstack_syntax::{Highlight, Language, Parser};
use verstack_text::Document;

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
    /// The usages of the name at the caret: section 6 of `docs/specs/navigation.md`.
    pub usage_read: Hsla,
    pub usage_write: Hsla,
    pub usage_border: Hsla,
    pub usage_read_mark: Hsla,
    pub usage_write_mark: Hsla,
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
        usage_read: color("usage_read.background"),
        usage_write: color("usage_write.background"),
        usage_border: color("usage.border"),
        usage_read_mark: color("usage_read.mark"),
        usage_write_mark: color("usage_write.mark"),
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
    // After the change of the theme, which installs the defaults of the kit again.
    let styles: HashMap<Highlight, HighlightStyle> = highlights(cx)
        .into_iter()
        .map(|(kind, style)| (kind, highlight_style(style)))
        .collect();
    TextViewDefaults::global(cx)
        .with_code_block_highlighter(move |block| rust_block(block, &styles))
        .install(cx);
}

/// Section 9 of diagnostics.md: Rust code blocks have the colours of the editor; other code blocks have none.
fn rust_block(
    block: &CodeBlock,
    styles: &HashMap<Highlight, HighlightStyle>,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    if !block
        .lang()
        .is_some_and(|lang| lang == "rust" || lang == "rs")
    {
        return Vec::new();
    }
    let code = block.code();
    let snapshot = Document::new(&code).snapshot();
    let Some(syntax) = Parser::new(Language::Rust).parse(&snapshot, &[]) else {
        return Vec::new();
    };
    (syntax.highlights(0..code.len()).into_iter())
        .filter_map(|(range, kind)| Some((range, *styles.get(&kind)?)))
        .collect()
}

fn highlight_style(style: KindStyle) -> HighlightStyle {
    HighlightStyle {
        color: Some(style.color),
        font_style: style.italic.then_some(FontStyle::Italic),
        font_weight: style.bold.then_some(FontWeight::BOLD),
        underline: style.underline.then(|| UnderlineStyle {
            thickness: gpui_kit::px(1.),
            color: Some(style.color),
            wavy: false,
        }),
        ..Default::default()
    }
}

pub fn colors() -> &'static Colors {
    &COLORS
}

/// The icon of a kind of problem, in its colour.
pub fn severity_icon(severity: Severity) -> Icon {
    let (icon, color) = match severity {
        Severity::Error => (IconName::CircleX, COLORS.error),
        Severity::Warning => (IconName::TriangleAlert, COLORS.warning),
        Severity::WeakWarning => (IconName::TriangleAlert, COLORS.weak_warning),
    };
    Icon::new(icon).size_4().flex_none().text_color(color)
}

/// The style of each kind of code: the editor, and the Rust code blocks of Quick Documentation.
pub fn highlights(cx: &App) -> HashMap<Highlight, KindStyle> {
    let theme = Theme::global(cx);
    let colors = colors();
    let syntax = |names: &[&str]| {
        let style = names.iter().find_map(|name| {
            let style = theme.highlight_theme.style(name)?;
            style.color.is_some().then_some(style)
        })?;
        Some(KindStyle {
            color: style.color?,
            italic: style.font_style == Some(FontStyle::Italic),
            bold: style
                .font_weight
                .is_some_and(|weight| weight >= FontWeight::SEMIBOLD),
            // The theme format has no underline, and One Dark Pro underlines only link URLs.
            underline: false,
        })
    };
    // The kinds of `docs/specs/theme.md`, section 3, and of `docs/specs/languages.md`, section 3, by the names of
    // the theme.
    let kinds: [(Highlight, &[&str]); 30] = [
        (Highlight::Keyword, &["keyword"]),
        (Highlight::String, &["string"]),
        (Highlight::Escape, &["string.escape"]),
        (Highlight::Number, &["number"]),
        (Highlight::Boolean, &["boolean", "constant"]),
        (Highlight::Comment, &["comment"]),
        (Highlight::DocComment, &["comment.doc", "comment"]),
        (Highlight::FunctionDeclaration, &["function"]),
        (Highlight::FunctionCall, &["function"]),
        (Highlight::Macro, &["preproc", "function"]),
        (Highlight::Type, &["type"]),
        (Highlight::TypeParameter, &["type"]),
        (Highlight::Module, &["type"]),
        (Highlight::Constant, &["constant"]),
        (Highlight::Variant, &["variant", "constant"]),
        (Highlight::Field, &["property"]),
        (Highlight::Parameter, &["variable"]),
        (Highlight::Variable, &["variable"]),
        (Highlight::Receiver, &["variable.special", "keyword"]),
        (Highlight::Lifetime, &["label", "keyword"]),
        (Highlight::Attribute, &["attribute"]),
        (Highlight::Operator, &["operator"]),
        (Highlight::Punctuation, &["punctuation"]),
        (Highlight::Heading, &["title"]),
        (Highlight::Emphasis, &["emphasis"]),
        (Highlight::Strong, &["emphasis.strong"]),
        (Highlight::LinkText, &["link_text"]),
        (Highlight::LinkUrl, &["link_uri"]),
        (Highlight::Code, &["text.literal"]),
        (Highlight::Marker, &["punctuation.special"]),
    ];
    kinds
        .into_iter()
        .filter_map(|(kind, names)| {
            let style = syntax(names)?;
            let underline = kind == Highlight::LinkUrl;
            Some((kind, KindStyle { underline, ..style }))
        })
        .chain([(
            Highlight::Quote,
            KindStyle {
                color: colors.quote,
                italic: false,
                bold: false,
                underline: false,
            },
        )])
        .collect()
}
