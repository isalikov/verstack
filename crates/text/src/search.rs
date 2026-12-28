//! Find and Replace in the text of one snapshot. The rules are in `docs/specs/editing.md`, sections 1.7 and 1.10.

use std::{
    fmt,
    ops::Range,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

use regex::{Regex, RegexBuilder};

/// What to find: the text of the find field and its three toggles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub regex: bool,
    pub match_case: bool,
    pub words: bool,
}

/// A query that is ready to search. A clone is cheap, and many threads can use one search at the same time.
///
/// Each function takes `text`, the whole text of one snapshot, so that its offsets are offsets of the snapshot.
/// [`Snapshot::text`](crate::Snapshot::text) copies the text if it is in many pieces: take it once for many calls.
/// The calls can take long in a large text. Call them from a background thread.
#[derive(Clone, Debug)]
pub struct Search {
    regex: Regex,
    /// Whether the replacement has the rules of Regex.
    groups: bool,
    /// Without Regex, Words checks the start and the end of a match here, and not in the pattern: a pattern with
    /// Unicode word boundaries is 30 times slower in Russian text.
    sides: (bool, bool),
}

/// The matches of a scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matches {
    /// Sorted. They do not overlap.
    pub ranges: Vec<Range<usize>>,
    /// The scope has more matches than the limit.
    pub more: bool,
}

/// The text that replaces a match. Make it with [`Search::replacement`].
#[derive(Clone, Debug)]
pub struct Replacement {
    parts: Vec<Part>,
    /// The search that finds the groups, if the parts have a group.
    regex: Option<Regex>,
}

#[derive(Clone, Debug)]
enum Part {
    Text(String),
    Group(usize),
}

/// Why a pattern or a replacement is wrong, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchError(String);

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SearchError {}

// The search runs on a background thread.
const _: () = {
    const fn send_and_sync<T: Send + Sync>() {}
    send_and_sync::<Search>();
    send_and_sync::<Replacement>();
};

impl Search {
    /// The error says why the pattern is wrong, in the words of the regex library.
    pub fn new(query: &Query) -> Result<Self, SearchError> {
        let build = |pattern: &str| {
            RegexBuilder::new(pattern)
                .case_insensitive(!query.match_case)
                .multi_line(true)
                .build()
                .map_err(|error| SearchError(error.to_string()))
        };
        if !query.regex {
            // A side is checked only if the text has a word character there.
            let side = |c: Option<char>| query.words && c.is_some_and(is_word);
            return Ok(Self {
                regex: build(&regex::escape(&query.text))?,
                groups: false,
                sides: (
                    side(query.text.chars().next()),
                    side(query.text.chars().next_back()),
                ),
            });
        }
        let mut regex = build(&query.text)?;
        if query.words {
            // The pattern is correct on its own, so its `)` cannot close the group around it.
            regex = build(&format!(
                r"\b{{start-half}}(?:{})\b{{end-half}}",
                query.text
            ))?;
        }
        Ok(Self {
            regex,
            groups: true,
            sides: (false, false),
        })
    }

    /// The matches in `scope`, at most `limit` of them. `None` if `stop` became true.
    ///
    /// The search starts at the start of the scope. The text around the scope counts for `^`, `$` and word checks,
    /// but only matches that end in the scope count. An empty match never starts where the match before it ends.
    pub fn find_all(
        &self,
        text: &str,
        scope: Range<usize>,
        limit: usize,
        stop: &AtomicBool,
    ) -> Option<Matches> {
        let mut ranges = Vec::new();
        for range in self.scan(text, scope) {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            if ranges.len() == limit {
                return Some(Matches { ranges, more: true });
            }
            ranges.push(range);
        }
        Some(Matches {
            ranges,
            more: false,
        })
    }

    /// The first match of [`Search::find_all`] that starts at or after `offset`. An empty match at `offset` does
    /// not count, so that Next moves on. `None` also if `stop` became true.
    ///
    /// The time grows with the text from the start of the scope. To go on after a match of a list, start the scope
    /// at the end of that match.
    pub fn find_next(
        &self,
        text: &str,
        scope: Range<usize>,
        offset: usize,
        stop: &AtomicBool,
    ) -> Option<Range<usize>> {
        check(text, offset);
        self.scan(text, scope)
            .take_while(|_| !stop.load(Ordering::Relaxed))
            .find(|range| range.start > offset || (range.start == offset && !range.is_empty()))
    }

    /// The last match of [`Search::find_all`] that starts before `offset`. `None` also if `stop` became true.
    pub fn find_previous(
        &self,
        text: &str,
        scope: Range<usize>,
        offset: usize,
        stop: &AtomicBool,
    ) -> Option<Range<usize>> {
        check(text, offset);
        let mut last = None;
        for range in self.scan(text, scope) {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            if range.start >= offset {
                break;
            }
            last = Some(range);
        }
        last
    }

