//! Go to Declaration, Type Declaration and Implementation, Show Usages, Find Usages, the usages in the file, Back
//! and Forward: sections 2, 4, 5 and 6 of `docs/specs/navigation.md`. The questions run in the tab and in the Find tool window, the opening rules
//! and the history in the workspace. This module has the actions and makes the rows of the places.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, EntityId, SharedString};
use verstack_editor::offset_in;
use verstack_language::{At, LanguageService, Origin, Place, Question};
use verstack_text::{Document, Patch, Point, Snapshot, Version};

use crate::documents::Documents;

gpui_kit::actions!(
    verstack,
    [
        GoToDeclaration,
        GoToTypeDeclaration,
        GoToImplementation,
        ShowUsages,
        FindUsages,
        FindUsagesInFile,
        HighlightUsagesInFile,
        NextOccurrence,
        PreviousOccurrence,
        Back,
        Forward
    ]
);

/// A line longer than this many characters shows only [`SIDE`] characters on each side of the name.
const LONG: usize = 200;
const SIDE: usize = 100;

/// A row for one place, made off the UI thread.
pub struct Target {
    /// In an open document, the place is in the text that was read: [`At::Open`] at its version.
    pub place: Place,
    /// From 0. `None`: the place is in a document that closed.
    pub line: Option<usize>,
    /// The line from 1, or nothing.
    pub number: SharedString,
    /// The line without its indent. Empty if the file cannot be read, or if it is shorter now.
    pub text: SharedString,
    /// The name in `text`.
    pub name: Range<usize>,
    /// The path from the project root, else the library name, else the whole path.
    pub detail: SharedString,
    /// The file is in the project: such rows come first.
    project: bool,
}

/// Where the lines of the places of one file come from.
pub enum Text {
    /// An open document: its buffer, its text now, and the patches after each version of its places.
    Open {
        buffer: EntityId,
        snapshot: Snapshot,
        since: Vec<(Version, Option<Vec<Arc<Patch>>>)>,
    },
    /// The file on disk.
    Disk,
}

/// What the UI thread finds once for each file of the places.
pub struct FileOf {
    pub text: Text,
    /// Of a row: the path from the project root, else the library name, else the whole path.
    pub detail: SharedString,
    /// Of a group: the folder from the project root, else the library name, else the whole folder.
    pub folder: SharedString,
    pub project: bool,
}

impl FileOf {
    /// `library`: the name of the library of the file, if it is one.
    pub fn new(path: &Path, text: Text, root: Option<&Path>, library: Option<String>) -> Self {
        let relative = root.and_then(|root| path.strip_prefix(root).ok());
        let folder = |path: &Path| path.parent().unwrap_or(path).display().to_string();
        let (detail, folder) = match (relative, library) {
            (Some(relative), _) => (relative.display().to_string(), folder(relative)),
            (None, Some(library)) => (library.clone(), library),
            (None, None) => (path.display().to_string(), folder(path)),
        };
        FileOf {
            text,
            detail: detail.into(),
            folder: folder.into(),
            project: relative.is_some(),
        }
    }
}

/// What the UI thread finds once for each file of the places: the text of an open document with the patches after
/// the versions of its places, the library, the path from the root.
pub fn files_of(
    places: &[Place],
    documents: &Documents,
    service: Option<&dyn LanguageService>,
    root: Option<&Path>,
    cx: &App,
) -> HashMap<PathBuf, FileOf> {
    let mut files: HashMap<PathBuf, FileOf> = HashMap::new();
    for place in places {
        let file = match files.get_mut(&place.path) {
            Some(file) => file,
            None => {
                let text = match documents.find(&place.path, cx) {
                    Some(open) => {
                        let buffer = open.read(cx).buffer();
                        Text::Open {
                            buffer: buffer.entity_id(),
                            snapshot: buffer.read(cx).snapshot(),
                            since: Vec::new(),
                        }
                    }
                    None => Text::Disk,
                };
                let library = match service.map(|service| service.origin(&place.path)) {
                    Some(Origin::Library(name)) => Some(name),
                    _ => None,
                };
                let file = FileOf::new(&place.path, text, root, library);
                files.entry(place.path.clone()).or_insert(file)
            }
        };
        // The patches after each version of the places, usually one.
        if let (Text::Open { since, .. }, At::Open { version, .. }) = (&mut file.text, &place.at)
            && !since.iter().any(|(seen, _)| seen == version)
            && let Some(open) = documents.find(&place.path, cx)
        {
            let patches = open
                .read(cx)
                .buffer()
                .read(cx)
                .document()
                .patches_since(*version);
            since.push((*version, patches));
        }
    }
    files
}

