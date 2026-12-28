//! Problems: pulls of the native ones, pushes of cargo, and their moves to the newest text. Section 6 of
//! `docs/specs/diagnostics.md`.
//!
//! One thread per service owns this state. The other threads only send it events, so the thread of the caller
//! never reads JSON or converts a position.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Weak, mpsc},
    time::{Duration, Instant},
};

use gen_lsp_types::{DocumentDiagnosticParams, Position, TextDocumentIdentifier};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use verstack_language::{
    At, Code, Diagnostic, DiagnosticId, Edited, FileDiagnostics, Place, Related, Severity,
    Unavailable,
};
use verstack_text::{Point, Side, Snapshot, Version};

use super::Inner;
use crate::sync::{self, Encoding};

/// A pull waits this long after the last edit or refresh.
const QUIET: Duration = Duration::from_millis(300);
/// A push of cargo waits this long for the next push of its file.
const PUSH_WAIT: Duration = Duration::from_millis(100);
/// The log of a document keeps no more, as the log of `Document` does.
const MAX_STEPS: usize = 1_000;
const MAX_HUNKS: usize = 100_000;
/// rust-analyzer runs cargo with a progress token that starts so.
pub(super) const FLYCHECK: &str = "rust-analyzer/flycheck/";
const UNLINKED: &str = "unlinked-file";

pub(super) enum Event {
    Open {
        path: PathBuf,
        snapshot: Snapshot,
        saved: Snapshot,
    },
    Edit {
        path: PathBuf,
        edited: Edited,
    },
    Saved {
        path: PathBuf,
        snapshot: Snapshot,
    },
    Close {
        path: PathBuf,
    },
    /// `workspace/diagnostic/refresh`: each answer can be old.
    Refresh,
    Answer {
        path: PathBuf,
        pull: u64,
        answer: Result<Box<RawValue>, Unavailable>,
    },
    Push {
        generation: u64,
        encoding: Encoding,
        params: Box<RawValue>,
    },
    CheckBegin,
    CheckEnd {
        generation: u64,
    },
    /// The server can answer pulls now, or it loads and cannot.
    Pullable(bool),
    /// Stopped, Failed or Not installed: all problems go.
    Gone,
}

/// A diagnostic as the server sends it, with the fields that Verstack uses.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wire {
    range: gen_lsp_types::Range,
    #[serde(default)]
    severity: Option<u8>,
    #[serde(default)]
    code: Option<Value>,
    #[serde(default)]
    code_description: Option<Href>,
    message: String,
    #[serde(default)]
    tags: Option<Vec<u8>>,
    #[serde(default)]
    related_information: Option<Vec<WireRelated>>,
    #[serde(default)]
    data: Option<Value>,
}

#[derive(Deserialize)]
struct Href {
    href: String,
}

#[derive(Deserialize)]
struct WireRelated {
    location: WireLocation,
    message: String,
}

#[derive(Deserialize)]
struct WireLocation {
    uri: String,
    range: gen_lsp_types::Range,
}

/// The answer to `textDocument/diagnostic`. An answer of the kind "unchanged" has no items.
#[derive(Deserialize)]
struct Report {
    #[serde(default)]
    items: Option<Vec<Wire>>,
}

#[derive(Deserialize)]
struct Published {
    uri: String,
    diagnostics: Vec<Wire>,
}

/// One transaction, with what rule 6.3.3 needs to know about the text that it replaced.
struct Step {
    patch: Arc<verstack_text::Patch>,
    /// For each hunk, whether a word character is at the start and at the end of the old text, then of the new
    /// text.
    words: Vec<[bool; 4]>,
}

impl Step {
    fn new(edited: &Edited) -> Self {
        let words = (edited.patch.hunks.iter())
            .map(|hunk| {
                let (old_start, old_end) = word_ends(&edited.before, hunk.old.clone());
                let (new_start, new_end) = word_ends(&edited.after, hunk.new.clone());
                [old_start, old_end, new_start, new_end]
            })
            .collect();
        Self {
            patch: edited.patch.clone(),
            words,
        }
    }

    /// As `Anchors` move: text that appears at an edge stays outside.
    fn moved(&self, range: Range<usize>) -> Range<usize> {
        let start = self.patch.move_offset(range.start, Side::After);
        let end = self.patch.move_offset(range.end, Side::Before);
        start.min(end)..end
    }

