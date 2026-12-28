//! The model of the Project tool window, without GPUI: section 2 of `docs/specs/window.md`.
//!
//! A folder is listed when it expands the first time, on a background thread ([`Job::run`]). It
//! stays listed after it collapses, and a report of the watcher lists it again ([`Tree::changed`]),
//! so it stays current. The rows are built again from the listings when one of them changed. The
//! selection and the first visible row are kept by path, never by index, so a change on disk does
//! not move them.
//!
//! The tree keeps the state of a folder that went away. A tool that deletes a folder and makes it
//! again, as `rm -rf gen && mkdir gen` does, thus does not collapse it. The watcher reports the new
//! folder, so its old listing does not stay.
//!
//! The view calls [`Tree::refresh`] first in each frame and in each command, as an editor calls
//! `sync`.
//!
//! Select In ([`Tree::reveal`]) can wait for listings of the folders above the file. A command of
//! the person before the end stops it, so a late reveal does not take the selection back.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    ffi::OsStr,
    fs, mem,
    path::{Path, PathBuf},
    sync::Arc,
};

use verstack_project::{self as project, Change};

use crate::documents::reason;

pub struct Tree {
    root: Arc<Path>,
    root_name: Arc<str>,
    /// Each folder that was expanded once, also folders that went away.
    folders: HashMap<Arc<Path>, Folder>,
    /// The folders behind a link: their paths in the tree, by their real paths. The watcher reports
    /// real paths.
    links: HashMap<Arc<Path>, Vec<Arc<Path>>>,
    rows: Vec<Row>,
    /// The rows are older than the folders.
    dirty: bool,
    /// Always a file or a folder row, or nothing.
    selected: Option<Arc<Path>>,
    selected_ix: Option<usize>,
    /// The path that Select In shows when the listings of the folders above it end.
    revealing: Option<Arc<Path>>,
    /// Select In selected its row, and the view did not scroll to it yet.
    revealed: bool,
}

struct Folder {
    expanded: bool,
    content: Content,
    /// A listing runs. Only one runs at a time.
    running: bool,
    /// A report came while the listing ran, so the listing can be old: list once more.
    again: bool,
    /// The first listing runs long enough to show "Loading…".
    loading: bool,
    /// The real path, if it is not the path in the tree.
    real: Option<Arc<Path>>,
}

enum Content {
    Unknown,
    /// Folders first, then files, as `project::list` sorts them.
    Entries(Arc<[Entry]>),
    Failed(Arc<str>),
}

/// One entry of a folder.
#[derive(Clone)]
struct Entry {
    name: Arc<str>,
    path: Arc<Path>,
    is_folder: bool,
}

/// One visible row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// For [`Kind::Loading`] and [`Kind::Failed`], the folder above the row.
    pub path: Arc<Path>,
    pub name: Arc<str>,
    pub depth: usize,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder {
        expanded: bool,
    },
    /// The first listing of the folder above runs for more than 300 ms.
    Loading,
    /// The folder above cannot be read, for this reason: "Cannot read: ‹reason›".
    Failed(Arc<str>),
}

/// A listing to run on a background thread.
pub struct Job {
    folder: Arc<Path>,
    old: Option<Arc<[Entry]>>,
}

/// The result of a [`Job`], for [`Tree::listed`].
pub struct Done {
    folder: Arc<Path>,
    listing: Listing,
    real: Option<Arc<Path>>,
}

enum Listing {
    /// The same entries as before the job.
    Same,
    New(Arc<[Entry]>),
    Failed(Arc<str>),
}

impl Tree {
    /// A tree with the root expanded, and the listing of the root to run. `root` must be a real
    /// path, because the watcher reports real paths.
    pub fn new(root: PathBuf) -> (Self, Option<Job>) {
        let root_name = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into();
        let root: Arc<Path> = root.into();
        let mut tree = Self {
            root: root.clone(),
            root_name,
            folders: HashMap::new(),
            links: HashMap::new(),
            rows: Vec::new(),
            dirty: true,
            selected: None,
            selected_ix: None,
            revealing: None,
            revealed: false,
        };
        let job = tree.expand(&root);
        (tree, job)
    }

