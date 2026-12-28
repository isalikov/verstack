//! The text of open documents for the server: URIs, positions and changes. Section 4 of
//! `docs/specs/language-server.md`.

use std::{os::unix::ffi::OsStrExt, path::Path};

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
    use std::mem;

    use proptest::prelude::*;
    use verstack_text::{Document, Edit, StepId};

    use super::*;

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

    proptest! {
        #[test]
        fn changes_give_the_text_of_the_document(
            start in texts(),
            mut transactions in transactions(),
            held in proptest::collection::vec(any::<bool>(), 6),
            limit in 0..20usize,
            utf16 in any::<bool>(),
            with_cr in any::<bool>(),
        ) {
            let encoding = if utf16 { Encoding::Utf16 } else { Encoding::Utf8 };
            // Without `\r` the changes have positions, and only these find a wrong order or column.
            let start = if with_cr { start } else { start.replace('\r', "") };
            if !with_cr {
                transactions.iter_mut().flatten().for_each(|(_, _, text)| *text = text.replace('\r', ""));
            }
            let mut document = Document::new(&start);
            let mut server = start.clone();
            let mut cr = server.contains('\r');
            // Held transactions wait and go with the next one that is not held, or at the end.
            let mut waiting = Vec::new();
            for (i, raw) in transactions.iter().enumerate() {
                let before = document.snapshot();
                let text = before.text(0..before.len()).into_owned();
                let patch = document.apply(edits(&text, raw), StepId::new(), None);
                let after = document.snapshot();
                waiting.push(Text::Patch(Edited { before, patch, after: after.clone(), reload: false }));
                if held[i] && i + 1 < transactions.len() {
                    continue;
                }
                for change in changes(&mem::take(&mut waiting), encoding, &mut cr, limit) {
                    apply(&mut server, &change, encoding);
                }
                prop_assert_eq!(&server, &after.text(0..after.len()));
            }
        }
    }
}