    /// Rule 6.3.3: the person repaired a cargo problem, so it goes until the next check.
    fn repaired(&self, range: &Range<usize>, one_line: bool) -> bool {
        let hunks = &self.patch.hunks;
        let first = hunks.partition_point(|hunk| hunk.old.end < range.start);
        (hunks[first..].iter().zip(&self.words[first..]))
            .take_while(|(hunk, _)| hunk.old.start <= range.end)
            .any(|(hunk, words)| {
                let whole =
                    !range.is_empty() && hunk.old.start <= range.start && hunk.old.end >= range.end;
                let inside = hunk.old.start < range.end && hunk.old.end > range.start;
                let at_start = hunk.old.end == range.start && (words[1] || words[3]);
                let at_end = hunk.old.start == range.end && (words[0] || words[2]);
                whole || one_line && (inside || at_start || at_end)
            })
    }
}

fn word_ends(snapshot: &Snapshot, range: Range<usize>) -> (bool, bool) {
    if range.is_empty() {
        return (false, false);
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let first = snapshot.chunk_at(range.start).chars().next();
    // A character has at most 4 bytes.
    let tail = snapshot.clip(range.end.saturating_sub(4)).max(range.start);
    let last = snapshot.text(tail..range.end).chars().next_back();
    (first.is_some_and(word), last.is_some_and(word))
}

/// An open document on this thread.
pub(crate) struct Doc {
    newest: Snapshot,
    /// The text of the last save or reload.
    disk: Snapshot,
    /// The disk at the begin of the last check: its pushes belong to this text.
    checked: Snapshot,
    /// The transactions since an older version, in the limits of the log of `Document`.
    log: VecDeque<Step>,
    hunks: usize,
    /// Both kinds at `newest`. A cargo problem knows whether it is in one line.
    native: Vec<Diagnostic>,
    cargo: Vec<(Diagnostic, bool)>,
    outside_crates: bool,
    /// The editor got a set. Before the first native answer, an empty set would be a false "no problems".
    shown: bool,
    /// It needs a pull.
    old: bool,
    /// The last edited document is pulled first.
    rank: Instant,
    pull: Option<Pull>,
}

struct Pull {
    number: u64,
    generation: u64,
    id: i64,
    /// The text that the server has when it gets the question.
    sent: Snapshot,
    encoding: Encoding,
}

impl Doc {
    pub(crate) fn new(snapshot: Snapshot, saved: Snapshot, now: Instant) -> Self {
        Self {
            newest: snapshot,
            checked: saved.clone(),
            disk: saved,
            log: VecDeque::new(),
            hunks: 0,
            native: Vec::new(),
            cargo: Vec::new(),
            outside_crates: false,
            shown: false,
            old: true,
            rank: now,
            pull: None,
        }
    }

    /// The transactions from `version` to the newest one, or `None` if the log does not reach back so far.
    fn since(&self, version: Version) -> Option<impl Iterator<Item = &Step> + Clone> {
        let from = if version == self.newest.version() {
            self.log.len()
        } else {
            (self.log.iter()).position(|step| step.patch.before == version)?
        };
        Some(self.log.range(from..))
    }

    /// A place of the server in the text `base`, moved to the newest text.
    fn place(
        &self,
        base: &Snapshot,
        range: &Range<Point>,
        encoding: Encoding,
    ) -> Option<Range<usize>> {
        let steps = self.since(base.version())?;
        Some(steps.fold(offsets(base, range, encoding), |range, step| {
            step.moved(range)
        }))
    }

    /// Moves both kinds to the text after the transaction. `true`: a problem went away.
    pub(crate) fn edit(&mut self, edited: &Edited) -> bool {
        if edited.before.version() != self.newest.version() {
            // A missed transaction: nothing can move to the new text.
            self.log.clear();
            self.hunks = 0;
            self.newest = edited.after.clone();
            let had = !self.native.is_empty() || !self.cargo.is_empty();
            self.native.clear();
            self.cargo.clear();
            return had;
        }
        let step = Step::new(edited);
        for item in &mut self.native {
            item.range = step.moved(item.range.clone());
        }
        let count = self.cargo.len();
        self.cargo.retain_mut(|(item, one_line)| {
            let repaired = step.repaired(&item.range, *one_line);
            item.range = step.moved(item.range.clone());
            !repaired
        });
        self.hunks += step.patch.hunks.len();
        self.log.push_back(step);
        while self.log.len() > MAX_STEPS || self.hunks > MAX_HUNKS {
            let oldest = self.log.pop_front().expect("over the limits");
            self.hunks -= oldest.patch.hunks.len();
        }
        self.newest = edited.after.clone();
        if edited.reload {
            self.disk = edited.after.clone();
        }
        self.cargo.len() != count
    }

    /// Takes the native problems of an answer to a pull. The server had the text `sent`. `false`: the log no longer
    /// reaches back to that text.
    pub(crate) fn native_from(
        &mut self,
        sent: &Snapshot,
        encoding: Encoding,
        items: &[Diagnostic<Point>],
    ) -> bool {
        let native = match self.since(sent.version()) {
            None => return false,
            Some(steps) => (items.iter())
                .map(|item| {
                    let range = (steps.clone())
                        .fold(offsets(sent, &item.range, encoding), |range, step| {
                            step.moved(range)
                        });
                    placed(item, range)
                })
                .collect(),
        };
        self.native = native;
        true
    }

    /// Takes the cargo problems of a file. They belong to the text `base`. If the log does not reach back to it, they
    /// go until the next check (rule 6.3.2).
    pub(crate) fn cargo_from(
        &mut self,
        base: &Snapshot,
        encoding: Encoding,
        items: &[Diagnostic<Point>],
    ) {
        let cargo = match self.since(base.version()) {
            None => Vec::new(),
            Some(steps) => (items.iter())
                .filter_map(|item| {
                    let one_line = item.range.start.line == item.range.end.line;
                    let mut range = offsets(base, &item.range, encoding);
                    for step in steps.clone() {
                        if step.repaired(&range, one_line) {
                            return None;
                        }
                        range = step.moved(range);
                    }
                    Some((placed(item, range), one_line))
                })
                .collect(),
        };
        self.cargo = cargo;
    }

    pub(crate) fn set(&self, path: &Path) -> FileDiagnostics {
        let mut items: Vec<Diagnostic> = (self.native.iter().cloned())
            .chain(self.cargo.iter().map(|(item, _)| item.clone()))
            .collect();
        items.sort_by_key(|item| item.range.start);
        FileDiagnostics::Open {
            path: path.to_owned(),
            version: self.newest.version(),
            items: items.into(),
            outside_crates: self.outside_crates,
        }
    }
}

fn offsets(snapshot: &Snapshot, range: &Range<Point>, encoding: Encoding) -> Range<usize> {
    let offset = |point: Point| {
        let position = Position {
            line: point.line as u32,
            character: point.column as u32,
        };
        sync::offset(snapshot, position, encoding)
    };
    let (start, end) = (offset(range.start), offset(range.end));
    start.min(end)..end
}

/// The places of the server. The column is in its units: bytes for rust-analyzer, which counts in UTF-8.
fn points(range: gen_lsp_types::Range) -> Range<Point> {
    let point = |position: Position| Point {
        line: position.line as usize,
        column: position.character as usize,
    };
    point(range.start)..point(range.end)
}

fn placed<P, Q>(item: &Diagnostic<P>, range: Range<Q>) -> Diagnostic<Q> {
    Diagnostic {
        range,
        severity: item.severity,
        unused: item.unused,
        deprecated: item.deprecated,
        message: item.message.clone(),
        full_text: item.full_text.clone(),
        code: item.code.clone(),
        related: item.related.clone(),
        id: item.id,
    }
}

fn code(wire: &Wire) -> Option<String> {
    match wire.code.as_ref()? {
        Value::String(code) => Some(code.clone()),
        Value::Number(code) => Some(code.to_string()),
        _ => None,
    }
}

const HINT: u8 = 4;

/// The place and the code of a cargo problem that is not a hint.
type Main = (PathBuf, [usize; 4], Option<String>);

fn key(range: &Range<Point>) -> [usize; 4] {
    [
        range.start.line,
        range.start.column,
        range.end.line,
        range.end.column,
    ]
}

/// Rule 6.3.6: a cargo hint whose only related place is a cargo problem with its code is a part of that problem.
fn part_of(wire: &Wire, mains: &HashSet<Main>) -> bool {
    let Some([related]) = wire.related_information.as_deref() else {
        return false;
    };
    wire.severity == Some(HINT)
        && sync::path(&related.location.uri).is_some_and(|path| {
            mains.contains(&(path, key(&points(related.location.range)), code(wire)))
        })
}

/// The text that the places of a message belong to.
enum Source<'a> {
    /// An answer to a pull of this document, which had the text `sent`. The places in other documents belong to their
    /// newest text.
    Native(&'a Path, &'a Snapshot),
    /// A push of cargo: the places belong to the disk at the begin of the check.
    Cargo,
}

