//! Problems: pulls of the native ones, pushes of cargo, and their moves to the newest text. Section 6 of
//! `docs/specs/diagnostics.md`.
//!
//! One thread per service owns this state. The other threads only send it events, so the thread of the caller
//! never reads JSON or converts a position.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    mem,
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
/// An end of a check waits this long for a begin or a push. rust-analyzer stops a check when a save comes, sends the
/// end of the stopped check like any other, and the next begin 85 to 230 ms later. After the end of a big check, its
/// pushes went on for 0.85 s, up to 200 ms apart, and the last one had the full list.
const STOP_WAIT: Duration = Duration::from_millis(300);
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
    CheckBegin {
        generation: u64,
    },
    CheckEnd {
        generation: u64,
    },
    /// The server can answer pulls now, or it loads and cannot. `generation` is the process that can.
    Pullable {
        pullable: bool,
        generation: u64,
    },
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
    /// Rule 6.4.5: a native answer had a syntax error since the begin of the last check.
    syntax: bool,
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
            syntax: false,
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
        let mut native: Vec<Diagnostic> = match self.since(sent.version()) {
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
        native.sort_by_key(|item| item.range.start);
        // Rule 6.4.3: the person fixed the mistake, and the live analysis agrees.
        let before = twins(&self.native, &self.cargo, &self.newest);
        let after = twins(&native, &self.cargo, &self.newest);
        let mut fixed =
            (before.iter().zip(&after)).map(|(before, after)| before.is_some() && after.is_none());
        self.cargo.retain(|_| !fixed.next().expect("one for each"));
        self.syntax |= native.iter().any(syntax_error);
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
        self.cargo.sort_by_key(|(item, _)| item.range.start);
    }

    /// Both kinds, with one mark for each mistake (section 6.4).
    pub(crate) fn set(&self, path: &Path) -> FileDiagnostics {
        let mut native = self.native.clone();
        let mut items = Vec::with_capacity(native.len() + self.cargo.len());
        let twins = twins(&self.native, &self.cargo, &self.newest);
        for ((cargo, _), twin) in self.cargo.iter().zip(twins) {
            match twin {
                Some(index) => {
                    let native = &mut native[index];
                    native.severity = native.severity.max(cargo.severity);
                    if cargo.full_text.is_some() {
                        native.full_text = cargo.full_text.clone();
                    }
                    if !cargo.related.is_empty() {
                        native.related = cargo.related.clone();
                    }
                }
                // The places of a syntax error differ in the two, and cargo gives no code.
                None if self.syntax
                    && cargo.severity == Severity::Error
                    && cargo.code.is_none() => {}
                None => items.push(cargo.clone()),
            }
        }
        items.append(&mut native);
        items.sort_by_key(|item| item.range.start);
        FileDiagnostics::Open {
            path: path.to_owned(),
            version: self.newest.version(),
            items: items.into(),
            outside_crates: self.outside_crates,
        }
    }
}

/// For each cargo problem, a native problem that is the same mistake (rule 6.4.1). Both lists are sorted by start,
/// and both belong to `text`. A wrong join hides a mistake, so an unclear case does not join.
fn twins(
    native: &[Diagnostic],
    cargo: &[(Diagnostic, bool)],
    text: &Snapshot,
) -> Vec<Option<usize>> {
    let mut open = Vec::new();
    let mut next = 0;
    let mut twins: Vec<_> = (cargo.iter())
        .map(|(cargo, _)| {
            while let Some(item) = native.get(next)
                && item.range.start <= cargo.range.end
            {
                open.push(next);
                next += 1;
            }
            // The next cargo problems start later.
            open.retain(|&index| native[index].range.end >= cargo.range.start);
            (open.iter().copied()).find(|&index| {
                let native = &native[index];
                let errors =
                    native.severity == Severity::Error && cargo.severity == Severity::Error;
                native.range.start <= cargo.range.end
                    && (same_code(native, cargo) || errors && native.range == cargo.range)
            })
        })
        .collect();
    // For an argument too many (E0061), rustc marks the name of the function and rust-analyzer the extra argument.
    // On the line, each list must have one problem of the code without a twin.
    let mut taken = vec![false; native.len()];
    twins
        .iter()
        .flatten()
        .for_each(|&index| taken[index] = true);
    for (index, (item, _)) in cargo.iter().enumerate() {
        if twins[index].is_some() {
            continue;
        }
        let line = text.line_range(text.point(item.range.start).line);
        let natives = native.partition_point(|native| native.range.start < line.start)
            ..native.partition_point(|native| native.range.start <= line.end);
        let cargos = cargo.partition_point(|(cargo, _)| cargo.range.start < line.start)
            ..cargo.partition_point(|(cargo, _)| cargo.range.start <= line.end);
        let mut free = natives.filter(|&other| !taken[other] && same_code(&native[other], item));
        let alone = (cargos
            .filter(|&other| twins[other].is_none() && same_code(&cargo[other].0, item)))
        .count()
            == 1;
        if let (Some(other), None, true) = (free.next(), free.next(), alone) {
            twins[index] = Some(other);
        }
    }
    twins
}

