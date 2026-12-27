use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use verstack_project::{self as project, Change};

use super::*;

/// 2.5.3 and 2.5.4: a change on disk keeps the expanded folders, also a folder that a tool makes
/// again, and the selection by its path. A removed selected row passes the selection to the next
/// row of its folder, else to the previous row, else to the folder.
#[test]
fn a_change_on_disk_keeps_folders_open_and_moves_a_removed_selection() {
    let (_dir, root) = temp_root();
    fs::create_dir(root.join("a")).unwrap();
    for file in ["a/x.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(root.join(file), "").unwrap();
    }
    let (mut tree, job) = Tree::new(root.clone());
    settle(&mut tree, job);
    let job = tree.expand(&root.join("a"));
    settle(&mut tree, job);

    tree.select(&root.join("c.txt"));
    fs::remove_file(root.join("b.txt")).unwrap();
    fs::write(root.join("e.txt"), "").unwrap();
    report(&mut tree, &root, &["b.txt", "e.txt"]);
    assert_eq!(names(&tree), ["a/", " x.txt", "c.txt", "d.txt", "e.txt"]);
    assert_eq!(selected(&tree), Some(root.join("c.txt").as_path()));
    assert_eq!(tree.selected_index(), Some(3));

    fs::remove_file(root.join("c.txt")).unwrap();
    report(&mut tree, &root, &["c.txt"]);
    assert_eq!(selected(&tree), Some(root.join("d.txt").as_path()));

    tree.select(&root.join("e.txt"));
    fs::remove_file(root.join("e.txt")).unwrap();
    report(&mut tree, &root, &["e.txt"]);
    assert_eq!(selected(&tree), Some(root.join("d.txt").as_path()));

    tree.select(&root.join("a/x.txt"));
    fs::remove_file(root.join("a/x.txt")).unwrap();
    report(&mut tree, &root, &["a/x.txt"]);
    assert_eq!(names(&tree), ["a/", "d.txt"]);
    assert_eq!(selected(&tree), Some(root.join("a").as_path()));

    // A generator deletes `a`, and the tree sees it go. Then `mv a.new a` reports only the two
    // folders.
    fs::remove_dir_all(root.join("a")).unwrap();
    report(&mut tree, &root, &["a"]);
    fs::create_dir(root.join("a.new")).unwrap();
    fs::write(root.join("a.new/new.txt"), "").unwrap();
    fs::rename(root.join("a.new"), root.join("a")).unwrap();
    report(&mut tree, &root, &["a.new", "a"]);
    assert_eq!(names(&tree), ["a/", " new.txt", "d.txt"]);
}