/// The cargo problems of a file as the server pushed them.
struct Pushed {
    generation: u64,
    encoding: Encoding,
    /// Places in the file on disk at the begin of the check.
    items: Arc<[Diagnostic<Point>]>,
}

/// The last push of a file, while it waits for the next one or for the end of the check (rule 6.3.4).
struct Waiting {
    since: Instant,
    generation: u64,
    encoding: Encoding,
    items: Vec<Wire>,
}

struct State {
    root: PathBuf,
    docs: HashMap<PathBuf, Doc>,
    cargo: HashMap<PathBuf, Pushed>,
    waiting: HashMap<PathBuf, Waiting>,
    pullable: bool,
    /// The last edit or refresh.
    quiet: Instant,
    /// For the ids of problems and the numbers of pulls.
    counter: u64,
    checked: bool,
    /// Sets for the editor, until the next delivery.
    out: HashMap<PathBuf, FileDiagnostics>,
    deliver_checked: bool,
}

impl State {
    fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    fn handle(&mut self, event: Event, inner: &Inner, now: Instant) {
        match event {
            Event::Open {
                path,
                snapshot,
                saved,
            } => {
                let mut doc = Doc::new(snapshot, saved.clone(), now);
                if let Some(pushed) = self.cargo.get(&path) {
                    doc.cargo_from(&saved, pushed.encoding, &pushed.items);
                }
                let shows = !doc.cargo.is_empty();
                if let Some(old) = self.docs.insert(path.clone(), doc) {
                    cancel(inner, old.pull);
                }
                if shows {
                    self.emit(path);
                }
            }
            Event::Edit { path, edited } => {
                let Some(doc) = self.docs.get_mut(&path) else {
                    return;
                };
                let removed = doc.edit(&edited);
                doc.old = true;
                doc.rank = now;
                self.quiet = now;
                if removed {
                    self.emit(path);
                }
            }
            Event::Saved { path, snapshot } => {
                if let Some(doc) = self.docs.get_mut(&path) {
                    doc.disk = snapshot;
                }
            }
            Event::Close { path } => {
                let Some(doc) = self.docs.remove(&path) else {
                    return;
                };
                cancel(inner, doc.pull);
                // Rules 6.2.8 and 6.3.5: the native problems go, and the cargo problems go back to the places of the
                // push.
                let items =
                    (self.cargo.get(&path)).map_or_else(|| Arc::from([]), |p| p.items.clone());
                if !items.is_empty() || !doc.native.is_empty() || !doc.cargo.is_empty() {
                    let set = FileDiagnostics::Disk {
                        path: path.clone(),
                        items,
                    };
                    self.out.insert(path, set);
                }
            }
            Event::Refresh => {
                self.docs.values_mut().for_each(|doc| doc.old = true);
                self.quiet = now;
            }
            Event::Answer { path, pull, answer } => self.answer(path, pull, answer, inner, now),
            Event::Push {
                generation,
                encoding,
                params,
            } => match serde_json::from_str::<Published>(params.get()) {
                Ok(published) => {
                    if let Some(path) = sync::path(&published.uri) {
                        let waiting = Waiting {
                            since: now,
                            generation,
                            encoding,
                            items: published.diagnostics,
                        };
                        self.waiting.insert(path, waiting);
                    }
                }
                Err(error) => (inner.log).event(format_args!("A broken push of problems: {error}")),
            },
            Event::CheckBegin => {
                for doc in self.docs.values_mut() {
                    doc.checked = doc.disk.clone();
                }
            }
            Event::CheckEnd { generation } => {
                self.apply(None);
                // A new process does not know the files of the old one: their problems go when its first check ends.
                let stale: Vec<PathBuf> = (self.cargo.iter())
                    .filter(|(_, pushed)| pushed.generation < generation)
                    .map(|(path, _)| path.clone())
                    .collect();
                for path in stale {
                    self.set_cargo(path, None);
                }
                self.deliver_checked |= !self.checked;
                self.checked = true;
            }
            Event::Pullable(pullable) => {
                self.pullable = pullable;
                self.quiet = now;
                for doc in self.docs.values_mut() {
                    // Rule 6.2.6: an answer of a server that loads can be a false "no problems".
                    cancel(inner, doc.pull.take());
                    doc.old = true;
                }
            }
            Event::Gone => {
                for (path, doc) in &mut self.docs {
                    let had = !doc.native.is_empty() || !doc.cargo.is_empty() || doc.outside_crates;
                    doc.native.clear();
                    doc.cargo.clear();
                    doc.outside_crates = false;
                    doc.pull = None;
                    doc.old = false;
                    if had {
                        self.out.insert(path.clone(), doc.set(path));
                    }
                }
                for (path, pushed) in self.cargo.drain() {
                    if !pushed.items.is_empty() && !self.docs.contains_key(&path) {
                        let set = FileDiagnostics::Disk {
                            path: path.clone(),
                            items: Arc::from([]),
                        };
                        self.out.insert(path, set);
                    }
                }
                self.waiting.clear();
                self.pullable = false;
                self.deliver_checked |= self.checked;
                self.checked = false;
            }
        }
    }

