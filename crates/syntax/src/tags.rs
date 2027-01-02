//! The tags of JSX, HTML and XML for the keys of section 5 of `docs/specs/languages-2.md` and
//! `docs/specs/languages-3.md`: the tag that `>` or `</` closes, and the open tag whose children hold a place. The
//! tree is the one before the key, and it often has an error there. If it does not show the tag for sure, the
//! functions give nothing: a closing tag at a wrong place costs more than a missing one.

use std::borrow::Cow;

use tree_sitter::{Node, Tree};
use verstack_text::Snapshot;

use crate::{
    Language,
    highlight::is_wide,
    select,
    tokens::{SCAN, before, last_token},
};

/// Where the tags are: in the code of JavaScript and TSX, or in a document of HTML or XML.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    Jsx,
    Html,
    Xml,
}

use Dialect::{Html, Jsx, Xml};

pub(crate) fn dialect(language: Language) -> Option<Dialect> {
    match language {
        Language::JavaScript | Language::Tsx => Some(Jsx),
        Language::Html => Some(Html),
        Language::Xml => Some(Xml),
        _ => None,
    }
}

impl Dialect {
    fn is_element(self, kind: &str) -> bool {
        match self {
            Jsx => kind == "jsx_element",
            Html => matches!(kind, "element" | "script_element" | "style_element"),
            Xml => kind == "element",
        }
    }

    fn is_open(self, kind: &str) -> bool {
        matches!(
            (self, kind),
            (Jsx, "jsx_opening_element") | (Html, "start_tag") | (Xml, "STag")
        )
    }

    fn is_close(self, kind: &str) -> bool {
        matches!(
            (self, kind),
            (Jsx, "jsx_closing_element") | (Html, "end_tag") | (Xml, "ETag")
        )
    }

    fn is_self_closing(self, kind: &str) -> bool {
        matches!(
            (self, kind),
            (Jsx, "jsx_self_closing_element") | (Html, "self_closing_tag") | (Xml, "EmptyElemTag")
        )
    }

    /// The children of an element that are no tags and no elements.
    fn is_child(self, kind: &str) -> bool {
        match self {
            Jsx => matches!(
                kind,
                "jsx_text" | "jsx_expression" | "html_character_reference"
            ),
            // A closing tag without an open tag closes nothing.
            Html => matches!(
                kind,
                "text" | "entity" | "comment" | "doctype" | "erroneous_end_tag"
            ),
            Xml => matches!(
                kind,
                "content"
                    | "CharData"
                    | "Comment"
                    | "CDSect"
                    | "PI"
                    | "EntityRef"
                    | "CharRef"
                    | "prolog"
                    | "XMLDecl"
                    | "doctypedecl"
                    | "StyleSheetPI"
                    | "XmlModelPI"
            ),
        }
    }

    /// The parts of a tag between its name and its end.
    fn is_attribute(self, kind: &str) -> bool {
        matches!(
            (self, kind),
            (Jsx, "jsx_attribute" | "jsx_expression") | (Html, "attribute") | (Xml, "Attribute")
        )
    }

    fn is_name(self, kind: &str) -> bool {
        match self {
            Jsx => matches!(
                kind,
                "identifier" | "member_expression" | "nested_identifier" | "jsx_namespace_name"
            ),
            Html => kind == "tag_name",
            Xml => kind == "Name",
        }
    }

    /// The nodes between a token of a tag and the tag.
    fn is_part(self, kind: &str) -> bool {
        match self {
            Jsx => matches!(
                kind,
                "string"
                    | "jsx_attribute"
                    | "jsx_expression"
                    | "member_expression"
                    | "nested_identifier"
                    | "jsx_namespace_name"
            ),
            Html => matches!(kind, "attribute" | "quoted_attribute_value"),
            Xml => matches!(kind, "Attribute" | "AttValue"),
        }
    }

    /// HTML compares the names of tags without case.
    fn same(self, a: &[u8], b: &[u8]) -> bool {
        match self {
            Html => a.eq_ignore_ascii_case(b),
            _ => a == b,
        }
    }
}

