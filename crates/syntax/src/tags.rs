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

/// The most bytes after the caret that `>` reads to count the tags. If the JSX goes on further, nothing happens.
const READ: usize = 65_536;

/// The most `{…}` in each other that the reader goes into. It keeps the stack small.
const DEPTH: usize = 64;

/// The most bytes that the reader reads again after a `<` in code that starts no element. Without a limit, broken
/// elements in each other take exponential time.
const AGAIN: usize = 262_144;

/// For `>` typed at `offset`: the name of the open tag that it ends, if the tag is new. The name is empty for `<>`.
/// `<` after a name or `)` is a comparison or type arguments, as in an error of `let a: Array<Foo`. The tree reads
/// the tag before the caret. After the caret the tree has an error, so a count in the text decides whether the tag
/// is new.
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
    if name.contains(char::is_whitespace) {
        return None;
    }
    let ancestors = ancestors(children[at], snapshot)?;
    is_new(snapshot, offset, &name, ancestors)?.then_some(name)
}

/// The open tags around the tag that starts with the token `lt` whose closing tags do not come before it. A closing
/// tag closes the open tag of its name, so an open tag without a closing tag in a closed element does not count. The
/// walk stops at the first node of code: the JSX of the component starts there.
fn ancestors(lt: Node, snapshot: &Snapshot) -> Option<usize> {
    let name = |tag: Node| {
        tag.child_by_field_name("name")
            .map(|name| snapshot.text(name.byte_range()))
    };
    let mut count = 0;
    // The names of the closing tags that wait for their open tags, the nearest last.
    let mut closed = Vec::new();
    let mut node = lt;
    while let Some(parent) = node.parent() {
        let mut read = 0;
        for child in before(parent, node.start_byte(), SCAN) {
            read += 1;
            match child.kind() {
                "jsx_closing_element" => closed.push(name(child)),
                "jsx_opening_element" => match closed.last() {
                    None => count += 1,
                    Some(last) if *last == name(child) => {
                        closed.pop();
                    }
                    Some(_) => {}
                },
                // The tree can pair tags of two names. The closing tag then closes an earlier tag of its name.
                "jsx_element" => {
                    let open = child.child_by_field_name("open_tag");
                    if let Some(close) = child.child_by_field_name("close_tag")
                        && open.and_then(name) != name(close)
                    {
                        closed.push(name(close));
                    }
                }
                "jsx_self_closing_element"
                | "jsx_text"
                | "jsx_expression"
                | "html_character_reference"
                | "comment" => {}
                _ if child.is_missing() => {}
                _ => return Some(count),
            }
        }
        if read == SCAN {
            return None;
        }
        if !(parent.is_error() || parent.kind().starts_with("jsx_")) {
            return Some(count);
        }
        node = parent;
    }
    Some(count)
}

/// Whether the tag that `>` at `offset` ends is new: its own closing tag does not come after it. `ancestors` counts
/// the open tags around it. The closing tags without an open tag after the caret close the tag, if it is old, and
/// then its ancestors. The first one with another name shows a new tag. Else the tag is old if they are more than
/// the ancestors, as in `<div>` in `<div>`.
fn is_new(snapshot: &Snapshot, offset: usize, name: &str, ancestors: usize) -> Option<bool> {
    let end = snapshot.clip(offset.saturating_add(READ));
    let text = snapshot.text(offset..end);
    let mut reader = Reader {
        text: text.as_bytes(),
        at: 0,
        cut: end < snapshot.len(),
        depth: 0,
        again: 0,
    };
    // `>` in a tag that goes on, as `<div| id="a">`, does not end it.
    if reader.attributes().is_some() {
        return None;
    }
    reader.at = 0;
    reader.depth = 0;
    let (mut level, mut closers) = (0usize, 0);
    loop {
        match reader.item()? {
            Item::Open => level += 1,
            Item::SelfClosing => {}
            Item::Close(_) if level > 0 => level -= 1,
            Item::Close(close) => {
                if closers == 0 && close != name.as_bytes() {
                    return Some(true);
                }
                closers += 1;
                if closers > ancestors {
                    return Some(false);
                }
            }
            Item::End => return Some(true),
        }
    }
}

/// A reader of JSX in the text after the caret. It reads the tags, and leaves out strings, comments and the code in
/// `{…}`. Its functions give `None` if it is not sure. If the text ended, or a limit stops the read, they also put
/// `at` at the end, so that no function reads the text again.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    /// Whether the text stops before the end of the file.
    cut: bool,
    depth: usize,
    /// The bytes read again, for [`AGAIN`].
    again: usize,
}

enum Item<'a> {
    Open,
    SelfClosing,
    Close(&'a [u8]),
    /// The JSX ends: code comes, or the file ends.
    End,
}