fn same_code(native: &Diagnostic, cargo: &Diagnostic) -> bool {
    let name = |item: &Diagnostic| item.code.as_ref().map(|code| code.name.clone());
    native.code.is_some() && name(native) == name(cargo)
}

/// Section 7: a message or a full text keeps at most 64 KB, cut at a line end.
fn cut(text: &str) -> Arc<str> {
    const MAX: usize = 64 * 1024;
    if text.len() <= MAX {
        return text.into();
    }
    let lines = text.as_bytes()[..MAX]
        .iter()
        .rposition(|&byte| byte == b'\n');
    text[..lines.unwrap_or_else(|| text.floor_char_boundary(MAX))].into()
}

fn syntax_error(item: &Diagnostic) -> bool {
    item.code
        .as_ref()
        .is_some_and(|code| &*code.name == "syntax-error")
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

/// The places of the server. The column is in its units: bytes for rust-analyzer, which counts in UTF-8. `At::Disk`
/// keeps them, and the contract says bytes: a server that counts in UTF-16 needs a conversion with the file on disk.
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
    /// The count of problems in the push, with the hints that `items` drops.
    wires: usize,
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

/// During a check, rust-analyzer pushes the lists again, each time longer. A shorter list than the last one taken
/// waits until the check ends, else the marks blink.
fn shrinks(cargo: &HashMap<PathBuf, Pushed>, path: &Path, waiting: &Waiting) -> bool {
    waiting.items.len() < cargo.get(path).map_or(0, |pushed| pushed.wires)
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
    /// From a begin of a check until an end that no begin follows.
    checking: bool,
    /// An end that a begin can still follow, with the time of the end or of the last push after it, and the process of
    /// the check.
    ended: Option<(Instant, u64)>,
    /// The newest process that sent a push, a check or a state.
    generation: u64,
    /// Sets for the editor, until the next delivery.
    out: HashMap<PathBuf, FileDiagnostics>,
    deliver_checked: bool,
}

impl State {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            docs: HashMap::new(),
            cargo: HashMap::new(),
            waiting: HashMap::new(),
            pullable: false,
            quiet: Instant::now(),
            counter: 0,
            checked: false,
            checking: false,
            ended: None,
            generation: 0,
            out: HashMap::new(),
            deliver_checked: false,
        }
    }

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
                    self.process(generation);
                    if let Some((at, _)) = &mut self.ended {
                        *at = now;
                    }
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
            Event::CheckBegin { generation } => {
                self.process(generation);
                self.ended = None;
                if self.checking {
                    // The last check stopped. Its short lists are not complete, and the new check pushes again.
                    let cargo = &self.cargo;
                    self.waiting
                        .retain(|path, waiting| !shrinks(cargo, path, waiting));
                }
                // The pushes so far belong to the old text.
                self.apply(None);
                for doc in self.docs.values_mut() {
                    doc.checked = doc.disk.clone();
                    doc.syntax = doc.native.iter().any(syntax_error);
                }
                self.checking = true;
            }
            Event::CheckEnd { generation } => {
                self.process(generation);
                self.ended = Some((now, generation));
            }
            Event::Pullable {
                pullable,
                generation,
            } => {
                self.process(generation);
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
                    doc.native.clear();
                    doc.cargo.clear();
                    doc.outside_crates = false;
                    doc.pull = None;
                    doc.old = false;
                    if mem::take(&mut doc.shown) {
                        let path = path.clone();
                        self.out
                            .insert(path.clone(), FileDiagnostics::Gone { path });
                    }
                }
                for (path, pushed) in self.cargo.drain() {
                    if !pushed.items.is_empty() && !self.docs.contains_key(&path) {
                        self.out
                            .insert(path.clone(), FileDiagnostics::Gone { path });
                    }
                }
                self.waiting.clear();
                self.pullable = false;
                self.checking = false;
                self.ended = None;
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
            message: cut(&wire.message),
            full_text: (wire.data.as_ref())
                .and_then(|data| data.get("rendered")?.as_str())
                .map(cut),
            code: code(wire).map(|name| Code {
                name: name.into(),
                url: (wire.code_description.as_ref())
                    .map(|description| description.href.as_str().into()),
            }),
            related: related.into(),
            id: DiagnosticId(self.next()),
        }
    }

    /// When a push takes effect, if no newer push of its file comes. `None`: at the end of the check.
    fn due(&self, path: &Path, waiting: &Waiting) -> Option<Instant> {
        let waits = self.checking && shrinks(&self.cargo, path, waiting);
        (!waits).then_some(waiting.since + PUSH_WAIT)
    }

    /// Takes the pushes that are due, or all of them at the end of a check.
    fn apply(&mut self, now: Option<Instant>) {
        let ready: Vec<PathBuf> = (self.waiting.iter())
            .filter(|(path, waiting)| {
                now.is_none_or(|now| self.due(path, waiting).is_some_and(|due| now >= due))
            })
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
                wires: waiting.items.len(),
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

    /// A message of a new process. The check of the old one does not go on: it crashed, or a restart stopped it.
    fn process(&mut self, generation: u64) {
        if generation <= self.generation {
            return;
        }
        self.generation = generation;
        match self.ended {
            Some((_, old)) => self.end(old),
            None if self.checking => {
                // If cargo cannot start, the new process sends no begin and no end.
                let cargo = &self.cargo;
                self.waiting
                    .retain(|path, waiting| !shrinks(cargo, path, waiting));
                self.checking = false;
            }
            None => {}
        }
    }

    /// The end of a check that no begin followed.
    fn end(&mut self, generation: u64) {
        self.ended = None;
        self.checking = false;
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
        if let Some((at, generation)) = self.ended
            && now >= at + STOP_WAIT
        {
            self.end(generation);
        }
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
        let push = (self.waiting.iter())
            .filter_map(|(path, waiting)| self.due(path, waiting))
            .min();
        let end = self.ended.map(|(at, _)| at + STOP_WAIT);
        let wants = match self.docs.values().find(|doc| doc.pull.is_some()) {
            Some(busy) => busy.old,
            None => self.docs.values().any(|doc| doc.old),
        };
        let pull = (self.pullable && wants).then(|| self.quiet + QUIET);
        push.into_iter().chain(pull).chain(end).min()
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
    let mut state = State::new(root);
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use verstack_text::Document;

    use super::*;
    use crate::{
        process::Launcher,
        server::{Config, Locked, Log, Program, Timeouts},
    };

    /// rust-analyzer stops a check when a save comes, and sends its end like any other. During a check its lists of a
    /// file grow, so the lists of a stopped check are not complete.
    #[test]
    fn a_stopped_check_shows_no_short_list() {
        let config = Config {
            name: "test".into(),
            program: Program::RustAnalyzer,
            args: Vec::new(),
            root: "/p".into(),
            env: Vec::new(),
            settings: Value::Null,
            language_id: "rust".into(),
            extensions: Vec::new(),
            log: PathBuf::new(),
            timeouts: Timeouts::default(),
        };
        let log = Log {
            file: Mutex::new(None),
            start: Instant::now(),
        };
        let inner = Inner {
            config,
            launcher: Launcher::new(),
            log: Arc::new(log),
            orders: mpsc::channel().0,
            diagnostics: mpsc::channel().0,
            state: Mutex::new(Locked::new()),
        };
        let mut state = State::new("/p".into());
        let start = Instant::now();
        // The count of problems of the file in the set that `lsp` sends at `ms`.
        let mut at = |ms: u64, event: Option<Event>| {
            let now = start + Duration::from_millis(ms);
            if let Some(event) = event {
                state.handle(event, &inner, now);
            }
            state.work(&inner, now);
            match state.out.remove(Path::new("/p/a.rs")) {
                Some(FileDiagnostics::Disk { items, .. }) => Some(items.len()),
                None => None,
                Some(_) => panic!("the file is not open"),
            }
        };
        let push_from = |generation: u64, count: usize| {
            let problem = r#"{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"message":"m"}"#;
            let problems = vec![problem; count].join(",");
            let params = format!(r#"{{"uri":"file:///p/a.rs","diagnostics":[{problems}]}}"#);
            Some(Event::Push {
                generation,
                encoding: Encoding::Utf8,
                params: RawValue::from_string(params).unwrap(),
            })
        };
        let push = |count| push_from(1, count);
        let begin = || Some(Event::CheckBegin { generation: 1 });
        let end = || Some(Event::CheckEnd { generation: 1 });
        // The last check found 3 problems.
        at(0, begin());
        at(10, push(3));
        at(20, end());
        assert_eq!(at(320, None), Some(3));
        // A save begins a check, and its first list is short.
        assert_eq!(at(1000, begin()), None);
        assert_eq!(at(1010, push(1)), None);
        assert_eq!(at(1200, None), None, "a short list waits for the end");
        // Another save stops it. A push of the stopped check comes after its end, and the next begin 230 ms later.
        assert_eq!(at(1300, end()), None);
        assert_eq!(at(1400, push(2)), None);
        assert_eq!(at(1610, None), None, "a push after an end makes it wait");
        assert_eq!(at(1630, begin()), None);
        // The new check ends.
        assert_eq!(at(1700, push(1)), None);
        assert_eq!(at(2000, end()), None);
        assert_eq!(
            at(2300, None),
            Some(1),
            "the end of the check takes the short list"
        );
        // A crash in a check. The next process cannot start cargo: it pushes an empty list, and no begin or end.
        assert_eq!(at(3000, begin()), None);
        assert_eq!(at(3010, push_from(2, 0)), None);
        assert_eq!(at(3110, None), Some(0), "a new process ends the old check");
    }

    /// Section 6.4: rust-analyzer and cargo find many mistakes both, and their places can differ.
    #[test]
    fn one_mistake_has_one_mark() {
        let snapshot = Document::new("foo(1, 2);\nlet x: u8 = \"\";\nuse(v);\n{\n").snapshot();
        let problem = |line, columns: Range<usize>, code: Option<&str>| Diagnostic {
            range: Point {
                line,
                column: columns.start,
            }..Point {
                line,
                column: columns.end,
            },
            severity: Severity::Error,
            unused: false,
            deprecated: false,
            message: "".into(),
            full_text: None,
            code: code.map(|name| Code {
                name: name.into(),
                url: None,
            }),
            related: Arc::from([]),
            id: DiagnosticId(0),
        };
        let marks = |doc: &Doc| {
            let FileDiagnostics::Open { items, .. } = doc.set(Path::new("/a.rs")) else {
                unreachable!("an open document");
            };
            (items.iter())
                .map(|item| (item.range.clone(), item.full_text.is_some()))
                .collect::<Vec<_>>()
        };
        let mut doc = Doc::new(snapshot.clone(), snapshot.clone(), Instant::now());
        let cargo = [
            problem(0, 0..3, Some("E0061")),
            problem(1, 12..14, Some("E0308")),
            problem(2, 4..5, Some("E0382")),
            problem(3, 1..1, None),
        ];
        let cargo = cargo.map(|item| Diagnostic {
            full_text: Some("rustc".into()),
            ..item
        });
        doc.cargo_from(&snapshot, Encoding::Utf8, &cargo);
        // An argument too many: rustc marks the name, rust-analyzer the extra argument. Only cargo finds a borrow
        // error.
        let too_many = problem(0, 7..9, Some("E0061"));
        let native = [
            too_many.clone(),
            problem(1, 12..14, Some("E0308")),
            problem(3, 0..1, Some("syntax-error")),
        ];
        assert!(doc.native_from(&snapshot, Encoding::Utf8, &native));
        let all = [
            (7..9, true),
            (23..25, true),
            (31..32, true),
            (35..36, false),
        ];
        assert_eq!(marks(&doc), all);
        // The person fixes the type and the brace: the cargo copies go too, until the next check.
        assert!(doc.native_from(&snapshot, Encoding::Utf8, &[too_many]));
        assert_eq!(marks(&doc), [(7..9, true), (31..32, true)]);
        // One line and one code: the cargo problems, the native problems, the marks.
        let line = Document::new(&"a".repeat(200)).snapshot();
        let cases: [[&[(usize, usize)]; 3]; 4] = [
            // rust-analyzer finds only the first of two mistakes.
            [&[(10, 15), (50, 55)], &[(10, 15)], &[(10, 15), (50, 55)]],
            // The outer problem reaches far, and the inner one does not touch the native problem.
            [&[(0, 100), (10, 15)], &[(90, 95)], &[(10, 15), (90, 95)]],
            // Two calls with an argument too many, and only one list has both: not clear.
            [
                &[(0, 3), (20, 23)],
                &[(27, 29)],
                &[(0, 3), (20, 23), (27, 29)],
            ],
            [&[(0, 3)], &[(7, 9), (27, 29)], &[(0, 3), (7, 9), (27, 29)]],
        ];
        for [cargo, native, expected] in cases {
            let problems = |ranges: &[(usize, usize)]| {
                (ranges.iter())
                    .map(|&(start, end)| problem(0, start..end, Some("E0308")))
                    .collect::<Vec<_>>()
            };
            let mut doc = Doc::new(line.clone(), line.clone(), Instant::now());
            doc.cargo_from(&line, Encoding::Utf8, &problems(cargo));
            assert!(doc.native_from(&line, Encoding::Utf8, &problems(native)));
            let ranges: Vec<_> = (marks(&doc).into_iter())
                .map(|(range, _)| (range.start, range.end))
                .collect();
            assert_eq!(ranges, expected, "cargo {cargo:?}, native {native:?}");
        }
    }
}