/// The rows of the places in the order of 2.3: files of the project first, then other files; by path; by line. It
/// reads each file once, so call it off the UI thread. A file that cannot be read gives rows without text.
pub fn rows(places: Vec<Place>, files: &HashMap<PathBuf, FileOf>) -> Vec<Target> {
    let mut by_file: HashMap<&Path, Vec<usize>> = HashMap::new();
    for (ix, place) in places.iter().enumerate() {
        by_file.entry(&place.path).or_default().push(ix);
    }
    let mut lines: Vec<(Option<usize>, String, Range<usize>)> =
        vec![(None, String::new(), 0..0); places.len()];
    let mut read: Vec<Option<At>> = vec![None; places.len()];
    for (path, indexes) in by_file {
        match files.get(path).map(|file| &file.text) {
            Some(Text::Open {
                snapshot, since, ..
            }) => {
                for ix in indexes {
                    let range = read_open(snapshot, since, &places[ix].at);
                    let (line, text, name) = line_at(snapshot, range.clone());
                    lines[ix] = (Some(line), text, name);
                    read[ix] = Some(At::Open {
                        version: snapshot.version(),
                        range,
                    });
                }
            }
            Some(Text::Disk) | None => read_disk(path, &places, indexes, &mut lines),
        }
    }
    let mut targets: Vec<Target> = places
        .into_iter()
        .zip(lines)
        .zip(read)
        .map(|((mut place, (line, text, name)), read)| {
            if let Some(at) = read {
                place.at = at;
            }
            let file = files.get(&place.path);
            Target {
                line,
                number: line.map_or(SharedString::default(), |line| {
                    (line + 1).to_string().into()
                }),
                text: text.into(),
                name,
                detail: file.map_or_else(
                    || place.path.display().to_string().into(),
                    |file| file.detail.clone(),
                ),
                project: file.is_some_and(|file| file.project),
                place,
            }
        })
        .collect();
    // In one file all places are open or all on disk, so the start orders the places of one line.
    let start = |at: &At| match at {
        At::Open { range, .. } => range.start,
        At::Disk { range } => range.start.column,
    };
    targets.sort_by(|a, b| {
        (!a.project, &a.place.path, a.line, start(&a.place.at)).cmp(&(
            !b.project,
            &b.place.path,
            b.line,
            start(&b.place.at),
        ))
    });
    targets
}

/// The range of a place in an open document, in its text of now. It ends on the line where it starts.
fn read_open(
    snapshot: &Snapshot,
    since: &[(Version, Option<Vec<Arc<Patch>>>)],
    at: &At,
) -> Range<usize> {
    let patches = match at {
        At::Open { version, .. } => since
            .iter()
            .find(|(seen, _)| seen == version)
            .and_then(|(_, patches)| patches.as_deref()),
        At::Disk { .. } => None,
    };
    let start = offset_in(snapshot, patches, at);
    // The numbers come from another process.
    let len = match at {
        At::Open { range, .. } => range.len(),
        At::Disk { range } if range.end.line == range.start.line => {
            range.end.column.saturating_sub(range.start.column)
        }
        At::Disk { .. } => 0,
    };
    let line = snapshot.line_range(snapshot.point(start).line);
    start..snapshot.clip(start.saturating_add(len).min(line.end))
}

/// The name at the caret for titles and hints: the word that touches `offset`, on the right first. Without a word,
/// the other visible characters on the right; at whitespace, nothing.
pub fn name_at(snapshot: &Snapshot, offset: usize) -> Range<usize> {
    let offset = snapshot.clip(offset.min(snapshot.len()));
    let first = |run: &Range<usize>| snapshot.text(run.clone()).chars().next();
    let word = |run: &Range<usize>| first(run).is_some_and(|c| c.is_alphanumeric() || c == '_');
    let right = snapshot.run_at(offset);
    if right.start <= offset && offset < right.end && word(&right) {
        return right;
    }
    // At the end of a line `run_at` gives the run on the left; on another line it does not touch `offset`.
    let left = snapshot.run_at(snapshot.previous_caret(offset));
    if left.end == offset && word(&left) {
        return left;
    }
    match first(&right) {
        Some(c) if right.start <= offset && !c.is_whitespace() => right,
        _ => offset..offset,
    }
}