    fn answer(
        &mut self,
        path: PathBuf,
        number: u64,
        answer: Result<Box<RawValue>, Unavailable>,
        inner: &Inner,
        now: Instant,
    ) {
        let Some(doc) = self.docs.get_mut(&path) else {
            return;
        };
        if doc.pull.as_ref().is_none_or(|pull| pull.number != number) {
            return;
        }
        let pull = doc.pull.take().expect("just checked");
        let report = answer.and_then(|raw| {
            serde_json::from_str::<Report>(raw.get()).map_err(|error| {
                Unavailable::Failed(format!(
                    "a broken answer to textDocument/diagnostic: {error}"
                ))
            })
        });
        let wires = match report {
            Ok(Report { items: Some(wires) }) => wires,
            Ok(Report { items: None }) => return,
            // Rule 6.2.5: an edit or the end of the process. The next pull asks again.
            Err(Unavailable::Outdated | Unavailable::Stopped) => {
                doc.old = true;
                self.quiet = now;
                return;
            }
            Err(error) => {
                let path = path.display();
                return (inner.log).event(format_args!("No problems of {path}: {error:?}"));
            }
        };
        let outside_crates = wires
            .iter()
            .any(|wire| code(wire).as_deref() == Some(UNLINKED));
        let items: Vec<_> = (wires.iter())
            .filter(|wire| code(wire).as_deref() != Some(UNLINKED))
            .map(|wire| self.convert(wire, pull.encoding, Source::Native(&path, &pull.sent)))
            .collect();
        let doc = self.docs.get_mut(&path).expect("still open");
        if doc.native_from(&pull.sent, pull.encoding, &items) {
            doc.outside_crates = outside_crates;
            doc.shown = true;
            self.emit(path);
        } else {
            doc.old = true;
        }
    }

