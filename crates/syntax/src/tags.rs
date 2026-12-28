//! The tags of JSX for the keys of `docs/specs/languages-2.md`, section 5: the tag that `>` or `</` closes, and the
//! open tag whose children hold a place. The tree is the one before the key, and it often has an error there. If it
//! does not show the tag for sure, the functions give nothing: a closing tag at a wrong place costs more than a
//! missing one.

use tree_sitter::{Node, Tree};
use verstack_text::Snapshot;

use crate::{
    highlight::is_wide,
    select,
    tokens::{SCAN, before, last_token},
};

/// The open tag whose children hold `offset`, and whether its element has a closing tag. In an error node the
/// nearest open tag before `offset` counts, if no closing tag of the error node closes it. A wide error node is not
/// read: a step back in it reads all children before. `path` is the one of [`select::path`] for the character
/// before `offset`.
pub(crate) fn open_tag<'t>(path: &[Node<'t>], offset: usize) -> Option<(Node<'t>, bool)> {
    for &node in path.iter().rev() {
        if node.kind() == "jsx_element" {
            let open = node.child_by_field_name("open_tag");
            let close = node.child_by_field_name("close_tag");
            if let Some(open) = open
                && open.end_byte() <= offset
                && close.is_none_or(|close| offset <= close.start_byte())
            {
                return Some((open, close.is_some()));
            }
        } else if node.is_error()
            && !is_wide(node)
            && let Some(open) = unclosed(node, offset)
        {
            return Some((open, false));
        }
    }
    None
}

/// The last open tag among the children of the error `node` before `offset` that no closing tag closes. Only JSX
/// can be between them: the tree does not show a tag in code for sure.
fn unclosed(node: Node<'_>, offset: usize) -> Option<Node<'_>> {
    let mut depth = 0usize;
    for child in before(node, offset, SCAN) {
        match child.kind() {
            "jsx_closing_element" => depth += 1,
            "jsx_opening_element" if depth == 0 => return Some(child),
            "jsx_opening_element" => depth -= 1,
            "jsx_element"
            | "jsx_self_closing_element"
            | "jsx_text"
            | "jsx_expression"
            | "html_character_reference" => {}
            _ => return None,
        }
    }
    None
}

/// For `>` typed at `offset`: the name of the open tag that it ends, if the tree shows a new tag. The name is empty
/// for `<>`. A tag that the tree puts in an element has its closing tag already, and `<` after a name or `)` is a
/// comparison or type arguments, as in an error of `let a: Array<Foo`. The tree can take the closing tag after the
/// caret into the new tag, as `<span </div>`: a closing tag of another name shows that the new tag has none.
pub(crate) fn tag_to_close(tree: &Tree, snapshot: &Snapshot, offset: usize) -> Option<String> {
    // The last token can go on after the caret, as a name that `>` splits. Only spaces can be between, and none in
    // `<>`.
    let last = last_token(tree, 0..offset).filter(|last| last.end_byte() <= offset)?;
    let between = snapshot.text(last.end_byte()..offset);
    if between.contains(|c| c != ' ' && c != '\t') || last.kind() == "<" && !between.is_empty() {
        return None;
    }
    // Up from the last token to the child of the tag: an attribute, the name, or `<`.
    let mut node = last;
    let tag = loop {
        let parent = node.parent()?;
        if parent.is_error()
            || matches!(
                parent.kind(),
                "jsx_self_closing_element" | "jsx_opening_element"
            )
        {
            break parent;
        }
        let parts = [
            "string",
            "jsx_attribute",
            "jsx_expression",
            "member_expression",
            "nested_identifier",
            "jsx_namespace_name",
        ];
        if !parts.contains(&parent.kind()) {
            return None;
        }
        node = parent;
    };
    // The caret must be after the part, not in a string.
    if node.end_byte() > offset || tag.child_count() as usize > SCAN {
        return None;
    }
    let mut cursor = tag.walk();
    let children: Vec<Node> = tag.children(&mut cursor).collect();
    let mut at = children.iter().position(|&child| child == node)?;
    // Only a missing `/>` can come after the new end of the tag, or the closing tag that the tree took in.
    let mut rest = children[at + 1..]
        .iter()
        .filter(|child| !child.is_missing());
    let closing = match rest.next() {
        None if tag.kind() != "jsx_opening_element" => None,
        Some(error) if error.is_error() && error.child(0).is_some_and(|lt| lt.kind() == "</") => {
            let gt = rest.find(|child| child.kind() == ">")?;
            Some(
                snapshot
                    .text(error.end_byte()..gt.start_byte())
                    .into_owned(),
            )
        }
        _ => return None,
    };
    let mut name = None;
    if children[at].kind() != "<" {
        while matches!(children[at].kind(), "jsx_attribute" | "jsx_expression") {
            at = at.checked_sub(1)?;
        }
        let names = [
            "identifier",
            "member_expression",
            "nested_identifier",
            "jsx_namespace_name",
        ];
        if !names.contains(&children[at].kind()) {
            return None;
        }
        name = Some(children[at]);
        at = at.checked_sub(1)?;
    }
    if children[at].kind() != "<" || !starts_tag(leaf_before(tag, &children, at)) {
        return None;
    }
    let name = name.map_or_else(String::new, |name| {
        snapshot.text(name.byte_range()).into_owned()
    });
    // The tree also reads `(<node: Element` as a name with a namespace.
    (!name.contains(char::is_whitespace) && closing.is_none_or(|closing| closing.trim() != name))
        .then_some(name)
}

/// For `/` typed at `offset` right after `<`: the open tag that the new closing tag closes. It must have no closing
/// tag yet. The `<` must be a token of its own in an error: else the tree reads it as the start of a tag, as of
/// `<text </div>` when a line `text` and a closing tag come after it.
pub(crate) fn tag_to_end(tree: &Tree, offset: usize) -> Option<Node<'_>> {
    let lt =
        last_token(tree, 0..offset).filter(|lt| lt.kind() == "<" && lt.end_byte() == offset)?;
    if !lt.parent().is_some_and(|parent| parent.is_error()) {
        return None;
    }
    let at = lt.start_byte();
    let (open, closed) = open_tag(&select::path(tree, &(at.saturating_sub(1)..at)), at)?;
    (!closed).then_some(open)
}