/// The line of `range` from 0, and its text without the indent with the range in it.
pub fn line_at(snapshot: &Snapshot, range: Range<usize>) -> (usize, String, Range<usize>) {
    let line = snapshot.point(range.start).line;
    let bounds = snapshot.line_range(line);
    let end = range.end.clamp(range.start, bounds.end);
    let text = snapshot.text(bounds.clone());
    let (text, name) = cut(&text, range.start - bounds.start..end - bounds.start);
    (line, text, name)
}

/// The lines of the places in one file on disk, in one walk through its text.
fn read_disk(
    path: &Path,
    places: &[Place],
    mut indexes: Vec<usize>,
    lines: &mut [(Option<usize>, String, Range<usize>)],
) {
    let point = |ix: usize| match &places[ix].at {
        At::Disk { range } => Some(range),
        At::Open { .. } => None,
    };
    // A place in a document that closed since the answer has no line.
    indexes.retain(|&ix| point(ix).is_some());
    indexes.sort_by_key(|&ix| point(ix).map(|range| range.start.line));
    for &ix in &indexes {
        lines[ix].0 = point(ix).map(|range| range.start.line);
    }
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut walk = text.split('\n');
    let (mut at, mut line) = (0, walk.next());
    for ix in indexes {
        let Some(range) = point(ix) else {
            continue;
        };
        while at < range.start.line && line.is_some() {
            line = walk.next();
            at += 1;
        }
        let Some(line) = line else {
            break;
        };
        let column = |point: &Point| floor(line, point.column);
        let end = match range.end.line == range.start.line {
            true => column(&range.end),
            false => line.len(),
        };
        let start = column(&range.start).min(end);
        let (text, name) = cut(line, start..end);
        lines[ix].1 = text;
        lines[ix].2 = name;
    }
}

/// The noun of the empty text of the chooser: "No declarations match …".
pub fn noun(question: Question) -> &'static str {
    match question {
        Question::Implementation => "implementations",
        Question::Usages => "usages",
        _ => "declarations",
    }
}

/// The title of the list of places, as the header of Find: "Usages of “target”: 3".
pub fn title(question: Question, name: &str, count: usize) -> String {
    let what = match question {
        Question::Implementation => "Implementations",
        Question::Usages => "Usages",
        _ => "Declarations",
    };
    format!("{what} of “{name}”: {}", number(count))
}

/// A count with a comma between groups of three digits: 10,001.
pub fn number(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (ix, digit) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The text of a line without its indent, with the range of the name in it. A long line keeps [`SIDE`] characters on
/// each side of the name, cut at the edges of grapheme clusters.
fn cut(line: &str, name: Range<usize>) -> (String, Range<usize>) {
    let line = line.trim_end_matches(['\n', '\r']);
    let name = name.start.min(line.len())..name.end.min(line.len());
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut start = indent.min(name.start);
    let mut end = line.len();
    if line[start..].chars().count() > LONG {
        let snapshot = Document::new(line).snapshot();
        let (mut left, mut right) = (name.start, name.end);
        for _ in 0..SIDE {
            left = snapshot.previous_caret(left).max(start);
            right = snapshot.next_caret(right);
        }
        (start, end) = (left, right);
    }
    let text = line[start..end].to_owned();
    (text, name.start - start..name.end - start)
}

/// The largest char boundary of `line` at `column` or before it.
fn floor(line: &str, column: usize) -> usize {
    let mut column = column.min(line.len());
    while !line.is_char_boundary(column) {
        column -= 1;
    }
    column
}

#[cfg(test)]
mod tests {
    use verstack_text::Document;

    use super::name_at;

    /// The title of the chooser said “ ” with the caret after the name: the run on the right was the space.
    #[test]
    fn the_name_touches_the_caret_on_either_side() {
        let snapshot = Document::new("let mut n = 0;\nn+1").snapshot();
        let name = |offset| snapshot.text(name_at(&snapshot, offset)).into_owned();
        assert_eq!(name(9), "n");
        assert_eq!(name(8), "n");
        assert_eq!(name(5), "mut");
        assert_eq!(name(10), "=");
        assert_eq!(name(15), "n");
        assert_eq!(name(16), "n");
        assert_eq!(name(17), "1");
    }
}