    /// The rows as the last [`Tree::refresh`] built them.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The paths in the tree of the file at a real path: the path itself, and its paths behind links.
    pub fn paths_of(&self, real: &Path) -> Vec<PathBuf> {
        let mut paths = vec![real.to_path_buf()];
        for (link, trees) in &self.links {
            if let Ok(rest) = real.strip_prefix(link) {
                paths.extend(trees.iter().map(|tree| tree.join(rest)));
            }
        }
        paths
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_ix
    }

    /// Builds the rows again if a folder changed. `top` is the first visible row of the old rows.
    /// Gives its new index if it moved, so that the view keeps it at its place (2.5.5). If it was
    /// removed, gives `None`.
    pub fn refresh(&mut self, top: usize) -> Option<usize> {
        if !self.dirty {
            return None;
        }
        // "Loading…" and "Cannot read" have no path of their own, so the next file or folder holds
        // the place.
        let anchor = self
            .rows
            .iter()
            .enumerate()
            .skip(top)
            .find(|(_, row)| row.is_entry())
            .map(|(ix, row)| (row.path.clone(), ix - top));
        self.rebuild();
        let (path, above) = anchor?;
        let new_top = self.index_of(&path)?.saturating_sub(above);
        (new_top != top).then_some(new_top)
    }

    /// Expands a folder row. Gives the listing to run if the folder was never listed, or could not
    /// be read.
    pub fn expand(&mut self, path: &Path) -> Option<Job> {
        let path = self.folder_arc(path)?;
        let folder = self.folders.entry(path.clone()).or_insert_with(Folder::new);
        folder.expanded = true;
        self.dirty = true;
        match folder.content {
            Content::Unknown | Content::Failed(_) => self.start(&path),
            Content::Entries(_) => None,
        }
    }

    /// Collapses a folder. A selection inside it goes to the folder. The folder stays listed.
    pub fn collapse(&mut self, path: &Path) {
        let Some((path, folder)) = self.folders.get_key_value(path) else {
            return;
        };
        if !folder.expanded {
            return;
        }
        let path = path.clone();
        if let Some(folder) = self.folders.get_mut(&path) {
            folder.expanded = false;
        }
        self.dirty = true;
        if self
            .selected
            .as_deref()
            .is_some_and(|selected| inside(selected, &path))
        {
            self.selected = Some(path);
        }
    }

    /// Expands a collapsed folder, collapses an expanded one.
    pub fn toggle(&mut self, path: &Path) -> Option<Job> {
        self.revealing = None;
        if self.folders.get(path).is_some_and(|folder| folder.expanded) {
            self.collapse(path);
            None
        } else {
            self.expand(path)
        }
    }

    /// Selects a file or a folder row. Another path changes nothing.
    pub fn select(&mut self, path: &Path) {
        self.revealing = None;
        self.fresh();
        if let Some(ix) = self.index_of(path) {
            self.select_ix(ix);
        }
    }

    /// When the tool window gets focus: if no row is selected, the first row becomes selected.
    pub fn ensure_selection(&mut self) {
        self.fresh();
        if self.selected.is_none() {
            self.select_ix(0);
        }
    }

    /// ↓: the next file or folder row. The last row stays.
    pub fn select_next(&mut self) {
        self.revealing = None;
        self.fresh();
        let from = self.selected_ix.map_or(0, |ix| ix + 1);
        if let Some(ix) = (from..self.rows.len()).find(|&ix| self.rows[ix].is_entry()) {
            self.select_ix(ix);
        }
    }

