//! Go to Declaration, Type Declaration and Implementation, Show Usages, Back and Forward: sections 2 and 4 of
//! `docs/specs/navigation.md`. The questions run in the tab, the opening rules and the history in the workspace. This
//! module has the actions and makes the rows of the chooser of places.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::SharedString;
use verstack_editor::offset_in;
use verstack_language::{At, Place, Question};
use verstack_text::{Document, Patch, Point, Snapshot, Version};

gpui_kit::actions!(
    verstack,
    [
        GoToDeclaration,
        GoToTypeDeclaration,
        GoToImplementation,
        ShowUsages,
        Back,
        Forward
    ]
);

/// A line longer than this many characters shows only [`SIDE`] characters on each side of the name.
const LONG: usize = 200;
const SIDE: usize = 100;

/// A row of the chooser for one place, made off the UI thread.
pub struct Target {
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
    /// An open document: its text now, and the patches after each version of its places.
    Open {
        snapshot: Snapshot,
        since: Vec<(Version, Option<Vec<Arc<Patch>>>)>,
    },
    /// The file on disk.
    Disk,
}

/// What the UI thread finds once for each file of the places.
pub struct FileOf {
    pub text: Text,
    pub detail: SharedString,
    pub project: bool,
}

impl FileOf {
    /// `library`: the name of the library of the file, if it is one.
    pub fn new(path: &Path, text: Text, root: Option<&Path>, library: Option<String>) -> Self {
        let relative = root.and_then(|root| path.strip_prefix(root).ok());
        let detail = match (relative, library) {
            (Some(relative), _) => relative.display().to_string(),
            (None, Some(library)) => library,
            (None, None) => path.display().to_string(),
        };
        FileOf {
            text,
            detail: detail.into(),
            project: relative.is_some(),
        }
    }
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
    for (path, indexes) in by_file {
        match files.get(path).map(|file| &file.text) {
            Some(Text::Open { snapshot, since }) => {
                for ix in indexes {
                    lines[ix] = read_open(snapshot, since, &places[ix].at);
                }
            }
            Some(Text::Disk) | None => read_disk(path, &places, indexes, &mut lines),
        }
    }
    let mut targets: Vec<Target> = places
        .into_iter()
        .zip(lines)
        .map(|(place, (line, text, name))| {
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
    targets.sort_by(|a, b| {
        (!a.project, &a.place.path, a.line).cmp(&(!b.project, &b.place.path, b.line))
    });
    targets
}

/// The line of a place in an open document, in its text of now.
fn read_open(
    snapshot: &Snapshot,
    since: &[(Version, Option<Vec<Arc<Patch>>>)],
    at: &At,
) -> (Option<usize>, String, Range<usize>) {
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
    let line = snapshot.point(start).line;
    let range = snapshot.line_range(line);
    let end = snapshot.clip(start.saturating_add(len).min(range.end));
    let text = snapshot.text(range.clone());
    let (text, name) = cut(&text, start - range.start..end - range.start);
    (Some(line), text, name)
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
