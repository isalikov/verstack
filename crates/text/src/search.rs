//! Find and Replace in the text of one snapshot. The rules are in `docs/specs/editing.md`, sections 1.7 and 1.10.

use std::{
    fmt,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

use regex_automata::{
    Anchored, Input, PatternID,
    meta::{self, Regex},
    util::syntax,
};
use regex_syntax::hir::{Hir, Look};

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
        let pattern = if query.regex {
            query.text.clone()
        } else {
            regex_syntax::escape(&query.text)
        };
        let config = syntax::Config::new()
            .case_insensitive(!query.match_case)
            .multi_line(true);
        let mut hir = syntax::parse_with(&pattern, &config)
            .map_err(|error| SearchError(error.to_string()))?;
        if query.regex && query.words {
            // Around the parsed pattern, because a comment of `(?x)` in a pattern would hide text added after it.
            hir = Hir::concat(vec![
                Hir::look(Look::WordStartHalfUnicode),
                hir,
                Hir::look(Look::WordEndHalfUnicode),
            ]);
        }
        // The limits of the `regex` crate.
        let regex = Regex::builder()
            .configure(
                meta::Config::new()
                    .nfa_size_limit(Some(10 << 20))
                    .hybrid_cache_capacity(2 << 20),
            )
            .build_from_hir(&hir)
            .map_err(|error| match error.size_limit() {
                Some(limit) => SearchError(format!(
                    "Compiled regex exceeds size limit of {limit} bytes."
                )),
                None => SearchError(error.to_string()),
            })?;
        // Without Regex, a side is checked only if the text has a word character there.
        let side = |c: Option<char>| !query.regex && query.words && c.is_some_and(is_word);
        Ok(Self {
            regex,
            groups: query.regex,
            sides: (
                side(query.text.chars().next()),
                side(query.text.chars().next_back()),
            ),
        })
    }

    /// The matches in `scope`, at most `limit` of them. `None` if `stop` became true.
    ///
    /// A match has only text of the scope, and it is as long as the scope lets it be. The text around the scope
    /// counts only for `^`, `$` and word checks. An empty match never starts where the match before it ends. An
    /// empty match at the end of a scope that ends after a line break does not count: it is on the next line, which
    /// the scope does not touch. So `^` in four selected lines finds four line starts.
    pub fn find_all(
        &self,
        text: &str,
        scope: Range<usize>,
        limit: usize,
        stop: &AtomicBool,
    ) -> Option<Matches> {
        let mut ranges = Vec::new();
        for range in self.scan(text, scope, stop) {
            if ranges.len() == limit {
                return Some(Matches { ranges, more: true });
            }
            ranges.push(range);
        }
        (!stop.load(Ordering::Relaxed)).then_some(Matches {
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
        self.scan(text, scope, stop)
            .find(|range| range.start > offset || (range.start == offset && !range.is_empty()))
            .filter(|_| !stop.load(Ordering::Relaxed))
    }

    /// The first match of [`Search::find_all`] that starts at or after `offset`, also an empty one at `offset`: the
    /// first match from the origin of a search. `None` also if `stop` became true.
    pub fn find_from(
        &self,
        text: &str,
        scope: Range<usize>,
        offset: usize,
        stop: &AtomicBool,
    ) -> Option<Range<usize>> {
        check(text, offset);
        self.scan(text, scope, stop)
            .find(|range| range.start >= offset)
            .filter(|_| !stop.load(Ordering::Relaxed))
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
        self.scan(text, scope, stop)
            .take_while(|range| range.start < offset)
            .last()
            .filter(|_| !stop.load(Ordering::Relaxed))
    }

    /// Checks the text of the replace field. With Regex, `$1`, `${1}`, `${name}`, `$$`, `\n`, `\t` and `\` before
    /// a character have a meaning. Without Regex, the text is literal.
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
                            // A name does not start with a digit, so digits are a number.
                            let number = name
                                .parse::<usize>()
                                .ok()
                                .filter(|_| name.bytes().all(|b| b.is_ascii_digit()));
                            match number {
                                Some(group) if group < groups => group,
                                Some(group) => {
                                    return Err(SearchError(format!(
                                        "The pattern has no group {group}."
                                    )));
                                }
                                None => self
                                    .regex
                                    .group_info()
                                    .to_index(PatternID::ZERO, &name)
                                    .ok_or_else(|| {
                                        SearchError(format!("The pattern has no group `{name}`."))
                                    })?,
                            }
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
        regex_syntax::escape(text)
    }

    fn scan<'a>(&'a self, text: &'a str, scope: Range<usize>, stop: &'a AtomicBool) -> Scan<'a> {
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
            start: scope.start,
            end: scope.end,
            last_end: None,
            stop,
        }
    }
}

impl Replacement {
    /// The new text for `range`, a match of the same search in `text`.
    pub fn text(&self, text: &str, range: Range<usize>) -> String {
        // A search in the range of the match alone finds the same match: a match that the search prefers at the
        // same start and that fits in this range would have won in the scope too.
        let captures = self.regex.as_ref().map(|regex| {
            let mut captures = regex.create_captures();
            let input = Input::new(text).span(range.clone()).anchored(Anchored::Yes);
            regex.search_captures(&input, &mut captures);
            assert!(
                captures.get_match().is_some_and(|m| m.range() == range),
                "{range:?} is not a match"
            );
            captures
        });
        let mut out = String::new();
        for part in &self.parts {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Group(i) => {
                    let captures = captures.as_ref().expect("a group needs captures");
                    out.push_str(
                        captures
                            .get_group(*i)
                            .map_or("", |group| &text[group.range()]),
                    );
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
    start: usize,
    end: usize,
    last_end: Option<usize>,
    stop: &'a AtomicBool,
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
        while self.at <= self.end && !self.stop.load(Ordering::Relaxed) {
            let input = Input::new(self.text).span(self.at..self.end);
            let Some(found) = self.regex.find(input).map(|m| m.range()) else {
                break;
            };
            // The search goes on after the next byte: it finds no match inside a character.
            if !self.whole_word(&found) {
                // A match of a literal text is the only one at its start.
                self.at = found.start + 1;
                continue;
            }
            if found.is_empty() && Some(found.end) == self.last_end {
                self.at = found.start + 1;
                continue;
            }
            if found.is_empty()
                && found.start == self.end
                && self.start < self.end
                && self.text[..self.end].ends_with('\n')
            {
                break;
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
    // The library looks up all characters but ASCII letters and digits in a table.
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || c == '_'
    } else {
        regex_syntax::is_word_character(c)
    }
}

fn check(text: &str, offset: usize) {
    assert!(
        text.is_char_boundary(offset),
        "offset {offset} is after the end or inside a character of a text of {} bytes",
        text.len()
    );
}