    /// Checks the text of the replace field. With Regex, `$1`, `${name}`, `$$`, `\n`, `\t` and `\` before a
    /// character have a meaning. Without Regex, the text is literal.
    pub fn replacement(&self, text: &str) -> Result<Replacement, SearchError> {
        if !self.groups {
            return Ok(Replacement {
                parts: vec![Part::Text(text.to_owned())],
                regex: None,
            });
        }
        let groups = self.regex.captures_len();
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => literal.push(match chars.next() {
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some(other) => other,
                    None => '\\',
                }),
                '$' => {
                    let group = match chars.next() {
                        Some('$') => {
                            literal.push('$');
                            continue;
                        }
                        Some(digit @ '0'..='9') => {
                            // The next digit belongs to the number only if the longer number is a group too.
                            let mut group = digit as usize - '0' as usize;
                            while let Some(next) = chars.peek().and_then(|c| c.to_digit(10))
                                && group * 10 + (next as usize) < groups
                            {
                                group = group * 10 + next as usize;
                                chars.next();
                            }
                            if group >= groups {
                                return Err(SearchError(format!(
                                    "The pattern has no group {group}."
                                )));
                            }
                            group
                        }
                        Some('{') => {
                            let mut name = String::new();
                            let closed = chars.by_ref().any(|c| {
                                let end = c == '}';
                                if !end {
                                    name.push(c);
                                }
                                end
                            });
                            if !closed {
                                return Err(SearchError(format!("`${{{name}` has no `}}`.")));
                            }
                            self.regex
                                .capture_names()
                                .position(|n| n == Some(name.as_str()))
                                .ok_or_else(|| {
                                    SearchError(format!("The pattern has no group `{name}`."))
                                })?
                        }
                        _ => {
                            return Err(SearchError(
                                "A `$` needs a digit, `{` or `$` after it. Use `\\$` for a `$`."
                                    .into(),
                            ));
                        }
                    };
                    if !literal.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut literal)));
                    }
                    parts.push(Part::Group(group));
                }
                c => literal.push(c),
            }
        }
        if !literal.is_empty() || parts.is_empty() {
            parts.push(Part::Text(literal));
        }
        let regex = parts
            .iter()
            .any(|part| matches!(part, Part::Group(_)))
            .then(|| self.regex.clone());
        Ok(Replacement { parts, regex })
    }

    /// The text for the find field from a selection, when Regex is on: special characters lose their meaning.
    pub fn escape(text: &str) -> String {
        regex::escape(text)
    }

    fn scan<'a>(&'a self, text: &'a str, scope: Range<usize>) -> Scan<'a> {
        check(text, scope.start);
        check(text, scope.end);
        assert!(
            scope.start <= scope.end,
            "scope {scope:?} ends before it starts"
        );
        Scan {
            regex: &self.regex,
            sides: self.sides,
            text,
            at: scope.start,
            end: scope.end,
            last_end: None,
        }
    }
}

impl Replacement {
    /// The new text for `range`, a match of the same search in `text`.
    pub fn text(&self, text: &str, range: Range<usize>) -> String {
        let captures = self.regex.as_ref().map(|regex| {
            let captures = regex
                .captures_at(text, range.start)
                .filter(|captures| captures.get_match().range() == range);
            captures.unwrap_or_else(|| panic!("{range:?} is not a match"))
        });
        let mut out = String::new();
        for part in &self.parts {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Group(i) => {
                    let captures = captures.as_ref().expect("a group needs captures");
                    out.push_str(captures.get(*i).map_or("", |group| group.as_str()));
                }
            }
        }
        out
    }
}

/// The matches from the start of a scope to its end.
struct Scan<'a> {
    regex: &'a Regex,
    sides: (bool, bool),
    text: &'a str,
    /// Where the next search starts.
    at: usize,
    end: usize,
    last_end: Option<usize>,
}

impl Scan<'_> {
    /// Whether no word character is next to the match on a side that Words checks.
    fn whole_word(&self, range: &Range<usize>) -> bool {
        let (start, end) = self.sides;
        let before = || self.text[..range.start].chars().next_back();
        let after = || self.text[range.end..].chars().next();
        !(start && before().is_some_and(is_word)) && !(end && after().is_some_and(is_word))
    }
}

impl Iterator for Scan<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Range<usize>> {
        while self.at <= self.end {
            let found = self.regex.find_at(self.text, self.at)?.range();
            // The search goes on after the next byte: it finds no match inside a character.
            if !self.whole_word(&found) {
                // A match of a literal text is the only one at its start.
                self.at = found.start + 1;
                continue;
            }
            if found.end > self.end {
                break;
            }
            if found.is_empty() && Some(found.end) == self.last_end {
                self.at = found.start + 1;
                continue;
            }
            self.at = found.end;
            self.last_end = Some(found.end);
            return Some(found);
        }
        self.at = usize::MAX;
        None
    }
}

/// A word character is one that `\w` of the regex library matches, so that Words agrees with and without Regex.
fn is_word(c: char) -> bool {
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A\w\z").expect("a correct pattern"));
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || c == '_'
    } else {
        WORD.is_match(c.encode_utf8(&mut [0; 4]))
    }
}

fn check(text: &str, offset: usize) {
    assert!(
        text.is_char_boundary(offset),
        "offset {offset} is after the end or inside a character of a text of {} bytes",
        text.len()
    );
}