    /// A problem with the places of the server. A related place in an open document moves to its newest version.
    fn convert(&mut self, wire: &Wire, encoding: Encoding, source: Source) -> Diagnostic<Point> {
        let mut related: Vec<Related> = (wire.related_information.iter().flatten())
            .filter_map(|related| {
                let path = sync::path(&related.location.uri)?;
                let range = points(related.location.range);
                let open = self.docs.get(&path).and_then(|doc| {
                    let base = match source {
                        Source::Native(this, sent) if this == path => sent,
                        Source::Native(..) => &doc.newest,
                        Source::Cargo => &doc.checked,
                    };
                    let range = doc.place(base, &range, encoding)?;
                    Some(At::Open {
                        version: doc.newest.version(),
                        range,
                    })
                });
                let at = open.unwrap_or(At::Disk { range });
                Some(Related {
                    place: Place { path, at },
                    message: related.message.as_str().into(),
                })
            })
            .collect();
        related.sort_by_key(|related| !related.place.path.starts_with(&self.root));
        let tags = wire.tags.as_deref().unwrap_or_default();
        Diagnostic {
            range: points(wire.range),
            severity: match wire.severity {
                Some(2) => Severity::Warning,
                Some(3 | HINT) => Severity::WeakWarning,
                _ => Severity::Error,
            },
            unused: tags.contains(&1),
            deprecated: tags.contains(&2),
            message: wire.message.as_str().into(),
            full_text: (wire.data.as_ref())
                .and_then(|data| data.get("rendered")?.as_str())
                .map(Into::into),
            code: code(wire).map(|name| Code {
                name: name.into(),
                url: (wire.code_description.as_ref())
                    .map(|description| description.href.as_str().into()),
            }),
            related: related.into(),
            id: DiagnosticId(self.next()),
        }
    }