impl<'a> Reader<'a> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.text.get(self.at + ahead).copied()
    }

    fn skip(&mut self, count: usize) {
        self.at = (self.at + count).min(self.text.len());
    }

    /// Stops the read for the whole answer.
    fn stop<T>(&mut self) -> Option<T> {
        self.at = self.text.len();
        None
    }

    fn stopped(&self) -> bool {
        self.at == self.text.len()
    }

    /// The next item among the children of a tag. Text has no `}` and no `>`, so they start code.
    fn item(&mut self) -> Option<Item<'a>> {
        while let Some(byte) = self.peek(0) {
            match byte {
                b'{' => self.code()?,
                b'}' | b'>' => return Some(Item::End),
                b'<' => return self.tag(),
                _ => self.at += 1,
            }
        }
        (!self.cut).then_some(Item::End)
    }

    /// The tag at `<`. A `<` that starts no tag is a comparison in the code after the JSX.
    fn tag(&mut self) -> Option<Item<'a>> {
        self.at += 1;
        if self.peek(0) == Some(b'/') {
            self.at += 1;
            self.spaces();
            let name = self.name();
            self.spaces();
            if self.peek(0) != Some(b'>') {
                return None;
            }
            self.at += 1;
            return Some(Item::Close(name));
        }
        if self.name().is_empty() && self.peek(0) != Some(b'>') {
            return Some(Item::End);
        }
        self.attributes()
    }

    /// The attributes of a tag and its end. Something else gives `None`.
    fn attributes(&mut self) -> Option<Item<'a>> {
        loop {
            self.spaces();
            match self.peek(0)? {
                b'>' => {
                    self.at += 1;
                    return Some(Item::Open);
                }
                b'/' if self.peek(1) == Some(b'>') => {
                    self.at += 2;
                    return Some(Item::SelfClosing);
                }
                b'{' => self.code()?,
                // A string of JSX has no escapes and can go over lines.
                quote @ (b'"' | b'\'') => {
                    let Some(length) = self.text[self.at + 1..]
                        .iter()
                        .position(|&byte| byte == quote)
                    else {
                        return self.stop();
                    };
                    self.skip(length + 2);
                }
                b'=' => self.at += 1,
                _ => {
                    if self.name().is_empty() {
                        return None;
                    }
                }
            }
        }
    }

    fn spaces(&mut self) {
        while self.peek(0).is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    /// The name of a tag or of an attribute, as `div`, `Foo.Bar`, `svg:rect` or `aria-label`.
    fn name(&mut self) -> &'a [u8] {
        let start = self.at;
        while self.peek(0).is_some_and(|byte| {
            byte.is_ascii_alphanumeric()
                || byte >= 0x80
                || matches!(byte, b'_' | b'$' | b'-' | b'.' | b':')
        }) {
            self.at += 1;
        }
        &self.text[start..self.at]
    }

    /// The code in `{…}`, from `{` to after its `}`. A quote or a brace in a `//` comment is rare, so these comments
    /// are read as code.
    fn code(&mut self) -> Option<()> {
        self.depth += 1;
        if self.depth > DEPTH {
            return self.stop();
        }
        self.at += 1;
        loop {
            match self.peek(0)? {
                b'}' => {
                    self.at += 1;
                    self.depth -= 1;
                    return Some(());
                }
                b'{' => self.code()?,
                quote @ (b'"' | b'\'') => self.string(quote),
                b'`' => self.template()?,
                b'/' if self.peek(1) == Some(b'*') => {
                    let Some(length) = self.text[self.at + 2..]
                        .windows(2)
                        .position(|pair| pair == b"*/")
                    else {
                        return self.stop();
                    };
                    self.skip(length + 4);
                }
                // If it is no element, `<` is a comparison, and the text after it is code again.
                b'<' if starts_element(&self.text[..self.at]) => {
                    let (at, depth) = (self.at, self.depth);
                    if self.element().is_none() {
                        self.again += self.at - at;
                        if self.stopped() || self.again > AGAIN {
                            return self.stop();
                        }
                        (self.at, self.depth) = (at + 1, depth);
                    }
                }
                _ => self.at += 1,
            }
        }
    }

    /// A string of code. It ends at its quote or at the end of the line.
    fn string(&mut self, quote: u8) {
        self.at += 1;
        while let Some(byte) = self.peek(0) {
            self.at += 1;
            match byte {
                b'\\' => self.skip(1),
                b'\n' => return,
                _ if byte == quote => return,
                _ => {}
            }
        }
    }

    /// A template string. The brackets in its `${…}` are in pairs, so they need no count.
    fn template(&mut self) -> Option<()> {
        self.at += 1;
        loop {
            match self.peek(0)? {
                b'`' => {
                    self.at += 1;
                    return Some(());
                }
                b'\\' => self.skip(2),
                _ => self.at += 1,
            }
        }
    }

    /// An element in code, as in `{list.map((x) => <li>{x}</li>)}`.
    fn element(&mut self) -> Option<()> {
        let mut level = 0usize;
        loop {
            let item = if level == 0 { self.tag() } else { self.item() };
            match item? {
                Item::Open => level += 1,
                Item::SelfClosing if level == 0 => return Some(()),
                Item::SelfClosing => {}
                Item::Close(_) => {
                    level = level.checked_sub(1)?;
                    if level == 0 {
                        return Some(());
                    }
                }
                Item::End => return None,
            }
        }
    }
}

/// Whether `<` in code after these bytes starts an element: they end with a token that starts an expression.
fn starts_element(before: &[u8]) -> bool {
    let before = before.trim_ascii_end();
    let word = before
        .iter()
        .rposition(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_' && *byte != b'$')
        .map_or(before, |at| &before[at + 1..]);
    matches!(word, b"return" | b"yield" | b"default")
        || before
            .last()
            .is_some_and(|byte| b"([{,=:?&|!>".contains(byte))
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
        || matches!(before.kind(), "jsx_text" | "html_character_reference")
        || matches!(before.kind(), ">" | "/>" | "}")
            && before
                .parent()
                .is_some_and(|parent| parent.kind().starts_with("jsx_"))
}
