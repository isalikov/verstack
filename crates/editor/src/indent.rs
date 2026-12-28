//! The indent from the syntax: ⏎, paste and ⌫ in the whitespace of a line. Section 5 of `docs/specs/editing.md`, and
//! for other languages section 5 of `docs/specs/languages.md`. Each function needs a tree of the current text;
//! without one the rules of stage 1 apply.

use std::{borrow::Cow, ops::Range};

use verstack_syntax::{Context, Language, Syntax, Tokens};
use verstack_text::{Selections, Snapshot};

use crate::{
    columns::{TAB_WIDTH, width},
    commands::{Caret, Code, Replacement, Transaction, enter_at, range, replace},
    motion::{is_blank, leading_end},
};

/// The whitespace that the rules give to the existing `line`: the indent for a new line after the line above it.
/// `first` is the first character of the line after its whitespace.
pub(crate) fn line_indent(
    snapshot: &Snapshot,
    syntax: &Syntax,
    line: usize,
    first: Option<char>,
) -> String {
    let at = line
        .checked_sub(1)
        .map_or(0, |above| snapshot.line_range(above).end);
    syntax.indent(at, first)
}

/// ⏎ at each caret. In code the new line gets the indent from the syntax; in a string only a line break comes; in a
/// line comment the comment goes on. After a list item of YAML or Markdown a new item starts, and on an empty item
/// the marker goes.
pub(crate) fn enter(snapshot: &Snapshot, code: Code, selections: &Selections) -> Transaction {
    let (Some(syntax), Some(tokens)) = (code.syntax, code.tokens) else {
        return crate::commands::enter(snapshot, selections);
    };
    replace(selections, |selection| {
        let range = range(selection);
        let line = snapshot.line_range(snapshot.point(range.start).line);
        let end_line = snapshot.line_range(snapshot.point(range.end).line);
        // The whitespace after the caret goes away.
        let end = leading_end(snapshot, &(range.end..end_line.end), is_blank);
        let line_whitespace = || {
            let indent_end = leading_end(snapshot, &line, is_blank);
            snapshot.text(line.start..indent_end).into_owned()
        };
        let context = syntax.context(range.start);
        if let Some(replacement) = comment_line(
            snapshot,
            syntax,
            tokens,
            context,
            range.start..end,
            &line,
            end == end_line.end,
        ) {
            return replacement;
        }
        match context {
            // A YAML scalar goes on at the indent of its line: a line with less indent ends a block scalar.
            Context::String if code.language == Some(Language::Yaml) => {
                return Replacement::new(range, format!("\n{}", line_whitespace()));
            }
            Context::String => return Replacement::new(range, "\n"),
            Context::BlockComment => return enter_at(snapshot, selection),
            Context::LineComment(marker)
                if end < end_line.end || Some(marker) != tokens.line_comment =>
            {
                return Replacement::new(
                    range.start..end,
                    format!("\n{}{marker} ", line_whitespace()),
                );
            }
            _ => {}
        }
        if let Some(item) = syntax.item(range.start)
            && item.marker.end <= range.start
            && end == end_line.end
        {
            if leading_end(snapshot, &(item.marker.end..range.start), is_blank) == range.start {
                return Replacement::new(line.start..end, item.outer);
            }
            if let Some(next) = item.next {
                return Replacement::new(range.start..end, format!("\n{next}"));
            }
        }
        if code.language == Some(Language::Markdown) {
            return enter_at(snapshot, selection);
        }
        // In the indent the line keeps its indent, as in stage 1.
        if leading_end(snapshot, &(line.start..range.start), is_blank) == range.start {
            return enter_at(snapshot, selection);
        }
        let first = snapshot
            .chunk_at(end)
            .chars()
            .next()
            .filter(|_| end < end_line.end);
        // The closer of an opener on the caret line goes to a line of its own, as in `{|}` and `<div>|</div>`.
        let opener = match first {
            Some(')' | ']' | '}') => syntax.matching(end),
            Some('<') => syntax.opening_tag(end),
            _ => None,
        };
        if let Some(opener) = opener
            && line.contains(&opener)
        {
            let whitespace = line_whitespace();
            let unit = if whitespace.ends_with('\t') {
                "\t"
            } else {
                syntax.indent_unit()
            };
            let text = format!("\n{whitespace}{unit}\n{whitespace}");
            return Replacement {
                range: range.start..end,
                caret: Caret::InText(1 + whitespace.len() + unit.len()),
                text,
            };
        }
        Replacement::new(
            range.start..end,
            format!("\n{}", syntax.indent(range.start, first)),
        )
    })
}