    /// Takes the pushes that waited long enough, or all of them at the end of a check.
    fn apply(&mut self, now: Option<Instant>) {
        let ready: Vec<PathBuf> = (self.waiting.iter())
            .filter(|(_, waiting)| now.is_none_or(|now| now >= waiting.since + PUSH_WAIT))
            .map(|(path, _)| path.clone())
            .collect();
        let hints = (ready.iter()).any(|path| {
            self.waiting[path]
                .items
                .iter()
                .any(|wire| wire.severity == Some(HINT))
        });
        let mains = if hints { self.mains() } else { HashSet::new() };
        for path in ready {
            let waiting = self.waiting.remove(&path).expect("listed");
            let items = (waiting.items.iter())
                .filter(|wire| !part_of(wire, &mains))
                .map(|wire| self.convert(wire, waiting.encoding, Source::Cargo))
                .collect();
            let pushed = Pushed {
                generation: waiting.generation,
                encoding: waiting.encoding,
                items,
            };
            self.set_cargo(path, Some(pushed));
        }
    }

    /// The cargo problems that are not hints, in the pushes that wait and in the ones taken.
    fn mains(&self) -> HashSet<Main> {
        let waiting = self.waiting.iter().flat_map(|(path, waiting)| {
            (waiting.items.iter())
                .filter(|wire| wire.severity != Some(HINT))
                .map(|wire| (path.clone(), key(&points(wire.range)), code(wire)))
        });
        let taken = self.cargo.iter().flat_map(|(path, pushed)| {
            (pushed.items.iter())
                .filter(|item| item.severity != Severity::WeakWarning)
                .map(|item| {
                    let code = item.code.as_ref().map(|code| code.name.to_string());
                    (path.clone(), key(&item.range), code)
                })
        });
        waiting.chain(taken).collect()
    }

    /// Replaces the cargo problems of a file.
    fn set_cargo(&mut self, path: PathBuf, pushed: Option<Pushed>) {
        let (items, encoding) = (pushed.as_ref()).map_or((Arc::from([]), Encoding::Utf8), |p| {
            (p.items.clone(), p.encoding)
        });
        let old = match pushed {
            Some(pushed) => self.cargo.insert(path.clone(), pushed),
            None => self.cargo.remove(&path),
        };
        if old.is_none_or(|old| old.items.is_empty()) && items.is_empty() {
            return;
        }
        match self.docs.get_mut(&path) {
            Some(doc) => {
                let base = doc.checked.clone();
                doc.cargo_from(&base, encoding, &items);
                self.emit(path);
            }
            None => {
                let set = FileDiagnostics::Disk {
                    path: path.clone(),
                    items,
                };
                self.out.insert(path, set);
            }
        }
    }

    fn emit(&mut self, path: PathBuf) {
        let Some(doc) = self.docs.get_mut(&path) else {
            return;
        };
        if doc.shown || !doc.native.is_empty() || !doc.cargo.is_empty() {
            doc.shown = true;
            let set = doc.set(&path);
            self.out.insert(path, set);
        }
    }