/// For a closing tag that starts at `offset`: the start of the open tag of its element.
pub(crate) fn opening_of(tree: &Tree, offset: usize) -> Option<usize> {
    let token = tree
        .root_node()
        .descendant_for_byte_range(offset, offset + 1)?;
    let close = token
        .parent()
        .filter(|close| close.kind() == "jsx_closing_element" && close.start_byte() == offset)?;
    let element = close
        .parent()
        .filter(|element| element.kind() == "jsx_element")?;
    Some(element.child_by_field_name("open_tag")?.start_byte())
}

/// The token before the child `at` of `parent`.
fn leaf_before<'t>(parent: Node<'t>, children: &[Node<'t>], at: usize) -> Option<Node<'t>> {
    let mut node = match at.checked_sub(1) {
        Some(before) => children[before],
        None => {
            let mut up = parent;
            loop {
                if let Some(before) = up.prev_sibling() {
                    break before;
                }
                up = up.parent()?;
            }
        }
    };
    while node.child_count() > 0 {
        node = node.child(node.child_count() - 1)?;
    }
    Some(node)
}

/// Whether `<` after this token starts a tag: the token starts an expression, or it ends a part of JSX before a
/// child.
fn starts_tag(before: Option<Node>) -> bool {
    let Some(before) = before else {
        return true;
    };
    let starts = [
        "(", "[", "{", ",", "=", ":", "?", "=>", "&&", "||", "??", "return", "yield", "default",
    ];
    starts.contains(&before.kind())
        || before.kind() == "jsx_text"
        || matches!(before.kind(), ">" | "/>" | "}")
            && before
                .parent()
                .is_some_and(|parent| parent.kind().starts_with("jsx_"))
}
