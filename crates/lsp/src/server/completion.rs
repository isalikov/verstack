//! Completion and Parameter Info: the answers of the server in our types. Sections 2 and 5 of
//! `docs/specs/completion.md`.

use std::{ops::Range, sync::Arc};

use gen_lsp_types::{
    ActiveParameter, CompletionItemKind as Kind, CompletionItemTag, CompletionItemTextEdit,
    CompletionResponse, InsertTextFormat, InsertTextMode, ParameterInformationLabel, Position,
    SignatureHelp, TextEdit,
};
use verstack_language::{CompletionItem, CompletionKind, Signature, Token, Unavailable};
use verstack_text::{Snapshot, Version};

use super::questions::{Conversion, Converted, Texts};
use crate::sync;

/// The command of rust-analyzer that asks the client for Parameter Info after an accept.
pub(super) const PARAMETER_HINTS: &str = "rust-analyzer.triggerParameterHints";

/// What a resolve needs: the item as the server gave it, and where it came from.
pub(super) struct Resolvable {
    pub(super) generation: u64,
    /// The version of the answer that gave the item. After one ask again for "content modified" it is the version
    /// of the second question; the two are the same, because an edit makes the answer `Outdated`.
    pub(super) version: Version,
    pub(super) item: gen_lsp_types::CompletionItem,
    /// The edit of the item itself. A more edit that overlaps it cannot be placed.
    pub(super) main: Range<usize>,
}

/// A completion answer. Null while the server loads means "not yet".
pub(super) fn items(
    answer: Option<CompletionResponse>,
    texts: &Texts,
) -> Conversion<Vec<CompletionItem>> {
    let (items, complete) = match answer {
        None if !texts.loaded => return Err(Unavailable::NotReady),
        None => (Vec::new(), true),
        Some(CompletionResponse::CompletionItemList(items)) => (items, true),
        Some(CompletionResponse::CompletionList(list)) => (list.items, !list.is_incomplete),
    };
    let found = items.len();
    let value: Vec<_> = (items.into_iter())
        .filter_map(|item| self::item(item, texts))
        .collect();
    Ok(Converted {
        count: value.len(),
        dropped: found - value.len(),
        complete,
        value,
    })
}

/// `None`: the item has no edit range, or one that LSP does not allow, or a more edit that cannot be placed. An
/// item without its import looks right and is wrong, so the whole item goes.
fn item(item: gen_lsp_types::CompletionItem, texts: &Texts) -> Option<CompletionItem> {
    let (new_text, insert, replace) = match item.text_edit.as_ref()? {
        CompletionItemTextEdit::TextEdit(edit) => (&edit.new_text, edit.range, None),
        CompletionItemTextEdit::InsertReplaceEdit(edit) => {
            (&edit.new_text, edit.insert, Some(edit.replace))
        }
    };
    // LSP: each range is on one line and holds the asked place, and the insert range starts the replace range.
    let one_line = |range: gen_lsp_types::Range| range.start.line == range.end.line;
    if !one_line(insert) || !replace.is_none_or(one_line) {
        return None;
    }
    let insert = self::range(texts, insert)?;
    let replace = match replace {
        Some(range) => Some(self::range(texts, range)?),
        None => None,
    };
    let main = insert.start..replace.as_ref().map_or(insert.end, |range| range.end);
    let holds = (insert.start..=insert.end).contains(&texts.offset);
    if !holds
        || replace
            .as_ref()
            .is_some_and(|range| range.start != insert.start)
    {
        return None;
    }
    let edits = more_edits(item.additional_text_edits.as_deref(), &main, texts)?;
    let (mut text, mut stops) = match item.insert_text_format {
        Some(InsertTextFormat::Snippet) => snippet(new_text),
        _ => (new_text.clone(), Vec::new()),
    };
    // We declare "adjust indentation" as the default mode.
    if item.insert_text_mode != Some(InsertTextMode::AsIs) {
        indent(&mut text, &mut stops, &texts.asked, insert.start);
    }
    let kind = match item.kind {
        Some(Kind::Function | Kind::Constructor) => CompletionKind::Function,
        Some(Kind::Method) => CompletionKind::Method,
        Some(Kind::Field | Kind::Property) => CompletionKind::Field,
        Some(Kind::Variable) => CompletionKind::Variable,
        Some(Kind::Constant) => CompletionKind::Constant,
        Some(Kind::Struct | Kind::Class) => CompletionKind::Struct,
        Some(Kind::Enum) => CompletionKind::Enum,
        Some(Kind::EnumMember) => CompletionKind::EnumMember,
        Some(Kind::Interface) => CompletionKind::Trait,
        Some(Kind::TypeParameter) => CompletionKind::TypeParameter,
        Some(Kind::Module) => CompletionKind::Module,
        Some(Kind::Keyword) => CompletionKind::Keyword,
        Some(Kind::Snippet) => CompletionKind::Snippet,
        _ => CompletionKind::Other,
    };
    let details = item.label_details.as_ref();
    Some(CompletionItem {
        label: item.label.clone(),
        label_detail: details.and_then(|details| details.detail.clone()),
        description: (details.and_then(|details| details.description.clone()))
            .or_else(|| item.detail.clone()),
        kind,
        deprecated: (item.tags.iter().flatten()).any(|tag| *tag == CompletionItemTag::Deprecated),
        sort_text: item.sort_text.clone(),
        filter_text: item.filter_text.clone(),
        text,
        stops,
        insert,
        replace,
        edits,
        parameter_info: (item.command.as_ref())
            .is_some_and(|command| command.command == PARAMETER_HINTS),
        // Without data, a resolve gives the item back unchanged.
        token: item.data.is_some().then(|| {
            Token(Arc::new(Resolvable {
                generation: texts.generation,
                version: texts.asked.version(),
                item,
                main,
            }))
        }),
    })
}