    /// Starts the next pull when it is due: one at a time, the last edited document first (rule 6.2.3). A newer
    /// edit of the document of a waiting pull cancels that pull (rule 6.2.4).
    fn work(&mut self, inner: &Inner, now: Instant) {
        self.apply(Some(now));
        if !self.pullable || now < self.quiet + QUIET {
            return;
        }
        let busy = self.docs.iter_mut().find(|(_, doc)| doc.pull.is_some());
        let next = match busy {
            Some((path, doc)) if doc.old => {
                cancel(inner, doc.pull.take());
                Some(path.clone())
            }
            Some(_) => None,
            None => (self.docs.iter())
                .filter(|(_, doc)| doc.old)
                .max_by_key(|(_, doc)| doc.rank)
                .map(|(path, _)| path.clone()),
        };
        if let Some(path) = next {
            self.pull(path, inner);
        }
    }

    fn pull(&mut self, path: PathBuf, inner: &Inner) {
        let number = self.next();
        let locked = inner.lock();
        let doc = self.docs.get_mut(&path).expect("listed");
        doc.old = false;
        let Some(live) = locked.live.as_ref().filter(|_| locked.pullable()) else {
            // The event of the change is on its way.
            self.pullable = false;
            doc.old = true;
            return;
        };
        // The answer belongs to this text. No edit is held while the server can answer.
        let Some(sent) = (locked.documents.get(&path)).filter(|_| !locked.held.contains_key(&path))
        else {
            return;
        };
        let events = inner.diagnostics.clone();
        let for_answer = path.clone();
        let params = DocumentDiagnosticParams {
            text_document: TextDocumentIdentifier {
                uri: sync::uri(&path).into(),
            },
            identifier: None,
            previous_result_id: None,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let id = live
            .connection
            .request("textDocument/diagnostic", Some(params), move |answer| {
                let _ = events.send(Event::Answer {
                    path: for_answer,
                    pull: number,
                    answer: answer.map(ToOwned::to_owned),
                });
            });
        doc.pull = Some(Pull {
            number,
            generation: live.generation,
            id,
            sent: sent.clone(),
            encoding: live.encoding,
        });
    }

    fn next_wake(&self) -> Option<Instant> {
        let push = (self.waiting.values())
            .map(|waiting| waiting.since + PUSH_WAIT)
            .min();
        let wants = match self.docs.values().find(|doc| doc.pull.is_some()) {
            Some(busy) => busy.old,
            None => self.docs.values().any(|doc| doc.old),
        };
        let pull = (self.pullable && wants).then(|| self.quiet + QUIET);
        push.into_iter().chain(pull).min()
    }

    fn deliver(&mut self, inner: &Inner) {
        if self.out.is_empty() && !self.deliver_checked {
            return;
        }
        let mut locked = inner.lock();
        locked.sets.extend(self.out.drain());
        locked.checked = self.checked;
        locked.wake();
        self.deliver_checked = false;
    }
}

fn cancel(inner: &Inner, pull: Option<Pull>) {
    let Some(pull) = pull else {
        return;
    };
    let locked = inner.lock();
    if let Some(live) = (locked.live.as_ref()).filter(|live| live.generation == pull.generation) {
        live.connection.cancel(pull.id);
    }
}

/// The thread of the problems of one service. It ends with the service.
pub(super) fn run(inner: Weak<Inner>, events: mpsc::Receiver<Event>, root: PathBuf) {
    let mut state = State {
        root,
        docs: HashMap::new(),
        cargo: HashMap::new(),
        waiting: HashMap::new(),
        pullable: false,
        quiet: Instant::now(),
        counter: 0,
        checked: false,
        out: HashMap::new(),
        deliver_checked: false,
    };
    loop {
        let event = match state.next_wake() {
            Some(wake) => match events.recv_timeout(wake.saturating_duration_since(Instant::now()))
            {
                Ok(event) => Some(event),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match events.recv() {
                Ok(event) => Some(event),
                Err(mpsc::RecvError) => return,
            },
        };
        let Some(inner) = inner.upgrade() else {
            return;
        };
        if let Some(event) = event {
            state.handle(event, &inner, Instant::now());
            // A slow step must not end the wait of a push while the next push of its file is already here.
            while let Ok(event) = events.try_recv() {
                state.handle(event, &inner, Instant::now());
            }
        }
        state.work(&inner, Instant::now());
        state.deliver(&inner);
    }
}
