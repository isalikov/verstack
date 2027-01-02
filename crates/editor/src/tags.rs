//! The closing tags of JSX, HTML and XML: section 5 of `docs/specs/languages-2.md` and `docs/specs/languages-3.md`.
//! `>` that ends a new open tag inserts its closing tag after the caret. `/` after `<` inserts the name of the
//! nearest open tag and `>`, and a person who types that name goes over it. In HTML and XML, `=` after an attribute
//! name inserts `""`. The last tree decides; without a current tree nothing happens.

use verstack_text::{Selection, Selections, Snapshot};

use crate::{
    commands::{Code, EditKind, Transaction, range},
    motion::{is_blank, leading_end, primary_index},
    pairs::{Edits, Remembered, Typed},
};

/// Types `c` at each caret if at least one caret closes a tag, adds the quotes of a value or goes over inserted text.
/// Each caret decides by its own place. `None` for other keys and places, and for a composition.
pub(crate) fn type_char(
    snapshot: &Snapshot,
    code: Code,
    remembered: &Remembered,
    selections: &Selections,
    c: char,
    composed: bool,
) -> Option<Typed> {
    let syntax = code.syntax.filter(|_| !composed)?;
    let mut edits = Edits::default();
    let mut list = Vec::new();
    let mut runs = Vec::new();
    let mut pairs = Vec::new();
    let mut acts = false;
    for selection in selections.all() {
        let range = range(selection);
        let at = range.start;
        let over =
            range.is_empty() && remembered.has_run(at) && snapshot.chunk_at(at).starts_with(c);
        let caret = if over {
            acts = true;
            edits.push(range, String::new()) + c.len_utf8()
        } else if range.is_empty() && c == '=' && syntax.needs_value(at) {
            acts = true;
            let start = edits.push(range, "=\"\"".to_owned());
            pairs.push((start + 1, start + 2));
            start + 2
        } else if let Some(name) = (range.is_empty() && c == '>')
            .then(|| syntax.tag_to_close(at))
            .flatten()
        {
            acts = true;
            edits.push(range, format!("></{name}>")) + 1
        } else if let Some((name, open)) = (range.is_empty()
            && c == '/'
            && at > 0
            && snapshot.clip(at - 1) == at - 1
            && snapshot.chunk_at(at - 1).starts_with('<')
            // A name after the caret makes the tag a closing tag.
            && !(snapshot.chunk_at(at).chars().next())
                .is_some_and(|next| next.is_alphanumeric() || matches!(next, '_' | '$')))
        .then(|| syntax.tag_to_end(at))
        .flatten()
        {
            acts = true;
            // On a line of its own the closing tag goes to the level of the open tag, as a typed `}` does.
            let line = snapshot.line_range(snapshot.point(at).line);
            let (start, whitespace) =
                if leading_end(snapshot, &(line.start..at), is_blank) == at - 1 {
                    let open_line = snapshot.line_range(snapshot.point(open).line);
                    let end = leading_end(snapshot, &open_line, is_blank);
                    (line.start, snapshot.text(open_line.start..end).into_owned())
                } else {
                    (at - 1, String::new())
                };
            let caret =
                edits.push(start..at, format!("{whitespace}</{name}>")) + whitespace.len() + 2;
            runs.push(caret..caret + name.len() + 1);
            caret
        } else {
            edits.push(range, c.to_string()) + c.len_utf8()
        };
        list.push(Selection {
            tail: caret,
            caret,
            goal: None,
        });
    }
    acts.then(|| Typed {
        transaction: Transaction {
            edits: edits.list,
            after: Selections::new(list, primary_index(selections)),
        },
        kind: EditKind::Typing,
        pairs,
        runs,
    })
}