/// The answer of a resolve: all more edits of the item.
pub(super) fn resolved(
    answer: gen_lsp_types::CompletionItem,
    main: &Range<usize>,
    texts: &Texts,
) -> Conversion<Vec<(Range<usize>, String)>> {
    let edits =
        more_edits(answer.additional_text_edits.as_deref(), main, texts).ok_or_else(|| {
            Unavailable::Failed("The server gave an import that does not fit the text.".into())
        })?;
    Ok(Converted {
        count: edits.len(),
        value: edits,
        dropped: 0,
        complete: true,
    })
}

/// Sorted edits that do not overlap each other or `main`. `None` if that is not possible.
fn more_edits(
    edits: Option<&[TextEdit]>,
    main: &Range<usize>,
    texts: &Texts,
) -> Option<Vec<(Range<usize>, String)>> {
    let mut edits = (edits.unwrap_or_default().iter())
        .map(|edit| Some((range(texts, edit.range)?, edit.new_text.clone())))
        .collect::<Option<Vec<_>>>()?;
    edits.sort_by_key(|(range, _)| range.start);
    let overlaps = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    let apart = (edits.windows(2)).all(|pair| pair[0].0.end <= pair[1].0.start)
        && edits.iter().all(|(range, _)| !overlaps(range, main));
    apart.then_some(edits)
}

/// A range of the server in the asked document, if each end is a place in it: not after the end of a line or of
/// the text, and not inside a character.
fn range(texts: &Texts, range: gen_lsp_types::Range) -> Option<Range<usize>> {
    let place = |position: Position| {
        let offset = sync::offset(&texts.asked, position, texts.encoding);
        (sync::position(&texts.asked, offset, texts.encoding) == position).then_some(offset)
    };
    let (start, end) = (place(range.start)?, place(range.end)?);
    (start <= end).then_some(start..end)
}

/// LSP's mode "adjust indentation": each line break of the text gets the indent of the line at `at`.
fn indent(text: &mut String, stops: &mut [Range<usize>], snapshot: &Snapshot, at: usize) {
    let line = snapshot.text(snapshot.line_range(snapshot.point(at).line));
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    if indent.is_empty() || !text.contains('\n') {
        return;
    }
    let breaks: Vec<usize> = text.match_indices('\n').map(|(at, _)| at).collect();
    let moved = |offset: usize| offset + indent.len() * breaks.partition_point(|&at| at < offset);
    for stop in stops {
        *stop = moved(stop.start)..moved(stop.end);
    }
    *text = text.replace('\n', &format!("\n{indent}"));
}