/// ⏎ in a block comment of a language with block comments other than Rust, by `docs/specs/languages-2.md`,
/// section 5. On the line of `/*` the new line starts with ` * `, and on a line that starts with `*` it starts with
/// `* ` at the same column. If the comment has no end of its own and the caret is at the end of the line, the end
/// comes on the line below. `range` goes: the selection and the whitespace after it. `None`: the rule does not
/// apply.
fn comment_line(
    snapshot: &Snapshot,
    syntax: &Syntax,
    tokens: &Tokens,
    context: Context,
    range: Range<usize>,
    line: &Range<usize>,
    at_end: bool,
) -> Option<Replacement> {
    tokens.block_comment?;
    let code = leading_end(snapshot, &(line.start..range.start), is_blank);
    let whitespace = snapshot.text(line.start..code);
    let before = snapshot.text(code..range.start);
    if before.starts_with("/*") {
        let unclosed = at_end && syntax.comment_unclosed(code);
        if context != Context::BlockComment && !unclosed {
            return None;
        }
        let mut text = format!("\n{whitespace} * ");
        let caret = text.len();
        if unclosed {
            text.push_str(&format!("\n{whitespace} */"));
        }
        return Some(Replacement {
            range,
            text,
            caret: Caret::InText(caret),
        });
    }
    (context == Context::BlockComment && before.starts_with('*') && !before.starts_with("*/"))
        .then(|| Replacement::new(range, format!("\n{whitespace}* ")))
}

/// ⌫ at the end of a line of whitespace in code: back to the indent of the line, or, at that indent or left of
/// it, away with the line break before it. `None`: the rule does not apply.
pub(crate) fn backspace(snapshot: &Snapshot, syntax: &Syntax, caret: usize) -> Option<Replacement> {
    let number = snapshot.point(caret).line;
    let line = snapshot.line_range(number);
    if caret != line.end
        || leading_end(snapshot, &line, is_blank) != line.end
        || syntax.context(caret) != Context::Code
    {
        return None;
    }
    let indent = line_indent(snapshot, syntax, number, None);
    let whitespace = snapshot.text(line.clone());
    if width(&whitespace) > width(&indent) {
        return Some(Replacement::new(line, indent));
    }
    match number {
        0 if line.is_empty() => None,
        0 => Some(Replacement::new(line, "")),
        _ => Some(Replacement::new(line.start - 1..line.end, "")),
    }
}

/// Moves pasted whole lines to the indent of the place: the first line that is not blank gets the indent for a new
/// line at the start of `line`, and the other lines move by as many columns. Blank lines become empty. `text` ends
/// with a line break.
pub(crate) fn pasted<'a>(
    snapshot: &Snapshot,
    code: Code,
    line: usize,
    text: &'a str,
) -> Cow<'a, str> {
    // Where the indent is a part of the meaning, a paste keeps it.
    let Some(syntax) = code.syntax.filter(|_| !code.indent_means()) else {
        return Cow::Borrowed(text);
    };
    let body = text.strip_suffix('\n').unwrap_or(text);
    let Some(first) = body.split('\n').find_map(|line| {
        let code = line.trim_start_matches(is_blank);
        code.chars()
            .next()
            .map(|c| (&line[..line.len() - code.len()], c))
    }) else {
        return Cow::Borrowed(text);
    };
    let indent = line_indent(snapshot, syntax, line, Some(first.1));
    let shift = i64::from(width(&indent)) - i64::from(width(first.0));
    if shift == 0 {
        return Cow::Borrowed(text);
    }
    let tabs = indent.contains('\t');
    let mut moved = String::with_capacity(text.len() + indent.len());
    for line in text.split_inclusive('\n') {
        let code = line.trim_start_matches(is_blank);
        if code.trim_end_matches('\n').is_empty() {
            moved.push_str(&code[code.len() - usize::from(code.ends_with('\n'))..]);
            continue;
        }
        let columns = (i64::from(width(&line[..line.len() - code.len()])) + shift).max(0) as u32;
        if tabs {
            moved.extend(std::iter::repeat_n('\t', (columns / TAB_WIDTH) as usize));
            moved.extend(std::iter::repeat_n(' ', (columns % TAB_WIDTH) as usize));
        } else {
            moved.extend(std::iter::repeat_n(' ', columns as usize));
        }
        moved.push_str(code);
    }
    Cow::Owned(moved)
}