/// The elements of HTML that have no closing tag and no children.
const VOID: [&str; 13] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// The elements of HTML whose end the standard allows to leave out. The count after the caret closes such an element
/// at the next one of its name at its level, or at the end of its parent.
const OPTIONAL_END: [&str; 19] = [
    "html", "head", "body", "li", "dt", "dd", "p", "rt", "rp", "optgroup", "option", "colgroup",
    "caption", "thead", "tbody", "tfoot", "tr", "td", "th",
];

fn is_one_of(list: &[&str], name: &[u8]) -> bool {
    list.iter()
        .any(|item| item.as_bytes().eq_ignore_ascii_case(name))
}

/// The name of an opening or closing tag.
fn name_of(tag: Node) -> Option<Node> {
    tag.child_by_field_name("name").or_else(|| {
        tag.named_child(0)
            .filter(|name| matches!(name.kind(), "tag_name" | "Name"))
    })
}

fn name_text<'s>(tag: Node, snapshot: &'s Snapshot) -> Option<Cow<'s, str>> {
    name_of(tag).map(|name| snapshot.text(name.byte_range()))
}

/// Whether `tag` is the opening tag of a void element of HTML.
fn is_void(tag: Node, snapshot: &Snapshot, dialect: Dialect) -> bool {
    dialect == Html
        && name_text(tag, snapshot).is_some_and(|name| is_one_of(&VOID, name.as_bytes()))
}

/// The opening and the closing tag of an element. The HTML and XML grammars have no fields for them.
fn tags_of(element: Node, dialect: Dialect) -> (Option<Node>, Option<Node>) {
    if dialect == Jsx {
        return (
            element.child_by_field_name("open_tag"),
            element.child_by_field_name("close_tag"),
        );
    }
    let open = element.child(0).filter(|tag| dialect.is_open(tag.kind()));
    let close = (element.child_count().checked_sub(1))
        .and_then(|last| element.child(last))
        .filter(|tag| dialect.is_close(tag.kind()));
    (open, close)
}

/// Whether the last token of `tag` is missing: the person has not typed its end yet.
fn is_unfinished(tag: Node) -> bool {
    (tag.child_count().checked_sub(1))
        .and_then(|last| tag.child(last))
        .is_some_and(|last| last.is_missing())
}

/// The open tag whose children hold `offset`, and whether its element has a closing tag. In an error node the
/// nearest open tag before `offset` counts, if no closing tag of the error node closes it. A wide error node is not
/// read: a step back in it reads all children before. `path` is the one of [`select::path`] for the character
/// before `offset`.
pub(crate) fn open_tag<'t>(
    path: &[Node<'t>],
    offset: usize,
    snapshot: &Snapshot,
    dialect: Dialect,
) -> Option<(Node<'t>, bool)> {
    for &node in path.iter().rev() {
        if dialect.is_element(node.kind()) {
            let (open, close) = tags_of(node, dialect);
            if let Some(open) = open
                && open.end_byte() <= offset
                && close.is_none_or(|close| offset <= close.start_byte())
                && !(dialect != Jsx && is_unfinished(open))
                && !is_void(open, snapshot, dialect)
            {
                return Some((open, close.is_some()));
            }
        } else if node.is_error()
            && !is_wide(node)
            && let Some(open) = unclosed(node, offset, snapshot, dialect)
        {
            return Some((open, false));
        }
    }
    None
}

