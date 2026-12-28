//! The usages at the caret: section 6 of `docs/specs/navigation.md`.

use verstack_text::Document;

use super::edit;
use crate::editor::{Usage, usages::Usages};

/// The old ranges stay while the caret is in one, also at its end, and go when it leaves. On `fn` the ranges can
/// leave out the caret: they stay while it is at the place of the question. Kept ranges stay until an edit.
#[test]
fn usage_ranges_stay_go_or_drop() {
    let mut document = Document::new("let v = 1;\nv = v + 2;\n");
    let version = document.version();
    let usages = |at, kept| Usages {
        version,
        at,
        list: [(4..5, true), (11..12, true), (15..16, false)]
            .map(|(range, write)| Usage { range, write })
            .into(),
        kept,
        id: 1,
    };
    let shown = usages(4, false);
    for caret in [4, 5, 11, 16] {
        assert!(shown.stay(Some(caret), version), "{caret}");
    }
    for caret in [Some(3), Some(6), Some(13), None] {
        assert!(!shown.stay(caret, version), "{caret:?}");
    }
    assert!(usages(0, false).stay(Some(0), version));
    let kept = usages(4, true);
    assert!(kept.stay(Some(8), version) && kept.stay(None, version));
    edit(&mut document, 0..0, " ");
    assert!(!kept.stay(Some(5), document.version()));
    assert!(!shown.stay(Some(5), document.version()));
}