/// The text of a snippet without its marks, and its stops in the order `$1`, `$2`, …, `$0`. A placeholder keeps its
/// text, a choice gives its first value, and a variable gives its default or nothing. A mark without its end is
/// text. One pass, with no part of the input read twice, and no recursion: a server cannot make it slow or fill the
/// stack of the reader thread.
pub(super) fn snippet(source: &str) -> (String, Vec<Range<usize>>) {
    let mut snippet = Snippet {
        text: String::with_capacity(source.len()),
        stops: Vec::new(),
        open: Vec::new(),
        // The end of each transform. The `/` before a transform stops each escape that comes before it.
        last_close: (source.rmatch_indices('}').map(|(at, _)| at)).find(|&at| {
            let escapes = source[..at]
                .bytes()
                .rev()
                .take_while(|&b| b == b'\\')
                .count();
            escapes % 2 == 0
        }),
    };
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        if c == '\\' && rest[1..].starts_with(['$', '}', '\\']) {
            snippet.text.push_str(&rest[1..2]);
            rest = &rest[2..];
        } else if c == '}'
            && let Some(placeholder) = snippet.open.pop()
        {
            if let Some(number) = placeholder.number {
                let range = placeholder.start..snippet.text.len();
                snippet.stops.push((number, range));
            }
            rest = &rest[1..];
        } else if c == '$'
            && let Some(after) = snippet.mark(rest, source.len())
        {
            rest = after;
        } else {
            snippet.text.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    let Snippet {
        mut text,
        mut stops,
        open,
        ..
    } = snippet;
    // The openers without an end go back into the text.
    if !open.is_empty() {
        let mut whole = String::with_capacity(source.len());
        let mut from = 0;
        // For each opener: the first stop that it holds, and the length of all openers up to it.
        let mut added = Vec::with_capacity(open.len());
        for placeholder in &open {
            whole.push_str(&text[from..placeholder.start]);
            whole.push_str(placeholder.opener);
            from = placeholder.start;
            added.push((placeholder.stops, whole.len() - from));
        }
        whole.push_str(&text[from..]);
        text = whole;
        for (index, (_, range)) in stops.iter_mut().enumerate() {
            let shift = match added.partition_point(|&(first, _)| first <= index) {
                0 => 0,
                count => added[count - 1].1,
            };
            *range = range.start + shift..range.end + shift;
        }
    }
    // The stable sort keeps the first of two stops with one number.
    stops.sort_by_key(|(number, _)| number.checked_sub(1).unwrap_or(u32::MAX));
    stops.dedup_by_key(|(number, _)| *number);
    (text, stops.into_iter().map(|(_, range)| range).collect())
}

struct Snippet<'a> {
    text: String,
    stops: Vec<(u32, Range<usize>)>,
    /// The placeholders and defaults that are not closed yet, the inner one last.
    open: Vec<Open<'a>>,
    last_close: Option<usize>,
}

struct Open<'a> {
    /// `None`: the default of a variable.
    number: Option<u32>,
    /// Where its text starts.
    start: usize,
    /// For example `${1:`.
    opener: &'a str,
    /// The number of stops before it.
    stops: usize,
}

impl<'a> Snippet<'a> {
    /// Reads the mark at the `$` that starts `at`, and gives the input after it. `None`: no mark, so the `$` is
    /// text. `length` is the length of the whole input.
    fn mark(&mut self, at: &'a str, length: usize) -> Option<&'a str> {
        let start = self.text.len();
        let after = &at[1..];
        if let Some((number, rest)) = int(after) {
            self.stops.push((number, start..start));
            return Some(rest);
        }
        if let Some(rest) = var(after) {
            return Some(rest);
        }
        let body = after.strip_prefix('{')?;
        let (number, rest) = match int(body) {
            Some((number, rest)) => (Some(number), rest),
            None => (None, var(body)?),
        };
        if let Some(rest) = rest.strip_prefix('}') {
            if let Some(number) = number {
                self.stops.push((number, start..start));
            }
            return Some(rest);
        }
        if let Some(rest) = rest.strip_prefix(':') {
            self.open.push(Open {
                number,
                start,
                opener: &at[..at.len() - rest.len()],
                stops: self.stops.len(),
            });
            return Some(rest);
        }
        if let (Some(number), Some(rest)) = (number, rest.strip_prefix('|')) {
            let (first, rest) = choice(rest)?;
            let rest = rest.strip_prefix('}')?;
            self.text.push_str(&first);
            self.stops.push((number, start..self.text.len()));
            return Some(rest);
        }
        // A transform `${name/regex/format/options}` gives nothing. Without a `}` after it, no search starts.
        let open = length - rest.len();
        if number.is_some() || !rest.starts_with('/') || self.last_close.is_none_or(|at| at < open)
        {
            return None;
        }
        let mut escaped = false;
        for (at, c) in rest.char_indices() {
            match c {
                '}' if !escaped => return Some(&rest[at + 1..]),
                '\\' => escaped = !escaped,
                _ => escaped = false,
            }
        }
        None
    }
}

/// The number of a stop, and the text after it.
fn int(text: &str) -> Option<(u32, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    Some((text[..digits].parse().ok()?, &text[digits..]))
}

/// The text after the name of a variable.
fn var(text: &str) -> Option<&str> {
    let first = text.bytes().next()?;
    let length = text
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    (first.is_ascii_alphabetic() || first == b'_').then(|| &text[length..])
}

/// The first value of a choice `one,two|}`, and the text after the `|`.
fn choice(text: &str) -> Option<(String, &str)> {
    let mut first = None;
    let mut value = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => {
                let (_, next) = chars.next()?;
                value.push(next);
            }
            ',' | '|' => {
                first.get_or_insert_with(|| value.clone());
                if c == '|' {
                    return Some((first?, &text[at + 1..]));
                }
                value.clear();
            }
            c => value.push(c),
        }
    }
    None
}