/// The last open tag among the children of the error `node` before `offset` that no closing tag closes. Only tags
/// and their children can be between them: in JSX the tree does not show a tag in code for sure.
fn unclosed<'t>(
    node: Node<'t>,
    offset: usize,
    snapshot: &Snapshot,
    dialect: Dialect,
) -> Option<Node<'t>> {
    let mut depth = 0usize;
    for child in before(node, offset, SCAN) {
        let kind = child.kind();
        if dialect.is_close(kind) {
            depth += 1;
        } else if dialect.is_open(kind) {
            if is_void(child, snapshot, dialect) {
                continue;
            }
            match depth.checked_sub(1) {
                None => return Some(child),
                Some(less) => depth = less,
            }
        } else if !(dialect.is_element(kind)
            || dialect.is_self_closing(kind)
            || dialect.is_child(kind))
        {
            return None;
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

/// For `>` typed at `offset`: the name of the open tag that it ends, if the tag is new. The name is empty for `<>`
/// of JSX. In JSX, `<` after a name or `)` is a comparison or type arguments, as in an error of `let a: Array<Foo`.
/// A void element of HTML gets nothing. The tree reads the tag before the caret. After the caret the tree has an
/// error, so a count in the text decides whether the tag is new.
pub(crate) fn tag_to_close(
    tree: &Tree,
    snapshot: &Snapshot,
    offset: usize,
    dialect: Dialect,
) -> Option<String> {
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
            || dialect.is_open(parent.kind())
            || dialect.is_self_closing(parent.kind())
        {
            break parent;
        }
        if !dialect.is_part(parent.kind()) {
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
        while dialect.is_attribute(children[at].kind()) {
            at = at.checked_sub(1)?;
        }
        if !dialect.is_name(children[at].kind()) {
            return None;
        }
        name = Some(children[at]);
        at = at.checked_sub(1)?;
    }
    if children[at].kind() != "<" || dialect == Jsx && !starts_tag(leaf_before(tag, &children, at))
    {
        return None;
    }
    let name = name.map_or_else(String::new, |name| {
        snapshot.text(name.byte_range()).into_owned()
    });
    // The tree also reads `(<node: Element` as a name with a namespace.
    if name.contains(char::is_whitespace)
        || dialect != Jsx && name.is_empty()
        || dialect == Html && is_one_of(&VOID, name.as_bytes())
    {
        return None;
    }
    let ancestors = ancestors(children[at], snapshot, dialect)?;
    is_new(snapshot, offset, &name, ancestors, dialect)?.then_some(name)
}

/// The open tags around the tag that starts with the token `lt` whose closing tags do not come before it. A closing
/// tag closes the open tag of its name, so an open tag without a closing tag in a closed element does not count. In
/// JSX the walk stops at the first node of code: the JSX of the component starts there. In HTML and XML another node
/// makes it not sure.
fn ancestors(lt: Node, snapshot: &Snapshot, dialect: Dialect) -> Option<usize> {
    let name = |tag: Node| name_text(tag, snapshot);
    let same = |a: &Option<Cow<str>>, b: &Option<Cow<str>>| match (a, b) {
        (Some(a), Some(b)) => dialect.same(a.as_bytes(), b.as_bytes()),
        _ => a.is_none() && b.is_none(),
    };
    let mut count = 0;
    // The names of the closing tags that wait for their open tags, the nearest last.
    let mut closed = Vec::new();
    let mut node = lt;
    while let Some(parent) = node.parent() {
        let mut read = 0;
        for child in before(parent, node.start_byte(), SCAN) {
            read += 1;
            let kind = child.kind();
            if dialect.is_close(kind) {
                closed.push(name(child));
            } else if dialect.is_open(kind) {
                if is_void(child, snapshot, dialect) {
                    continue;
                }
                match closed.last() {
                    None => count += 1,
                    Some(last) if same(last, &name(child)) => {
                        closed.pop();
                    }
                    Some(_) => {}
                }
            } else if dialect.is_element(kind) {
                // The tree can pair tags of two names. The closing tag then closes an earlier tag of its name.
                let (open, close) = tags_of(child, dialect);
                if let Some(close) = close
                    && !same(&open.and_then(name), &name(close))
                {
                    closed.push(name(close));
                }
            } else if !(dialect.is_self_closing(kind)
                || dialect.is_child(kind)
                || kind == "comment"
                || child.is_missing())
            {
                return (dialect == Jsx).then_some(count);
            }
        }
        if read == SCAN {
            return None;
        }
        if dialect == Jsx && !(parent.is_error() || parent.kind().starts_with("jsx_")) {
            return Some(count);
        }
        node = parent;
    }
    Some(count)
}

/// Whether the tag `name` that `>` at `offset` ends is new: its own closing tag does not come after it. `ancestors`
/// counts the open tags around it. The closing tags without an open tag after the caret close the tag, if it is old,
/// and then its ancestors. The first one with another name shows a new tag. Else the tag is old if they are more than
/// the ancestors, as in `<div>` in `<div>`.
fn is_new(
    snapshot: &Snapshot,
    offset: usize,
    name: &str,
    ancestors: usize,
    dialect: Dialect,
) -> Option<bool> {
    let end = snapshot.clip(offset.saturating_add(READ));
    let text = snapshot.text(offset..end);
    let mut reader = Reader {
        text: text.as_bytes(),
        at: 0,
        cut: end < snapshot.len(),
        depth: 0,
        again: 0,
        dialect,
    };
    // `>` in a tag that goes on, as `<div| id="a">`, does not end it.
    if reader.attributes(b"").is_some() {
        return None;
    }
    reader.at = 0;
    reader.depth = 0;
    // The open tags after the caret, the last at the end.
    let mut open: Vec<&[u8]> = Vec::new();
    let mut closers = 0;
    let optional = |tag: &[u8]| dialect == Html && is_one_of(&OPTIONAL_END, tag);
    loop {
        match reader.item()? {
            Item::Open(tag) => {
                if optional(tag) && open.last().is_some_and(|last| dialect.same(last, tag)) {
                    open.pop();
                }
                open.push(tag);
            }
            Item::SelfClosing => {}
            Item::Close(close) => {
                while let Some(last) = open.last()
                    && !dialect.same(last, close)
                    && optional(last)
                {
                    open.pop();
                }
                if open.pop().is_some() {
                    continue;
                }
                if closers == 0 && !dialect.same(close, name.as_bytes()) {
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

/// A reader of the tags in the text after the caret. In JSX it leaves out strings, comments and the code in `{…}`.
/// In HTML and XML it leaves out comments, declarations, processing instructions, CDATA, attribute values and the
/// text of `<script>` and `<style>`. Its functions give `None` if it is not sure. If the text ended, or a limit
/// stops the read, they also put `at` at the end, so that no function reads the text again.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    /// Whether the text stops before the end of the file.
    cut: bool,
    depth: usize,
    /// The bytes read again, for [`AGAIN`].
    again: usize,
    dialect: Dialect,
}

enum Item<'a> {
    /// An open tag with its name.
    Open(&'a [u8]),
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

    /// The next item among the children of a tag. In JSX, text has no `}` and no `>`, so they start code.
    fn item(&mut self) -> Option<Item<'a>> {
        if self.dialect != Jsx {
            return self.markup_item();
        }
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
        let name = self.name();
        if name.is_empty() && self.peek(0) != Some(b'>') {
            return Some(Item::End);
        }
        self.attributes(name)
    }

    /// The attributes of the tag `name` and its end. Something else gives `None`.
    fn attributes(&mut self, name: &'a [u8]) -> Option<Item<'a>> {
        if self.dialect != Jsx {
            return self.markup_attributes(name);
        }
        loop {
            self.spaces();
            match self.peek(0)? {
                b'>' => {
                    self.at += 1;
                    return Some(Item::Open(name));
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
                Item::Open(_) => level += 1,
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

impl<'a> Reader<'a> {
    /// The next tag of HTML or XML. Text and `>` in it are only text.
    fn markup_item(&mut self) -> Option<Item<'a>> {
        while let Some(length) = self.text[self.at..].iter().position(|&byte| byte == b'<') {
            self.at += length;
            if let Some(item) = self.markup_tag()? {
                return Some(item);
            }
        }
        self.at = self.text.len();
        (!self.cut).then_some(Item::End)
    }

    /// The tag at `<`. Inside `None` for a comment, a declaration, a processing instruction, CDATA, and in HTML for a
    /// `<` that is text, as in `a < b`.
    fn markup_tag(&mut self) -> Option<Option<Item<'a>>> {
        let html = self.dialect == Html;
        let skips: [(&[u8], &[u8]); 4] = [
            (b"<!--", b"-->"),
            (b"<![CDATA[", b"]]>"),
            // HTML reads `<?` as a comment that ends at `>`.
            (b"<?", if html { b">" } else { b"?>" }),
            (b"<!", b">"),
        ];
        let rest = &self.text[self.at..];
        for (start, end) in skips {
            if rest.starts_with(start) {
                return match find(&rest[start.len()..], end) {
                    Some(length) => {
                        self.skip(start.len() + length + end.len());
                        Some(None)
                    }
                    None => self.stop(),
                };
            }
        }
        self.at += 1;
        let close = self.peek(0) == Some(b'/');
        self.at += usize::from(close);
        let name = self.markup_name();
        if name.is_empty() {
            return html.then_some(None);
        }
        if close {
            self.spaces();
            if self.peek(0) != Some(b'>') {
                return None;
            }
            self.at += 1;
            return Some(Some(Item::Close(name)));
        }
        let item = self.markup_attributes(name)?;
        if html && matches!(item, Item::Open(_)) {
            if is_one_of(&VOID, name) {
                return Some(Some(Item::SelfClosing));
            }
            // Its text ends at its closing tag, which comes next.
            if is_one_of(&["script", "style"], name) {
                let end = (self.text[self.at..].windows(name.len() + 2))
                    .position(|w| w.starts_with(b"</") && w[2..].eq_ignore_ascii_case(name));
                match end {
                    Some(length) => self.at += length,
                    None => return self.stop(),
                }
            }
        }
        Some(Some(item))
    }

    /// A name of a tag of HTML or XML. An HTML tag starts with a letter; an XML one also with `_`, `:` or a character
    /// that is not ASCII.
    fn markup_name(&mut self) -> &'a [u8] {
        let starts = |byte: u8| {
            byte.is_ascii_alphabetic()
                || self.dialect == Xml && (byte >= 0x80 || b"_:".contains(&byte))
        };
        if !self.peek(0).is_some_and(starts) {
            return &[];
        }
        let start = self.at;
        while self
            .peek(0)
            .is_some_and(|byte| !byte.is_ascii_whitespace() && !b"/<>\"'=".contains(&byte))
        {
            self.at += 1;
        }
        &self.text[start..self.at]
    }

    /// The attributes of the tag `name` of HTML or XML and its end. A value can be without quotes in HTML. A `<`
    /// gives `None`: the tag has no end.
    fn markup_attributes(&mut self, name: &'a [u8]) -> Option<Item<'a>> {
        loop {
            match self.peek(0)? {
                b'>' => {
                    self.at += 1;
                    return Some(Item::Open(name));
                }
                b'/' if self.peek(1) == Some(b'>') => {
                    self.at += 2;
                    return Some(Item::SelfClosing);
                }
                quote @ (b'"' | b'\'') => match find(&self.text[self.at + 1..], &[quote]) {
                    Some(length) => self.skip(length + 2),
                    None => return self.stop(),
                },
                b'<' => return None,
                _ => self.at += 1,
            }
        }
    }
}

/// The offset of the first `needle` in `text`.
fn find(text: &[u8], needle: &[u8]) -> Option<usize> {
    text.windows(needle.len())
        .position(|window| window == needle)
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

/// For `/` typed at `offset` right after `<`: the open tag that the new closing tag closes, and its name. It must
/// have no closing tag yet. The `<` must be a token of its own in an error: else the tree reads it as the start of a
/// tag, as of `<text </div>` when a line `text` and a closing tag come after it.
pub(crate) fn tag_to_end<'t>(
    tree: &'t Tree,
    snapshot: &Snapshot,
    offset: usize,
    dialect: Dialect,
) -> Option<(Node<'t>, String)> {
    let lt =
        last_token(tree, 0..offset).filter(|lt| lt.kind() == "<" && lt.end_byte() == offset)?;
    if !lt.parent().is_some_and(|parent| parent.is_error()) {
        return None;
    }
    let at = lt.start_byte();
    let path = select::path(tree, &(at.saturating_sub(1)..at));
    let (open, closed) = open_tag(&path, at, snapshot, dialect)?;
    let name = name_text(open, snapshot).unwrap_or_default().into_owned();
    (!closed && !(dialect != Jsx && name.is_empty())).then_some((open, name))
}

/// For a closing tag that starts at `offset`: the start of the open tag of its element.
pub(crate) fn opening_of(tree: &Tree, offset: usize, dialect: Dialect) -> Option<usize> {
    let token = tree
        .root_node()
        .descendant_for_byte_range(offset, offset + 1)?;
    let close = token
        .parent()
        .filter(|close| dialect.is_close(close.kind()) && close.start_byte() == offset)?;
    let element = close
        .parent()
        .filter(|element| dialect.is_element(element.kind()))?;
    Some(tags_of(element, dialect).0?.start_byte())
}

/// Whether `offset` is in a tag of HTML or XML, a declaration or a processing instruction. There quotes pair, and
/// in the text between the tags they do not. A tag that the person types has a missing end, or its tokens are in an
/// error, as in `<p class=`.
pub(crate) fn in_tag(tree: &Tree, offset: usize) -> bool {
    let tags = [
        "start_tag",
        "end_tag",
        "self_closing_tag",
        "erroneous_end_tag",
        "doctype",
        "STag",
        "ETag",
        "EmptyElemTag",
        "XMLDecl",
        "PI",
        "StyleSheetPI",
        "XmlModelPI",
        "doctypedecl",
    ];
    let path = select::path(tree, &(offset.saturating_sub(1)..offset));
    let in_error = || {
        let error = path.iter().rev().find(|node| node.is_error())?;
        let last = before(*error, offset, SCAN)
            .find(|token| matches!(token.kind(), "<" | "</" | "<?" | "<!" | ">" | "/>" | "?>"))?;
        Some(!last.kind().ends_with('>'))
    };
    path.iter().any(|tag| {
        tags.contains(&tag.kind())
            && tag.start_byte() < offset
            && (offset < tag.end_byte() || is_unfinished(*tag))
    }) || in_error() == Some(true)
}

/// The language of the text of a `<script>` or `<style>` element of HTML, if `offset` is inside that text.
pub(crate) fn raw_text(tree: &Tree, offset: usize) -> Option<Language> {
    let text = tree.root_node().descendant_for_byte_range(offset, offset)?;
    if text.kind() != "raw_text" || !(text.start_byte() < offset && offset < text.end_byte()) {
        return None;
    }
    match text.parent()?.kind() {
        "script_element" => Some(Language::JavaScript),
        "style_element" => Some(Language::Css),
        _ => None,
    }
}

/// Whether an attribute name of HTML or XML without a value ends at `offset`. Then `=` there gets `""`. In XML an
/// attribute without a value is an error: a name after the name of the tag or after an attribute.
pub(crate) fn needs_value(tree: &Tree, offset: usize, dialect: Dialect) -> bool {
    let Some(name) = last_token(tree, 0..offset).filter(|name| name.end_byte() == offset) else {
        return false;
    };
    let Some(parent) = name.parent() else {
        return false;
    };
    match dialect {
        Jsx => false,
        Html => {
            name.kind() == "attribute_name"
                && parent.kind() == "attribute"
                && parent.child_count() == 1
        }
        Xml => {
            let before = name.prev_sibling().or_else(|| parent.prev_sibling());
            name.kind() == "Name"
                && parent.is_error()
                && before.is_some_and(|before| matches!(before.kind(), "Name" | "Attribute"))
        }
    }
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