    /// ↑: the previous file or folder row. The first row stays.
    pub fn select_previous(&mut self) {
        self.revealing = None;
        self.fresh();
        let to = self.selected_ix.unwrap_or(self.rows.len());
        if let Some(ix) = (0..to).rev().find(|&ix| self.rows[ix].is_entry()) {
            self.select_ix(ix);
        }
    }

    /// →: a collapsed folder expands; in an expanded folder its first row becomes selected.
    pub fn right(&mut self) -> Option<Job> {
        self.revealing = None;
        self.fresh();
        let ix = self.selected_ix?;
        let row = &self.rows[ix];
        match row.kind {
            Kind::Folder { expanded: false } => {
                let path = row.path.clone();
                self.expand(&path)
            }
            Kind::Folder { expanded: true } => {
                let depth = row.depth;
                if self
                    .rows
                    .get(ix + 1)
                    .is_some_and(|next| next.is_entry() && next.depth == depth + 1)
                {
                    self.select_ix(ix + 1);
                }
                None
            }
            _ => None,
        }
    }

    /// ←: an expanded folder collapses; on another row the folder above becomes selected.
    pub fn left(&mut self) {
        self.revealing = None;
        self.fresh();
        let Some(ix) = self.selected_ix else {
            return;
        };
        let row = &self.rows[ix];
        if row.kind == (Kind::Folder { expanded: true }) {
            let path = row.path.clone();
            self.collapse(&path);
        } else if let Some(parent) = self.rows[..ix]
            .iter()
            .rposition(|above| above.depth + 1 == row.depth)
        {
            self.select_ix(parent);
        }
    }

    /// Select In (2.4): expands the folders above the path and selects its row. A folder that is not
    /// listed, or whose listing runs, is listed first: [`Tree::listed`] goes on with the reveal. A
    /// path outside the root, or behind a folder that is gone, changes nothing.
    pub fn reveal(&mut self, path: &Path) -> Option<Job> {
        self.revealing = Some(path.into());
        self.advance()
    }

    /// True once after a reveal selected its row: then the view scrolls to it.
    pub fn take_revealed(&mut self) -> bool {
        mem::take(&mut self.revealed)
    }

