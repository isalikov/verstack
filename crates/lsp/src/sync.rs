//! The text of open documents for the server: URIs, positions and changes. Section 4 of
//! `docs/specs/language-server.md`.

use std::{
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

use gen_lsp_types::{
    Position, Range, TextDocumentContentChangeEvent, TextDocumentContentChangePartial,
    TextDocumentContentChangeWholeDocument,
};
use verstack_language::Edited;
use verstack_text::Snapshot;

/// More hunks than this in one `didChange` go as the full text. rust-analyzer needs about 70 µs for each change in
/// a file of 6.4 MB and answers nothing in that time: 20,000 changes take 1.4 s, the full text 0.01 s.
pub(crate) const MAX_HUNKS: usize = 1_000;

/// How the server counts a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    Utf8,
    Utf16,
}

/// A change of one document that waits for the server.
#[derive(Clone)]
pub(crate) enum Text {
    Patch(Edited),
    /// The whole text. The server takes it when we cannot be sure that a patch fits its text.
    Full(Snapshot),
}

impl Text {
    pub(crate) fn after(&self) -> &Snapshot {
        match self {
            Text::Patch(edited) => &edited.after,
            Text::Full(snapshot) => snapshot,
        }
    }
}

/// The `file` URI of an absolute path.
pub(crate) fn uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// The path of a `file` URI, the reverse of [`uri`]. It decodes each escape, also the ones that [`uri`] does not
/// make.
pub(crate) fn path(uri: &str) -> Option<PathBuf> {
    let encoded = uri.strip_prefix("file://")?.as_bytes();
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut i = 0;
    while i < encoded.len() {
        let escape = (encoded[i] == b'%')
            .then(|| encoded.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match escape {
            Some(byte) => {
                bytes.push(byte);
                i += 3;
            }
            None => {
                bytes.push(encoded[i]);
                i += 1;
            }
        }
    }
    Some(OsString::from_vec(bytes).into())
}

pub(crate) fn position(snapshot: &Snapshot, offset: usize, encoding: Encoding) -> Position {
    let point = snapshot.point(offset);
    let character = match encoding {
        Encoding::Utf8 => point.column,
        Encoding::Utf16 => {
            snapshot.utf16_offset(offset) - snapshot.utf16_offset(offset - point.column)
        }
    };
    Position {
        line: point.line as u32,
        character: character as u32,
    }
}

/// The reverse of [`position`]. Only `\n` ends a line, as in rust-analyzer. A place after the end of its line or of
/// the text goes to that end.
pub(crate) fn offset(snapshot: &Snapshot, position: Position, encoding: Encoding) -> usize {
    let line = position.line as usize;
    if line >= snapshot.line_count() {
        return snapshot.len();
    }
    let range = snapshot.line_range(line);
    let character = position.character as usize;
    let offset = match encoding {
        Encoding::Utf8 => snapshot.clip(range.start + character),
        Encoding::Utf16 => snapshot.offset_of_utf16(snapshot.utf16_offset(range.start) + character),
    };
    offset.min(range.end)
}

/// As [`offset`], but `None` for a place that is not in the text: after the end of its line or of the text, or
/// inside a character. A text that the server answers about must have each of its places.
pub(crate) fn exact_offset(
    snapshot: &Snapshot,
    position: Position,
    encoding: Encoding,
) -> Option<usize> {
    let at = offset(snapshot, position, encoding);
    (self::position(snapshot, at, encoding) == position).then_some(at)
}

pub(crate) fn hunks(texts: &[Text]) -> usize {
    (texts.iter())
        .map(|text| match text {
            Text::Patch(edited) => edited.patch.hunks.len(),
            Text::Full(_) => 0,
        })
        .sum()
}

/// The changes for one `didChange`: the texts in their order, or the full text after the last one if they have
/// more than `limit` hunks.
///
/// `cr` tells whether the document has a `\r`. Then it gets its full text, because a server counts a `\r` as a
/// line break, or removes it before `\n`, and the positions differ from ours. Once set, `cr` stays.
pub(crate) fn changes(
    texts: &[Text],
    encoding: Encoding,
    cr: &mut bool,
    limit: usize,
) -> Vec<TextDocumentContentChangeEvent> {
    match texts.last() {
        Some(last) if hunks(texts) > limit => vec![whole(last.after(), cr)],
        _ => (texts.iter())
            .flat_map(|text| text_changes(text, encoding, cr))
            .collect(),
    }
}

fn text_changes(
    text: &Text,
    encoding: Encoding,
    cr: &mut bool,
) -> Vec<TextDocumentContentChangeEvent> {
    let edited = match text {
        Text::Patch(edited) => edited,
        Text::Full(_) => return vec![whole(text.after(), cr)],
    };
    *cr = *cr
        || (edited.patch.hunks.iter()).any(|hunk| {
            edited
                .after
                .chunks(hunk.new.clone())
                .any(|chunk| chunk.contains('\r'))
        });
    if *cr {
        return vec![whole(&edited.after, cr)];
    }
    // From the last hunk to the first: the range of each comes from the text before, and a change never moves
    // the text before it.
    (edited.patch.hunks.iter().rev())
        .map(|hunk| {
            let range = Range {
                start: position(&edited.before, hunk.old.start, encoding),
                end: position(&edited.before, hunk.old.end, encoding),
            };
            partial(range, edited.after.text(hunk.new.clone()).into_owned())
        })
        .collect()
}

#[expect(deprecated, reason = "the struct has the field `range_length`")]
fn partial(range: Range, text: String) -> TextDocumentContentChangeEvent {
    TextDocumentContentChangePartial {
        range,
        range_length: None,
        text,
    }
    .into()
}

fn whole(snapshot: &Snapshot, cr: &mut bool) -> TextDocumentContentChangeEvent {
    let text = snapshot.text(0..snapshot.len()).into_owned();
    *cr = text.contains('\r');
    TextDocumentContentChangeWholeDocument { text }.into()
}

#[cfg(test)]
mod tests {
    use std::{mem, ops, sync::Arc, time::Instant};

    use proptest::prelude::*;
    use verstack_language::{Diagnostic, DiagnosticId, FileDiagnostics, Severity};
    use verstack_text::{Document, Edit, Point, StepId};

    use super::*;
    use crate::server::diagnostics::Doc;

    /// Applies a change by the rules of LSP: `\n`, `\r\n` and `\r` end a line.
    fn apply(text: &mut String, change: &TextDocumentContentChangeEvent, encoding: Encoding) {
        match change {
            TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(whole) => {
                text.clone_from(&whole.text);
            }
            TextDocumentContentChangeEvent::TextDocumentContentChangePartial(partial) => {
                let start = offset(text, partial.range.start, encoding);
                let end = offset(text, partial.range.end, encoding);
                text.replace_range(start..end, &partial.text);
            }
        }
    }

    fn offset(text: &str, position: Position, encoding: Encoding) -> usize {
        let bytes = text.as_bytes();
        let mut start = 0;
        for _ in 0..position.line {
            let end = (start..bytes.len())
                .find(|&i| bytes[i] == b'\n' || bytes[i] == b'\r')
                .expect("the line exists");
            start = end
                + if bytes[end..].starts_with(b"\r\n") {
                    2
                } else {
                    1
                };
        }
        let line_end = (start..bytes.len())
            .find(|&i| bytes[i] == b'\n' || bytes[i] == b'\r')
            .unwrap_or(bytes.len());
        let mut units = 0;
        for (i, c) in text[start..line_end].char_indices() {
            if units == position.character as usize {
                return start + i;
            }
            units += match encoding {
                Encoding::Utf8 => c.len_utf8(),
                Encoding::Utf16 => c.len_utf16(),
            };
        }
        assert_eq!(
            units, position.character as usize,
            "a column after the end of the line or in a character"
        );
        line_end
    }

    fn texts() -> impl Strategy<Value = String> {
        proptest::collection::vec(
            prop::sample::select(vec!["a", "я", "😀", " ", "\n", "\n\n", "\r", "\r\n", "ab"]),
            0..40,
        )
        .prop_map(|pieces| pieces.concat())
    }

    /// Positions as fractions of the length, and the new texts. The test turns them into edits that do not overlap.
    fn transactions() -> impl Strategy<Value = Vec<Vec<(f64, f64, String)>>> {
        let edit = (0.0..1.0f64, 0.0..1.0f64, texts());
        proptest::collection::vec(proptest::collection::vec(edit, 1..6), 1..6)
    }

    fn edits(text: &str, raw: &[(f64, f64, String)]) -> Vec<Edit> {
        let boundaries: Vec<usize> = (0..=text.len())
            .filter(|&i| text.is_char_boundary(i))
            .collect();
        let at = |f: f64| boundaries[((boundaries.len() - 1) as f64 * f) as usize];
        let mut points: Vec<(usize, usize, &str)> = raw
            .iter()
            .map(|(a, b, t)| (at(*a), at(*b), t.as_str()))
            .collect();
        points.sort();
        let mut edits = Vec::new();
        let mut end = 0;
        for (a, b, text) in points {
            let start = a.max(end);
            let stop = b.max(start);
            edits.push(Edit {
                range: start..stop,
                text: text.to_owned(),
            });
            end = stop;
        }
        edits
    }

    /// Two marks that no edit types. A problem goes from the first one to the end of the second one.
    fn with_marks(text: &str, (a, b): (f64, f64)) -> String {
        let boundaries: Vec<usize> = (0..=text.len())
            .filter(|&i| text.is_char_boundary(i))
            .collect();
        let at = |f: f64| boundaries[((boundaries.len() - 1) as f64 * f) as usize];
        let (first, second) = (at(a.min(b)), at(a.max(b)));
        format!(
            "{}«{}»{}",
            &text[..first],
            &text[first..second],
            &text[second..]
        )
    }

    /// The range of the marks, in bytes.
    fn marked(text: &str) -> Option<ops::Range<usize>> {
        Some(text.find('«')?..text.find('»')? + '»'.len_utf8())
    }

    /// A place as rust-analyzer gives it: only `\n` ends a line.
    fn point(text: &str, offset: usize, encoding: Encoding) -> Point {
        let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
        let column = &text[line_start..offset];
        Point {
            line: text[..offset].matches('\n').count(),
            column: match encoding {
                Encoding::Utf8 => column.len(),
                Encoding::Utf16 => column.encode_utf16().count(),
            },
        }
    }

    fn problem(range: ops::Range<Point>, severity: Severity) -> Diagnostic<Point> {
        Diagnostic {
            range,
            severity,
            unused: false,
            deprecated: false,
            message: "".into(),
            full_text: None,
            code: None,
            related: Arc::from([]),
            id: DiagnosticId(0),
        }
    }

    proptest! {
        /// The server gets the text of the document, and the places in its answers find the same text later.
        #[test]
        fn the_server_has_the_text_and_its_answers_find_their_place(
            start in texts(),
            mut transactions in transactions(),
            held in proptest::collection::vec(any::<bool>(), 6),
            limit in 0..20usize,
            utf16 in any::<bool>(),
            with_cr in any::<bool>(),
            marks in (0.0..1.0f64, 0.0..1.0f64),
            pull in 0..6usize,
        ) {
            let encoding = if utf16 { Encoding::Utf16 } else { Encoding::Utf8 };
            // Without `\r` the changes have positions, and only these find a wrong order or column.
            let start = if with_cr { start } else { start.replace('\r', "") };
            if !with_cr {
                transactions.iter_mut().flatten().for_each(|(_, _, text)| *text = text.replace('\r', ""));
            }
            let start = with_marks(&start, marks);
            let mut document = Document::new(&start);
            let mut doc = Doc::new(document.snapshot(), document.snapshot(), Instant::now());
            let mut server = start.clone();
            let mut sent = document.snapshot();
            let mut cr = server.contains('\r');
            let mut asked = None;
            // Held transactions wait and go with the next one that is not held, or at the end.
            let mut waiting = Vec::new();
            for (i, raw) in transactions.iter().enumerate() {
                let before = document.snapshot();
                let text = before.text(0..before.len()).into_owned();
                let patch = document.apply(edits(&text, raw), StepId::new(), None);
                let after = document.snapshot();
                let edited = Edited { before, patch, after: after.clone(), reload: false };
                doc.edit(&edited);
                waiting.push(Text::Patch(edited));
                if !held[i] || i + 1 == transactions.len() {
                    for change in changes(&mem::take(&mut waiting), encoding, &mut cr, limit) {
                        apply(&mut server, &change, encoding);
                    }
                    prop_assert_eq!(&server, &after.text(0..after.len()));
                    sent = after;
                }
                // A question here gets its answer after all edits.
                if i == pull && let Some(range) = marked(&server) {
                    let places = point(&server, range.start, encoding)..point(&server, range.end, encoding);
                    asked = Some((sent.clone(), places, server[range].to_owned()));
                }
            }
            let Some((sent, places, marked_text)) = asked else {
                return Ok(());
            };
            prop_assert!(doc.native_from(&sent, encoding, &[problem(places.clone(), Severity::Error)]));
            doc.cargo_from(&sent, encoding, &[problem(places.clone(), Severity::Warning)]);
            let FileDiagnostics::Open { items, .. } = doc.set(Path::new("/a.rs")) else {
                unreachable!("an open document");
            };
            let newest = document.snapshot();
            let newest = newest.text(0..newest.len());
            let native = items.iter().find(|item| item.severity == Severity::Error).expect("native");
            let cargo = items.iter().find(|item| item.severity == Severity::Warning);
            if let Some(range) = marked(&newest) {
                prop_assert_eq!(&native.range, &range);
            }
            // Rule 6.3.3: an edit in a cargo problem in one line removes it. Over many lines, it moves as a native one.
            match cargo {
                Some(cargo) if places.start.line == places.end.line => {
                    prop_assert_eq!(&newest[cargo.range.clone()], &marked_text);
                }
                Some(cargo) => prop_assert_eq!(&cargo.range, &native.range),
                None => {}
            }
        }
    }
}