/// A Parameter Info answer. Null while the server loads means "not yet".
pub(super) fn signature(
    answer: Option<SignatureHelp>,
    texts: &Texts,
) -> Conversion<Option<Signature>> {
    if answer.is_none() && !texts.loaded {
        return Err(Unavailable::NotReady);
    }
    let value = answer.and_then(|help| {
        let index = help.active_signature.unwrap_or(0) as usize;
        let mut signatures = help.signatures;
        let signature = if index < signatures.len() {
            signatures.swap_remove(index)
        } else {
            signatures.into_iter().next()?
        };
        let mut end = 0;
        let parameters: Vec<_> = (signature.parameters.iter().flatten())
            .map(|parameter| {
                let range = label_range(&signature.label, &parameter.label, end);
                end = range.end;
                range
            })
            .collect();
        // LSP: 0 if the server says nothing; null is no current parameter.
        let active = match signature.active_parameter.or(help.active_parameter) {
            Some(ActiveParameter::Int(index)) => Some(index as usize),
            Some(ActiveParameter::Null) => None,
            None => Some(0),
        };
        Some(Signature {
            active: active.filter(|&index| index < parameters.len()),
            label: signature.label,
            parameters,
        })
    });
    Ok(Converted {
        count: value.is_some().into(),
        value,
        dropped: 0,
        complete: true,
    })
}

/// The byte range of a parameter in the label. Offsets in a label count UTF-16 units, also when positions count
/// bytes. A parameter that is not found gets an empty range at `from`, so nothing is marked.
fn label_range(label: &str, parameter: &ParameterInformationLabel, from: usize) -> Range<usize> {
    let byte = |units: u32| {
        let mut count = 0;
        for (at, c) in label.char_indices() {
            if count == units as usize {
                return Some(at);
            }
            count += c.len_utf16();
        }
        (count == units as usize).then_some(label.len())
    };
    let found = match parameter {
        ParameterInformationLabel::Tuple((start, end)) => byte(*start).zip(byte(*end)),
        ParameterInformationLabel::String(text) => {
            (label[from..].find(text.as_str())).map(|at| (from + at, from + at + text.len()))
        }
    };
    match found {
        Some((start, end)) if start <= end => start..end,
        _ => from..from,
    }
}

#[cfg(test)]
#[expect(
    clippy::single_range_in_vec_init,
    reason = "a list of stops can have one stop"
)]
mod tests {
    use serde_json::{Value, json};
    use verstack_text::Document;

    use super::*;
    use crate::sync::Encoding;

