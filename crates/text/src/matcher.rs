//! The match of a typed text with a name: section 2.4 of `docs/specs/actions.md` and section 4 of
//! `docs/specs/completion.md`. The match ignores case. Completion ranks up to 2,000 names on each key, so
//! [`Matcher::way`] allocates nothing.

use std::ops::Range;

/// The search of [`Way::WordStarts`] keeps a bit for each letter of the text and each word of the name in a `u64`.
/// A longer text does not match this way. A name with more words matches only as a prefix or a part.
const MOST: usize = 64;

/// How a name matches the text, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Way {
    /// The name is the text, also in case.
    Exact,
    /// The name starts with the text.
    Prefix,
    /// A later word of the name starts with the text: "line" in "Delete Line".
    WordStart,
    /// The text splits into pieces, and each piece starts a word, in order. Words between them can be skipped:
    /// "savall" in "Save All", "gsf" in `get_some_field`.
    WordStarts,
    /// A part of a word: "plic" in "Duplicate".
    Part,
}

/// A typed text, prepared once for many names.
///
/// A word of a name starts after a character that is not a letter or a digit, and at an uppercase letter after a
/// lowercase letter or a digit. So `get_some_field`, `getSomeField` and "Get Some Field" have the same words.
pub struct Matcher {
    text: String,
    /// The characters of the text in lower case.
    folded: Vec<char>,
    /// The letters and digits of the text in lower case, for [`Way::WordStarts`].
    letters: Vec<char>,
    /// Bit `i` is set if letter `i` follows another character in the text: it must start a word, as `s` in
    /// `g_s_f`.
    breaks: u64,
}

impl Matcher {
    pub fn new(text: &str) -> Self {
        let folded: Vec<char> = text.chars().map(fold).collect();
        let mut letters = Vec::new();
        let mut breaks = 0;
        let mut after_other = false;
        for &c in &folded {
            if !c.is_alphanumeric() {
                after_other = true;
                continue;
            }
            if after_other && letters.len() < MOST {
                breaks |= 1 << letters.len();
            }
            after_other = false;
            letters.push(c);
        }
        Matcher {
            text: text.to_owned(),
            folded,
            letters,
            breaks,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The best way in which `name` matches, or `None`. An empty text matches each name.
    pub fn way(&self, name: &str) -> Option<Way> {
        if name == self.text {
            return Some(Way::Exact);
        }
        if self.end_at(name, 0).is_some() {
            return Some(Way::Prefix);
        }
        let mut words = [0; MOST];
        let count = word_starts(name, &mut words);
        let words = &words[..count.unwrap_or(0)];
        if words
            .iter()
            .any(|&start| start > 0 && self.end_at(name, start).is_some())
        {
            return Some(Way::WordStart);
        }
        if count.is_some() && self.starts_of_words(name, words, None) {
            return Some(Way::WordStarts);
        }
        if self.part(name).is_some() {
            return Some(Way::Part);
        }
        None
    }

    /// The matched characters of `name` as byte ranges, in order. Empty if the name does not match. Call it only for
    /// the rows that show: it allocates.
    pub fn marks(&self, name: &str) -> Vec<Range<usize>> {
        let Some(way) = self.way(name) else {
            return Vec::new();
        };
        let mut words = [0; MOST];
        let count = word_starts(name, &mut words).unwrap_or(0);
        let words = &words[..count];
        let at = match way {
            Way::Exact | Way::Prefix => Some(0),
            Way::WordStart => words
                .iter()
                .copied()
                .find(|&start| start > 0 && self.end_at(name, start).is_some()),
            Way::Part => self.part(name),
            Way::WordStarts => {
                let mut pieces = Vec::new();
                self.starts_of_words(name, words, Some(&mut pieces));
                pieces.reverse();
                return pieces;
            }
        };
        at.and_then(|at| Some(at..self.end_at(name, at)?))
            .filter(|range| !range.is_empty())
            .into_iter()
            .collect()
    }

    /// The end of the text if `name` has it at byte `at`.
    fn end_at(&self, name: &str, at: usize) -> Option<usize> {
        let mut chars = name[at..].char_indices();
        let mut end = at;
        for &wanted in &self.folded {
            let (offset, c) = chars.next()?;
            if fold(c) != wanted {
                return None;
            }
            end = at + offset + c.len_utf8();
        }
        Some(end)
    }

    /// The first byte where `name` has the text.
    fn part(&self, name: &str) -> Option<usize> {
        name.char_indices()
            .find_map(|(at, _)| self.end_at(name, at).map(|_| at))
    }

    /// Whether the letters of the text start words of `name`, in order. If `pieces` is given, it gets the matched
    /// ranges, the last first.
    fn starts_of_words(
        &self,
        name: &str,
        words: &[usize],
        mut pieces: Option<&mut Vec<Range<usize>>>,
    ) -> bool {
        if self.letters.is_empty() || self.letters.len() > MOST {
            return false;
        }
        let mut search = Search {
            letters: &self.letters,
            breaks: self.breaks,
            name,
            words,
            failed: [0; MOST],
        };
        search.run(0, 0, &mut pieces)
    }
}

struct Search<'a> {
    letters: &'a [char],
    breaks: u64,
    name: &'a str,
    words: &'a [usize],
    /// Bit `w` of item `i`: letters from `i` on do not match words from `w` on. Without it, a name such as
    /// `a_a_a_a_a_a_a_a_a_a_a_a_b` takes exponential time.
    failed: [u64; MOST],
}

impl Search<'_> {
    /// Whether the letters from `at` on start the words from `word` on.
    fn run(&mut self, at: usize, word: usize, pieces: &mut Option<&mut Vec<Range<usize>>>) -> bool {
        if at == self.letters.len() {
            return true;
        }
        if word >= self.words.len() || self.failed[at] >> word & 1 == 1 {
            return false;
        }
        for w in word..self.words.len() {
            let start = self.words[w];
            let end = self.words.get(w + 1).copied().unwrap_or(self.name.len());
            let mut next = at;
            for (offset, c) in self.name[start..end].char_indices() {
                if next == self.letters.len() {
                    break;
                }
                let must_break = next > at && self.breaks >> next & 1 == 1;
                if must_break || !c.is_alphanumeric() || fold(c) != self.letters[next] {
                    break;
                }
                next += 1;
                if self.run(next, w + 1, pieces) {
                    if let Some(pieces) = pieces {
                        pieces.push(start..start + offset + c.len_utf8());
                    }
                    return true;
                }
            }
        }
        self.failed[at] |= 1 << word;
        false
    }
}

/// Writes the byte offsets of the words of `name` and gives their count, or `None` if it has more than [`MOST`].
fn word_starts(name: &str, starts: &mut [usize; MOST]) -> Option<usize> {
    let mut count = 0;
    let mut previous: Option<char> = None;
    for (at, c) in name.char_indices() {
        let start = c.is_alphanumeric()
            && previous.is_none_or(|p| {
                !p.is_alphanumeric() || (c.is_uppercase() && (p.is_lowercase() || p.is_numeric()))
            });
        if start {
            *starts.get_mut(count)? = at;
            count += 1;
        }
        previous = Some(c);
    }
    Some(count)
}

/// One character in lower case. A character whose lower case has more characters stays as it is, so that the
/// characters of a name and of its folded form stay one to one.
fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}