    /// The next step of a reveal: the listing to wait for, or the end.
    fn advance(&mut self) -> Option<Job> {
        let target = self.revealing.clone()?;
        if !target.starts_with(&self.root) {
            self.revealing = None;
            return None;
        }
        let mut folders: Vec<&Path> = target
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(&self.root))
            .collect();
        folders.reverse();
        for folder in folders {
            let Some(folder) = self.folder_arc(folder) else {
                self.revealing = None;
                return None;
            };
            // A folder that cannot be read ends the reveal. A new listing of it would end in the
            // same place, again and again.
            let failed = self
                .folders
                .get(&folder)
                .is_some_and(|state| matches!(state.content, Content::Failed(_)) && !state.running);
            if failed {
                self.revealing = None;
                return None;
            }
            if let Some(job) = self.expand(&folder) {
                return Some(job);
            }
            let state = &self.folders[&folder];
            if state.running || !matches!(state.content, Content::Entries(_)) {
                return None;
            }
        }
        self.revealing = None;
        self.fresh();
        if let Some(ix) = self.index_of(&target) {
            self.select_ix(ix);
            self.revealed = true;
        }
        None
    }

    /// Call it 300 ms after a listing started: if the first listing of the folder still runs, it
    /// shows "Loading…".
    pub fn show_loading(&mut self, folder: &Path) {
        if let Some(state) = self.folders.get_mut(folder)
            && matches!(state.content, Content::Unknown)
            && state.running
            && !state.loading
        {
            state.loading = true;
            self.dirty = true;
        }
    }

    /// A report of the watcher, with real paths (2.5.2). Gives the listings to run.
    pub fn changed(&mut self, change: &Change) -> Vec<Job> {
        // Sorted, so that the same reports give the same jobs in the same order.
        let mut folders = BTreeSet::new();
        match change {
            Change::Everything => folders.extend(self.folders.keys().cloned()),
            Change::Paths(paths) => {
                for path in paths {
                    if path.file_name().is_some_and(hidden) {
                        continue;
                    }
                    if let Some(parent) = path.parent() {
                        self.matching(parent, &mut folders);
                    }
                    // A reported folder stands for all that is in it, also for the folders behind
                    // links into it.
                    if self.folders.contains_key(path.as_path())
                        || self.links.keys().any(|real| real.starts_with(path))
                    {
                        for (tree, state) in &self.folders {
                            let real = state.real.as_deref().unwrap_or(tree);
                            if tree.starts_with(path) || real.starts_with(path) {
                                folders.insert(tree.clone());
                            }
                        }
                    }
                }
            }
        }
        let mut jobs = Vec::new();
        for path in folders {
            match self.folders.get_mut(&path) {
                Some(folder) if folder.running => folder.again = true,
                Some(_) => jobs.extend(self.start(&path)),
                None => {}
            }
        }
        jobs
    }

    /// Applies the result of a listing (2.5.3, 2.5.4). Gives one more listing to run if a report
    /// came while it ran, and the next listing of a reveal.
    pub fn listed(&mut self, done: Done) -> Vec<Job> {
        let Done {
            folder: path,
            listing,
            real,
        } = done;
        // A folder behind a link that cannot be read keeps its real path, or takes it from its
        // parent. A report finds it so when the folder comes back.
        let real = real.or_else(|| {
            let state = self.folders.get(&path)?;
            state.real.clone().or_else(|| {
                let parent = self.folders.get(path.parent()?)?.real.as_ref()?;
                Some(parent.join(path.file_name()?).into())
            })
        });
        let Some(state) = self.folders.get_mut(&path) else {
            return Vec::new();
        };
        state.running = false;
        state.loading = false;
        let mut again = mem::take(&mut state.again);
        let old_real = mem::replace(&mut state.real, real.clone());
        if old_real != real {
            // Reports with the real path did not find the folder while this listing ran.
            again |= real.is_some();
            if let Some(old) = old_real {
                self.unlink(&old, &path);
            }
            if let Some(real) = real {
                self.links.entry(real).or_default().push(path.clone());
            }
        }
        match listing {
            Listing::Same => {}
            Listing::New(entries) => self.apply(&path, entries),
            Listing::Failed(reason) => {
                if let Some(state) = self.folders.get_mut(&path) {
                    state.content = Content::Failed(reason);
                }
                self.dirty = true;
                // Its rows went away.
                if self
                    .selected
                    .as_deref()
                    .is_some_and(|selected| inside(selected, &path))
                {
                    self.selected = Some(path.clone());
                }
            }
        }
        let mut jobs: Vec<Job> = again
            .then(|| self.start(&path))
            .flatten()
            .into_iter()
            .collect();
        jobs.extend(self.advance());
        jobs
    }

    /// The new entries of a listed folder.
    fn apply(&mut self, path: &Arc<Path>, entries: Arc<[Entry]>) {
        let Some(state) = self.folders.get_mut(path) else {
            return;
        };
        let old = match mem::replace(&mut state.content, Content::Entries(entries.clone())) {
            Content::Entries(old) => old,
            _ => Arc::from([]),
        };
        self.dirty = true;
        self.keep_selection(path, &old, &entries);
    }

    /// 2.5.4: if the selected row, or the folder that holds it, is gone from `folder`, the next row
    /// in the same folder becomes selected, else the previous row, else the folder.
    fn keep_selection(&mut self, folder: &Arc<Path>, old: &[Entry], new: &[Entry]) {
        let Some(selected) = self.selected.clone() else {
            return;
        };
        let Some(first) = selected
            .strip_prefix(folder)
            .ok()
            .and_then(|rest| rest.components().next())
        else {
            return;
        };
        let child = folder.join(first);
        match new.iter().find(|entry| same(&entry.path, &child)) {
            Some(entry) if entry.is_folder || same(&entry.path, &selected) => {}
            // A folder became a file at its place.
            Some(entry) => self.selected = Some(entry.path.clone()),
            None => {
                let exists: HashSet<&OsStr> =
                    new.iter().map(|entry| entry.path.as_os_str()).collect();
                let next = old
                    .iter()
                    .position(|entry| same(&entry.path, &child))
                    .and_then(|at| {
                        old[at + 1..]
                            .iter()
                            .chain(old[..at].iter().rev())
                            .find(|entry| exists.contains(entry.path.as_os_str()))
                    });
                self.selected =
                    Some(next.map_or_else(|| folder.clone(), |entry| entry.path.clone()));
            }
        }
    }

    /// Starts a listing of a folder, if none runs.
    fn start(&mut self, path: &Arc<Path>) -> Option<Job> {
        let folder = self.folders.get_mut(path)?;
        if folder.running {
            return None;
        }
        folder.running = true;
        let old = match &folder.content {
            Content::Entries(entries) => Some(entries.clone()),
            _ => None,
        };
        Some(Job {
            folder: path.clone(),
            old,
        })
    }

    /// The tree paths of the listed folders at a real path.
    fn matching(&self, real: &Path, out: &mut BTreeSet<Arc<Path>>) {
        if let Some((path, _)) = self.folders.get_key_value(real) {
            out.insert(path.clone());
        }
        if let Some(paths) = self.links.get(real) {
            out.extend(paths.iter().cloned());
        }
    }

    fn unlink(&mut self, real: &Arc<Path>, path: &Path) {
        if let Some(paths) = self.links.get_mut(real) {
            paths.retain(|link| !same(link, path));
            if paths.is_empty() {
                self.links.remove(real);
            }
        }
    }

    /// The path as the tree keeps it, if it is the root or a folder of a listed folder.
    fn folder_arc(&self, path: &Path) -> Option<Arc<Path>> {
        if let Some((path, _)) = self.folders.get_key_value(path) {
            return Some(path.clone());
        }
        if same(path, &self.root) {
            return Some(self.root.clone());
        }
        match &self.folders.get(path.parent()?)?.content {
            Content::Entries(entries) => entries
                .iter()
                .take_while(|entry| entry.is_folder)
                .find(|entry| same(&entry.path, path))
                .map(|entry| entry.path.clone()),
            _ => None,
        }
    }

    fn fresh(&mut self) {
        if self.dirty {
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        let rows = {
            // The expanded folders by their parent, so that most entries need no lookup.
            let mut expanded: HashMap<&Path, Vec<&Path>> = HashMap::new();
            for (path, folder) in &self.folders {
                if folder.expanded
                    && let Some(parent) = path.parent()
                {
                    expanded.entry(parent).or_default().push(path);
                }
            }
            let root_expanded = self
                .folders
                .get(&self.root)
                .is_some_and(|folder| folder.expanded);
            let mut rows = Vec::with_capacity(self.rows.len());
            rows.push(Row {
                path: self.root.clone(),
                name: self.root_name.clone(),
                depth: 0,
                kind: Kind::Folder {
                    expanded: root_expanded,
                },
            });
            if root_expanded {
                self.push_children(&self.root, 1, &expanded, &mut rows);
            }
            rows
        };
        self.rows = rows;
        self.dirty = false;
        self.selected_ix = self
            .selected
            .as_deref()
            .and_then(|path| self.index_of(path));
        debug_assert_eq!(self.selected.is_some(), self.selected_ix.is_some());
    }

    fn push_children(
        &self,
        folder: &Arc<Path>,
        depth: usize,
        expanded: &HashMap<&Path, Vec<&Path>>,
        rows: &mut Vec<Row>,
    ) {
        let Some(state) = self.folders.get(folder) else {
            return;
        };
        let placeholder = |kind| Row {
            path: folder.clone(),
            name: Arc::from(""),
            depth,
            kind,
        };
        match &state.content {
            Content::Unknown if state.loading => rows.push(placeholder(Kind::Loading)),
            Content::Unknown => {}
            Content::Failed(reason) => rows.push(placeholder(Kind::Failed(reason.clone()))),
            Content::Entries(entries) => {
                let open = expanded.get(&**folder).map_or(&[][..], Vec::as_slice);
                for entry in entries.iter() {
                    let is_open =
                        entry.is_folder && open.iter().any(|path| same(path, &entry.path));
                    rows.push(Row {
                        path: entry.path.clone(),
                        name: entry.name.clone(),
                        depth,
                        kind: if entry.is_folder {
                            Kind::Folder { expanded: is_open }
                        } else {
                            Kind::File
                        },
                    });
                    if is_open {
                        self.push_children(&entry.path, depth + 1, expanded, rows);
                    }
                }
            }
        }
    }

    fn select_ix(&mut self, ix: usize) {
        self.selected = Some(self.rows[ix].path.clone());
        self.selected_ix = Some(ix);
    }

    fn index_of(&self, path: &Path) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.is_entry() && same(&row.path, path))
    }
}