    // Guards against snippet marks in the code, the caret at a wrong stop, and lines of an item without indent.
    #[test]
    fn a_snippet_becomes_plain_text_with_its_stops() {
        let plain = |source| snippet(source);
        assert_eq!(plain("deposit($0)"), ("deposit()".into(), vec![8..8]));
        assert_eq!(
            plain("Some(${1:()})$0"),
            ("Some(())".into(), vec![5..7, 8..8])
        );
        assert_eq!(
            plain("f(${2:b}, ${1:a})"),
            ("f(b, a)".into(), vec![5..6, 2..3])
        );
        assert_eq!(plain("${1:a${2:b}c}"), ("abc".into(), vec![0..3, 1..2]));
        let marks = "${1|one,two|} \\$x \\} ${TM_X:def}${TM_Y} $ {";
        assert_eq!(plain(marks), ("one $x } def $ {".into(), vec![0..3]));
        // A mark without its end is text, and its closed inner marks stay. Such marks once took exponential time.
        assert_eq!(plain("${1:a${2:b}"), ("${1:ab".into(), vec![5..6]));
        let open = "${1:".repeat(40);
        assert_eq!(plain(&open), (open.clone(), Vec::new()));
        // `.match` after `acc.` in a body with an indent of four spaces.
        let snapshot = Document::new("fn f() {\n    acc.\n}\n").snapshot();
        let (mut text, mut stops) = plain("match acc {\n    $0\n}");
        indent(&mut text, &mut stops, &snapshot, 13);
        assert_eq!(
            (text.as_str(), stops),
            ("match acc {\n        \n    }", vec![20..20])
        );
    }

    fn range(line: u32, start: u32, end: u32) -> Value {
        json!({ "start": { "line": line, "character": start }, "end": { "line": line, "character": end } })
    }

    // Guards against UTF-16 columns read as bytes, an item whose import cannot be placed, an item that does not
    // hold the caret, and a lost Parameter Info after the accept.
    #[test]
    fn an_item_keeps_only_ranges_that_fit_the_text() {
        // The caret is after `dep` in `depxyz`: byte 29, UTF-16 column 20.
        let snapshot = Document::new("use a;\nfn größe() { acc.depxyz }\n").snapshot();
        let texts = Texts::test(Encoding::Utf16, &snapshot, 29);
        let item = |edit: Value, more: Value| {
            json!({
                "label": "deposit(…)", "kind": 2, "filterText": "deposit", "insertTextFormat": 2,
                "textEdit": edit, "additionalTextEdits": more, "data": {},
                "command": { "title": "triggerParameterHints", "command": PARAMETER_HINTS },
            })
        };
        let edit = json!({ "newText": "deposit($0)", "insert": range(1, 17, 20), "replace": range(1, 17, 23) });
        let import = |range, text| json!({ "range": range, "newText": text });
        let answer = json!({ "isIncomplete": true, "items": [
            item(edit.clone(), json!([import(range(0, 0, 6), "use a::{b};")])),
            item(edit.clone(), json!([import(range(0, 0, 6), "x"), import(range(0, 4, 5), "y")])),
            item(edit, json!([import(range(0, 0, 9), "x")])),
            item(json!({ "newText": "x", "range": range(1, 0, 2) }), json!([])),
        ]});
        let converted = items(serde_json::from_value(answer).unwrap(), &texts).unwrap();
        assert_eq!(converted.dropped, 3);
        assert!(!converted.complete);
        let item = &converted.value[0];
        assert_eq!(
            (item.insert.clone(), item.replace.clone()),
            (26..29, Some(26..32))
        );
        assert_eq!(
            (item.text.as_str(), item.stops.clone()),
            ("deposit()", vec![8..8])
        );
        assert_eq!(item.edits, vec![(0..6, "use a::{b};".into())]);
        assert!(item.parameter_info && item.token.is_some());
    }

    // Guards against a mark on a wrong part of a label with names that are not ASCII, and a mark after the last
    // parameter.
    #[test]
    fn parameter_ranges_count_utf16_units_of_the_label() {
        let snapshot = Document::new("").snapshot();
        let texts = Texts::test(Encoding::Utf8, &snapshot, 0);
        let label = "fn größe(&self, ä: u8, b: i32)";
        let ask = |active: u32| {
            let parameters =
                json!([{ "label": [9, 14] }, { "label": [16, 21] }, { "label": "b: i32" }]);
            let help = json!({ "signatures": [{ "label": label, "parameters": parameters }], "activeParameter": active });
            signature(serde_json::from_value(help).unwrap(), &texts)
                .unwrap()
                .value
                .unwrap()
        };
        let found = ask(1);
        assert_eq!(&label[found.parameters[1].clone()], "ä: u8");
        assert_eq!(&label[found.parameters[2].clone()], "b: i32");
        assert_eq!(found.active, Some(1));
        assert_eq!(ask(3).active, None, "after the last parameter");
    }
}