/// Select In (2.4) expands folders that were never listed, so it ends after their listings. The mistake: the person
/// presses a key while a listing runs, and then the late reveal takes the selection back.
#[test]
fn a_reveal_waits_for_listings_and_gives_way_to_a_key() {
    let (_dir, root) = temp_root();
    for folder in ["a/b", "c"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    for file in ["a/b/x.txt", "c/z.txt", "y.txt"] {
        fs::write(root.join(file), "").unwrap();
    }
    let (mut tree, job) = Tree::new(root.clone());
    settle(&mut tree, job);

    let x = root.join("a/b/x.txt");
    let job = tree.reveal(&x);
    settle(&mut tree, job);
    assert_eq!(selected(&tree), Some(x.as_path()));
    assert!(tree.take_revealed());

    let job = tree.reveal(&root.join("c/z.txt"));
    tree.select_next();
    let chosen = selected(&tree).map(Path::to_path_buf);
    settle(&mut tree, job);
    assert_eq!(selected(&tree).map(Path::to_path_buf), chosen);
    assert!(!tree.take_revealed());
}

/// Trees break when changes on disk, listings, reports and clicks come in any order. After all
/// reports and listings, the rows are a fresh listing of the disk, and each folder that the person
/// expanded is still expanded. On the way, the first visible row stays at its place, and the
/// selection is on a row.
#[test]
fn random_changes_end_in_the_listing_of_the_disk() {
    // A defect needs a rare order of events. Short runs from many seeds find more of them than one
    // long run.
    for seed in 1..=16_u64 {
        random_run(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
    }
}

fn random_run(seed: u64) {
    const STEPS: usize = 250;
    // Few names, so that a path often comes back after it went away.
    const NAMES: [&str; 5] = ["a", "b", "c2", "c10", ".git"];

    let (_dir, root) = temp_root();
    // A link to a folder inside the project. The watcher reports the real paths of changes behind
    // it. The link and its target stay, so that the link never points to nothing: the watcher would
    // not report that.
    fs::create_dir(root.join("t")).unwrap();
    std::os::unix::fs::symlink(root.join("t"), root.join("l")).unwrap();
    let fixed = [root.join("t"), root.join("l")];

    let mut rng = Rng(seed);
    let (mut tree, job) = Tree::new(root.clone());
    let mut queued: Vec<Job> = job.into_iter().collect();
    let mut done: Vec<Done> = Vec::new();
    let mut reports: Vec<PathBuf> = Vec::new();
    // Folders that the test expanded and did not collapse since.
    let mut opened: HashSet<PathBuf> = HashSet::from([root.clone()]);

    for _ in 0..STEPS {
        let op = rng.below(16);
        // The walk of the disk takes the most time of a step.
        let (folders, entries) = if op <= 4 {
            disk(&root)
        } else {
            Default::default()
        };
        let movable: Vec<PathBuf> = entries
            .iter()
            .filter(|path| !fixed.contains(path))
            .cloned()
            .collect();
        let rows: Vec<Row> = tree.rows().to_vec();
        let folder_rows = |expanded: bool| -> Vec<PathBuf> {
            rows.iter()
                .filter(|row| row.kind == Kind::Folder { expanded })
                .map(|row| row.path.to_path_buf())
                .collect()
        };
        match op {
            0..=2 if entries.len() < 40 => {
                let path = rng.pick(&folders).unwrap().join(rng.pick(&NAMES).unwrap());
                if fs::symlink_metadata(&path).is_err() {
                    if rng.below(3) == 0 {
                        fs::create_dir(&path).unwrap();
                    } else {
                        fs::write(&path, "").unwrap();
                    }
                    reports.push(path);
                }
            }
            3 => {
                if let Some(path) = rng.pick(&movable) {
                    if fs::symlink_metadata(path).unwrap().is_dir() {
                        fs::remove_dir_all(path).unwrap();
                    } else {
                        fs::remove_file(path).unwrap();
                    }
                    reports.push(path.clone());
                }
            }
            4 => {
                // Also over an entry that exists, as `mv a.new a` does. The system refuses some of
                // them.
                if let Some(from) = rng.pick(&movable) {
                    let to = rng.pick(&folders).unwrap().join(rng.pick(&NAMES).unwrap());
                    if !fixed.contains(&to) && fs::rename(from, &to).is_ok() {
                        reports.extend([from.clone(), to]);
                    }
                }
            }
            5 => {
                if let Some(path) = rng.pick(&folder_rows(false)) {
                    queued.extend(tree.expand(path));
                    opened.insert(path.clone());
                }
            }
            6 => {
                if let Some(path) = rng.pick(&folder_rows(true)) {
                    tree.collapse(path);
                    opened.remove(path);
                }
            }
            7 => {
                let entry_rows: Vec<&Row> = rows.iter().filter(|row| row.is_entry()).collect();
                if let Some(row) = rng.pick(&entry_rows) {
                    tree.select(&row.path);
                }
            }
            9 => match rng.below(4) {
                0 => tree.select_next(),
                1 => tree.select_previous(),
                2 => queued.extend(tree.right()),
                _ => {
                    // ← can collapse the selected folder. The view refreshes before each command.
                    refresh(&mut tree, &mut rng);
                    if let Some(path) = selected(&tree) {
                        opened.remove(path);
                    }
                    tree.left();
                }
            },
            10 if !reports.is_empty() => {
                let change = if rng.below(100) == 0 {
                    reports.clear();
                    Change::Everything
                } else {
                    let count = 1 + rng.below(reports.len());
                    Change::Paths(reports.drain(..count).collect())
                };
                queued.extend(tree.changed(&change));
            }
            11 | 12 if !queued.is_empty() => {
                // A listing reads the disk now, and its result comes later.
                let job = queued.swap_remove(rng.below(queued.len()));
                done.push(job.run());
            }
            13 if !done.is_empty() => {
                let result = done.swap_remove(rng.below(done.len()));
                queued.extend(tree.listed(result));
            }
            14 => {
                if let Some(job) = rng.pick(&queued) {
                    let folder = job.folder().to_path_buf();
                    tree.show_loading(&folder);
                }
            }
            _ => refresh(&mut tree, &mut rng),
        }
    }

    // All reports come, and all listings end.
    queued.extend(tree.changed(&Change::Paths(std::mem::take(&mut reports))));
    while !queued.is_empty() || !done.is_empty() {
        for result in std::mem::take(&mut done) {
            queued.extend(tree.listed(result));
        }
        done.extend(queued.drain(..).map(Job::run));
    }
    refresh(&mut tree, &mut rng);
    assert_eq!(actual(&tree), expected(&tree, &root), "seed {seed:#x}");
    for path in &opened {
        let row = tree
            .rows()
            .iter()
            .find(|row| *row.path == **path && matches!(row.kind, Kind::Folder { .. }));
        if let Some(row) = row {
            assert_eq!(
                row.kind,
                Kind::Folder { expanded: true },
                "{path:?} collapsed by itself"
            );
        }
    }

    // Collapsed folders stay listed, so they must be current too (2.5.1).
    while let Some(row) = tree
        .rows()
        .iter()
        .find(|row| row.kind == Kind::Folder { expanded: false })
    {
        let path = row.path.clone();
        let job = tree.expand(&path);
        settle(&mut tree, job);
    }
    assert_eq!(actual(&tree), expected(&tree, &root), "seed {seed:#x}");
}

fn actual(tree: &Tree) -> Vec<(PathBuf, usize, Kind)> {
    tree.rows()
        .iter()
        .map(|row| (row.path.to_path_buf(), row.depth, row.kind.clone()))
        .collect()
}

/// Builds the rows like the view does at the start of a frame, from a random first visible row, and
/// checks the first visible row and the selection.
fn refresh(tree: &mut Tree, rng: &mut Rng) {
    let rows = tree.rows();
    let top = rng.below(rows.len().max(1));
    let anchor = rows
        .iter()
        .enumerate()
        .skip(top)
        .find(|(_, row)| row.is_entry())
        .map(|(ix, row)| (row.path.clone(), ix - top));
    let moved = tree.refresh(top);
    if let Some((path, above)) = anchor
        && let Some(ix) = tree
            .rows()
            .iter()
            .position(|row| row.is_entry() && row.path == path)
    {
        assert_eq!(
            moved.unwrap_or(top),
            ix.saturating_sub(above),
            "the first visible row moved"
        );
    }
    if let Some(ix) = tree.selected_index() {
        assert!(
            tree.rows()[ix].is_entry(),
            "the selection is not on a file or folder"
        );
    }
}

/// The path of the selected row, as the last refresh found it.
fn selected(tree: &Tree) -> Option<&Path> {
    tree.selected_index().map(|ix| &*tree.rows()[ix].path)
}

/// The rows of the folders that the tree shows expanded, from a fresh listing of the disk.
fn expected(tree: &Tree, root: &Path) -> Vec<(PathBuf, usize, Kind)> {
    fn walk(
        folder: &Path,
        depth: usize,
        open: &HashSet<PathBuf>,
        rows: &mut Vec<(PathBuf, usize, Kind)>,
    ) {
        match project::list(folder) {
            Ok(entries) => {
                for entry in entries {
                    let is_open = entry.is_folder && open.contains(&entry.path);
                    let kind = if entry.is_folder {
                        Kind::Folder { expanded: is_open }
                    } else {
                        Kind::File
                    };
                    rows.push((entry.path.clone(), depth, kind));
                    if is_open {
                        walk(&entry.path, depth + 1, open, rows);
                    }
                }
            }
            Err(error) => rows.push((
                folder.to_path_buf(),
                depth,
                Kind::Failed(reason(&error).into()),
            )),
        }
    }
    let open: HashSet<PathBuf> = tree
        .rows()
        .iter()
        .filter(|row| row.kind == Kind::Folder { expanded: true })
        .map(|row| row.path.to_path_buf())
        .collect();
    let mut rows = vec![(
        root.to_path_buf(),
        0,
        Kind::Folder {
            expanded: open.contains(root),
        },
    )];
    if open.contains(root) {
        walk(root, 1, &open, &mut rows);
    }
    rows
}

/// The folders on disk with the root, and all entries without it, in a fixed order. Links are
/// entries, not folders, so that a change is never made through a link.
fn disk(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut folders = vec![root.to_path_buf()];
    let mut entries = Vec::new();
    let mut ix = 0;
    while ix < folders.len() {
        let mut paths: Vec<PathBuf> = fs::read_dir(&folders[ix])
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        paths.sort();
        for path in paths {
            if fs::symlink_metadata(&path).unwrap().is_dir() {
                folders.push(path.clone());
            }
            entries.push(path);
        }
        ix += 1;
    }
    (folders, entries)
}

/// Runs the listings, and the listings that they ask for, until none is left.
fn settle(tree: &mut Tree, jobs: impl IntoIterator<Item = Job>) {
    let mut jobs: Vec<Job> = jobs.into_iter().collect();
    while let Some(job) = jobs.pop() {
        jobs.extend(tree.listed(job.run()));
    }
    tree.refresh(0);
}

fn report(tree: &mut Tree, root: &Path, paths: &[&str]) {
    let jobs = tree.changed(&Change::Paths(
        paths.iter().map(|path| root.join(path)).collect(),
    ));
    settle(tree, jobs);
}

/// The rows under the root, with a space for each level.
fn names(tree: &Tree) -> Vec<String> {
    tree.rows()[1..]
        .iter()
        .map(|row| {
            let slash = if matches!(row.kind, Kind::Folder { .. }) {
                "/"
            } else {
                ""
            };
            format!("{}{}{slash}", " ".repeat(row.depth - 1), row.name)
        })
        .collect()
}

/// The watcher reports real paths, and `/var` on macOS is a link.
fn temp_root() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    (dir, root)
}

/// xorshift64: the same seed gives the same run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }
}