impl Folder {
    fn new() -> Self {
        Self {
            expanded: false,
            content: Content::Unknown,
            running: false,
            again: false,
            loading: false,
            real: None,
        }
    }
}

impl Row {
    /// A file or a folder: a row that can be selected.
    pub fn is_entry(&self) -> bool {
        matches!(self.kind, Kind::File | Kind::Folder { .. })
    }
}

impl Job {
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Lists the folder. It blocks: call it on a background thread.
    pub fn run(self) -> Done {
        let real = fs::canonicalize(&self.folder)
            .ok()
            .filter(|real| !same(real, &self.folder))
            .map(Arc::from);
        let listing = match project::list(&self.folder) {
            Ok(entries) => {
                // The old rows share the names and paths of the entries that stay, so the UI thread
                // does not free them: for 50,000 entries that takes 3 ms in a dev build.
                let old: HashMap<&str, &Entry> = self
                    .old
                    .iter()
                    .flat_map(|old| old.iter())
                    .map(|entry| (&*entry.name, entry))
                    .collect();
                let entries: Arc<[Entry]> = entries
                    .into_iter()
                    .map(|entry| match old.get(entry.name.as_str()) {
                        Some(&old) if old.is_folder == entry.is_folder => old.clone(),
                        _ => Entry {
                            name: entry.name.into(),
                            path: entry.path.into(),
                            is_folder: entry.is_folder,
                        },
                    })
                    .collect();
                // The paths are the folder and the name, so the names decide.
                let same_entries = self.old.as_ref().is_some_and(|old| {
                    old.len() == entries.len()
                        && old
                            .iter()
                            .zip(entries.iter())
                            .all(|(a, b)| a.name == b.name && a.is_folder == b.is_folder)
                });
                if same_entries {
                    Listing::Same
                } else {
                    Listing::New(entries)
                }
            }
            Err(error) => Listing::Failed(reason(&error).into()),
        };
        Done {
            folder: self.folder,
            listing,
            real,
        }
    }
}

/// `project::list` leaves out `.git` and `.DS_Store`, so the tree never lists them, and reports
/// for them change nothing.
fn hidden(name: &OsStr) -> bool {
    name == ".git" || name == ".DS_Store"
}

/// `path` is inside `folder`, not the folder itself.
fn inside(path: &Path, folder: &Path) -> bool {
    !same(path, folder) && path.starts_with(folder)
}

/// Compares the bytes. `Path::eq` compares component by component, and in a dev build it is ten
/// times slower.
fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str() == b.as_os_str()
}

#[cfg(test)]
mod tests;
