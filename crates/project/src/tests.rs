use std::{
    fs, panic,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

use super::*;

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A save without an edit must not change line ends, the byte order mark or the last line break.
/// The editor must see `\n` at the end of each line, and `\r` only where the file mixes line ends.
/// The state that `write` returns must match the file, or the next save is refused. The hash is
/// made of parts of other sizes in `read`, `write` and `status`.
#[test]
fn write_after_read_keeps_the_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let large = "more than one part of io::copy\r\n".repeat(1000);
    let files: [&[u8]; 11] = [
        b"",
        b"no line break",
        b"lf\nlf\n",
        b"crlf\r\ncrlf",
        b"mixed\r\nlf\ncrlf\r\n",
        b"cr\ronly\n",
        b"cr before crlf\r\r\n",
        b"\xEF\xBB\xBFbom\r\n",
        b"\xEF\xBB\xBF",
        "Привет, 👋\n".as_bytes(),
        large.as_bytes(),
    ];
    for (i, bytes) in files.into_iter().enumerate() {
        let path = dir.path().join(i.to_string());
        fs::write(&path, bytes).unwrap();
        let file = read(&path).unwrap();
        let state = write(&path, [file.text.as_str()], file.format, Some(&file.disk)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes, "file {i}");
        assert_eq!(status(&path, &state).unwrap(), DiskStatus::Same, "file {i}");
    }

    let text = |i: usize| {
        let file = read(&dir.path().join(i.to_string())).unwrap();
        (file.text, file.format.line_ending, file.format.bom)
    };
    assert_eq!(text(3), ("crlf\ncrlf".into(), LineEnding::CrLf, false));
    assert_eq!(
        text(4),
        ("mixed\r\nlf\ncrlf\r\n".into(), LineEnding::Lf, false)
    );
    assert_eq!(text(7), ("bom\n".into(), LineEnding::CrLf, true));
}

/// A binary file opened as text would be broken by the next save.
#[test]
fn binary_file_is_not_text() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [("nul", b"text\0" as &[u8]), ("latin1", b"caf\xE9")] {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        assert!(matches!(read(&path), Err(ReadError::NotText)), "{name}");
    }
}

/// `status` must see a change that keeps the size and the time,
/// and must not see a change when only the time is new.
#[test]
fn status_compares_the_content_not_the_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "one").unwrap();
    let known = read(&path).unwrap().disk;
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let set_time = |time| {
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
    };

    set_time(time + Duration::from_secs(60));
    assert_eq!(status(&path, &known).unwrap(), DiskStatus::Same);

    // A program that puts the old time back after a change.
    fs::write(&path, "two").unwrap();
    set_time(time);
    assert_eq!(status(&path, &known).unwrap(), DiskStatus::Changed);

    fs::remove_file(&path).unwrap();
    assert_eq!(status(&path, &known).unwrap(), DiskStatus::Deleted);
}

/// A save must not replace a state that the user did not see. A refused save changes nothing.
#[test]
fn write_over_a_change_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "mine").unwrap();
    let file = read(&path).unwrap();

    // Another program writes the same number of bytes.
    fs::write(&path, "them").unwrap();
    let result = write(&path, ["new"], file.format, Some(&file.disk));
    assert!(matches!(result, Err(WriteError::Changed)));
    // `None` means that there must be no file.
    let result = write(&path, ["new"], file.format, None);
    assert!(matches!(result, Err(WriteError::Changed)));
    assert_eq!(fs::read_to_string(&path).unwrap(), "them");

    // A deleted file is a change too: the save does not bring it back.
    fs::remove_file(&path).unwrap();
    let result = write(&path, ["new"], file.format, Some(&file.disk));
    assert!(matches!(result, Err(WriteError::Changed)));
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

/// A failure in the middle of a save must leave the old file whole and no temporary file.
/// A write in place would leave a part of the new text.
#[test]
fn failed_write_keeps_the_old_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "old text").unwrap();
    let file = read(&path).unwrap();

    let text = ["new", "text"].into_iter().map(|chunk| match chunk {
        "text" => panic!("a failure in the middle of the save"),
        chunk => chunk,
    });
    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        write(&path, text, file.format, Some(&file.disk))
    }));
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "old text");
    assert_eq!(names(dir.path()), ["file"]);
}

/// A save must write through a symbolic link and keep the mode: a script must not lose `+x`.
/// A file that the user cannot write must stay as it is, although the rename could replace it.
/// A new file must get the usual mode, not the 0600 of a temporary file.
/// Fails when the tests run as root, because root can write each file.
#[cfg(unix)]
#[test]
fn write_keeps_the_link_and_the_mode() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("run.sh");
    fs::write(&script, "echo 1\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o754)).unwrap();
    let link = dir.path().join("link.sh");
    symlink("run.sh", &link).unwrap();

    let file = read(&link).unwrap();
    write(&link, ["echo 2\n"], file.format, Some(&file.disk)).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo 2\n");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(&script), 0o754);

    fs::set_permissions(&script, fs::Permissions::from_mode(0o444)).unwrap();
    let file = read(&link).unwrap();
    let result = write(&link, ["echo 3\n"], file.format, Some(&file.disk));
    assert!(
        matches!(result, Err(WriteError::Io(err)) if err.kind() == io::ErrorKind::PermissionDenied)
    );
    assert_eq!(fs::read_to_string(&script).unwrap(), "echo 2\n");

    let usual = dir.path().join("usual");
    fs::write(&usual, "").unwrap();
    let new = dir.path().join("new");
    write(&new, ["new"], file.format, None).unwrap();
    assert_eq!(mode(&new), mode(&usual));
    assert_eq!(names(dir.path()), ["link.sh", "new", "run.sh", "usual"]);
}

/// The Project tool window must show folders first, and numbers in names by value.
#[cfg(unix)]
#[test]
fn list_puts_folders_first_in_natural_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["src", "Zeta", ".git"] {
        fs::create_dir(root.join(folder)).unwrap();
    }
    for file in ["file10", "file2", "B", "a", ".DS_Store"] {
        fs::write(root.join(file), "").unwrap();
    }
    std::os::unix::fs::symlink("src", root.join("link")).unwrap();

    let names: Vec<String> = list(root).unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["link", "src", "Zeta", "a", "B", "file2", "file10"]);
}

/// Editors and git replace a file by a rename. The path of the change must start with the root
/// as the caller wrote it, also when the root goes through a symbolic link.
/// A new folder in the place of the root must make the caller look at everything again.
#[cfg(unix)]
#[test]
fn watch_sees_a_replaced_file_and_a_replaced_root() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    fs::create_dir(&real).unwrap();
    let root = dir.path().join("root");
    std::os::unix::fs::symlink("real", &root).unwrap();
    let file = root.join("file");
    fs::write(&file, "old").unwrap();

    let (sender, changes) = mpsc::channel();
    let _watcher = watch(&root, move |change| {
        let _ = sender.send(change);
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let wait_for = |what: &str, expected: &dyn Fn(&Change) -> bool| loop {
        match changes.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(change) if expected(&change) => break,
            Ok(_) => {}
            Err(err) => panic!("no change of {what}: {err}"),
        }
    };

    fs::write(root.join("file.tmp"), "new").unwrap();
    fs::rename(root.join("file.tmp"), &file).unwrap();
    wait_for(
        "the file",
        &|change| matches!(change, Change::Paths(paths) if paths.contains(&file)),
    );

    fs::rename(&real, dir.path().join("old")).unwrap();
    fs::create_dir(&real).unwrap();
    wait_for("the root", &|change| *change == Change::Everything);
}

/// The files and renames of a save, as the caller gives them.
struct Plan {
    writes: Vec<(PathBuf, String, Format, Option<DiskState>)>,
    moves: Vec<(PathBuf, PathBuf)>,
}

impl Plan {
    fn writes(&self) -> Vec<NewText<[&str; 1]>> {
        (self.writes.iter())
            .map(|(path, text, format, expected)| NewText {
                path: path.clone(),
                text: [text.as_str()],
                format: *format,
                expected: expected.clone(),
            })
            .collect()
    }

    fn moves(&self) -> Vec<Move> {
        (self.moves.iter())
            .map(|(from, to)| Move {
                from: from.clone(),
                to: to.clone(),
            })
            .collect()
    }

    fn save(&self) -> Result<Vec<DiskState>, CommitError> {
        let prepared = prepare(self.writes(), self.moves());
        let prepared = prepared.map_err(|failed| CommitError {
            failed,
            kept: Vec::new(),
        })?;
        prepared.commit()
    }
}

/// An edit of each file adds a line.
fn edited(root: &Path, names: &[&str]) -> Vec<(PathBuf, String, Format, Option<DiskState>)> {
    (names.iter())
        .map(|name| {
            let path = root.join(name);
            let file = read(&path).unwrap();
            (path, file.text + "// new\n", file.format, Some(file.disk))
        })
        .collect()
}

/// Each entry of a folder with its mode and its bytes, or the target of a link.
#[cfg(unix)]
fn tree(root: &Path) -> std::collections::BTreeMap<PathBuf, (u32, Vec<u8>)> {
    use std::os::unix::fs::PermissionsExt;

    let mut entries = std::collections::BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let bytes = if meta.is_symlink() {
                fs::read_link(&path)
                    .unwrap()
                    .into_os_string()
                    .into_encoded_bytes()
            } else if meta.is_dir() {
                folders.push(path.clone());
                Vec::new()
            } else {
                fs::read(&path).unwrap()
            };
            let relative = path.strip_prefix(root).unwrap().to_owned();
            entries.insert(relative, (meta.permissions().mode(), bytes));
        }
    }
    entries
}

/// A save of many files must change all of them or none. A failure or a panic at any point of the three phases
/// must leave each byte, mode and name as it was, and no temporary file. A take-back that misses one step, or a
/// temporary file that a rename of its folder moved, shows here.
#[cfg(unix)]
#[test]
fn a_failure_at_any_point_of_a_save_leaves_the_folder_as_it_was() {
    use std::{cell::Cell, os::unix::fs::PermissionsExt, rc::Rc};

    let fixture = |root: &Path| {
        fs::create_dir(root.join("m")).unwrap();
        fs::create_dir(root.join("d")).unwrap();
        fs::write(root.join("run.sh"), "echo 1\n").unwrap();
        fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o754)).unwrap();
        std::os::unix::fs::symlink("run.sh", root.join("link.sh")).unwrap();
        fs::write(root.join("m/f0.rs"), "pub fn g() {}\n").unwrap();
        fs::write(root.join("d/x.rs"), b"\xEF\xBB\xBFfn x() {\r\n}\r\n").unwrap();
        let mut writes = edited(root, &["link.sh", "m/f0.rs", "d/x.rs"]);
        let format = Format {
            line_ending: LineEnding::Lf,
            bom: false,
        };
        writes.push((root.join("m/new.rs"), "new\n".into(), format, None));
        let moves = vec![
            (root.join("m/f0.rs"), root.join("m/g0.rs")),
            (root.join("d"), root.join("e")),
        ];
        Plan { writes, moves }
    };
    for panics in [false, true] {
        for point in 0.. {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let plan = fixture(&root);
            let before = tree(&root);
            let passed = Rc::new(Cell::new(0));
            let count = passed.clone();
            save::HOOK.set(Some(Box::new(move |name, _| {
                count.set(count.get() + 1);
                match count.get() == point + 1 {
                    true if panics => panic!("a panic at point {point}, {name}"),
                    true => Err(io::Error::other("a failure")),
                    false => Ok(()),
                }
            })));
            let result = panic::catch_unwind(panic::AssertUnwindSafe(|| plan.save()));
            save::HOOK.set(None);
            if passed.get() <= point {
                assert!(matches!(result, Ok(Ok(_))), "{result:?}");
                break;
            }
            if let Ok(result) = result {
                assert!(result.is_err_and(|error| error.kept.is_empty()));
            }
            assert_eq!(tree(&root), before, "point {point}, panics {panics}");
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fixture(&root).save().unwrap();
    let text = |name: &str| fs::read(root.join(name)).unwrap();
    assert_eq!(text("run.sh"), b"echo 1\n// new\n");
    assert_eq!(text("m/g0.rs"), b"pub fn g() {}\n// new\n");
    assert_eq!(text("e/x.rs"), b"\xEF\xBB\xBFfn x() {\r\n}\r\n// new\r\n");
    assert_eq!(text("m/new.rs"), b"new\n");
    assert!(
        fs::symlink_metadata(root.join("link.sh"))
            .unwrap()
            .is_symlink()
    );
    let mode = |name: &str| fs::metadata(root.join(name)).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode("run.sh"), 0o754);
    assert_eq!(names(&root), ["e", "link.sh", "m", "run.sh"]);
    assert_eq!(names(&root.join("m")), ["g0.rs", "new.rs"]);
    assert_eq!(names(&root.join("e")), ["x.rs"]);
}

/// A change that another program makes after phase 2 must stay: before a file takes its place, and also after,
/// while the save takes the file back. If the step back fails, the temporary file keeps that text, and the error
/// of `write` names it.
#[test]
fn a_change_by_another_program_is_never_lost() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let plan = || {
        for name in ["a", "b", "c"] {
            fs::write(root.join(name), "old").unwrap();
        }
        Plan {
            writes: edited(&root, &["a", "b", "c"]),
            moves: Vec::new(),
        }
    };
    let text = |name: &str| fs::read_to_string(root.join(name)).unwrap();

    let first = plan();
    let prepared = prepare(first.writes(), []).unwrap();
    fs::write(root.join("b"), "own").unwrap();
    let error = prepared.commit().unwrap_err();
    assert!(matches!(error.failed.error, WriteError::Changed));
    assert_eq!(error.failed.path, root.join("b"));
    assert!(error.kept.is_empty());
    assert_eq!([text("a"), text("b"), text("c")], ["old", "own", "old"]);
    assert_eq!(names(&root), ["a", "b", "c"]);

    let second = plan();
    let other = root.join("a");
    save::HOOK.set(Some(Box::new(move |name, path| {
        match name == "swapped" && path.ends_with("c") {
            true => {
                fs::write(&other, "them")?;
                Err(io::Error::other("a failure"))
            }
            false => Ok(()),
        }
    })));
    let error = second.save().unwrap_err();
    save::HOOK.set(None);
    assert_eq!(error.failed.path, root.join("c"));
    let [kept] = &error.kept[..] else {
        panic!("{:?}", error.kept)
    };
    assert!(matches!(kept.error, WriteError::Changed));
    assert_eq!(kept.path, root.join("a"));
    assert_eq!([text("a"), text("b"), text("c")], ["them", "old", "old"]);
    assert_eq!(names(&root), ["a", "b", "c"]);

    let third = plan();
    let prepared = prepare(third.writes(), []).unwrap();
    fs::write(root.join("b"), "own").unwrap();
    save::HOOK.set(Some(Box::new(|name, path| {
        match name == "swapping back" && path.ends_with("b") {
            true => Err(io::Error::other("a failure")),
            false => Ok(()),
        }
    })));
    let error = prepared.commit().unwrap_err();
    save::HOOK.set(None);
    let [kept] = &error.kept[..] else {
        panic!("{:?}", error.kept)
    };
    assert_eq!(fs::read_to_string(&kept.path).unwrap(), "own");
    assert_eq!(text("b"), "old// new\n");
    fs::remove_file(&kept.path).unwrap();

    let file = read(&root.join("a")).unwrap();
    let other = root.join("a");
    save::HOOK.set(Some(Box::new(move |name, _| match name {
        "compared" => fs::write(&other, "own"),
        "swapping back" => Err(io::Error::other("a failure")),
        _ => Ok(()),
    })));
    let result = write(&root.join("a"), ["new"], file.format, Some(&file.disk));
    save::HOOK.set(None);
    let Err(WriteError::Io(error)) = result else {
        panic!("{result:?}")
    };
    let temp = (fs::read_dir(&root).unwrap())
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(".tmp"))
        .unwrap();
    assert!(
        error.to_string().contains(&*temp.to_string_lossy()),
        "{error}"
    );
    assert_eq!(fs::read_to_string(&temp).unwrap(), "own");
}

/// A rename must never replace a file or a folder, but a change of the letter case is a rename of the same one.
/// Two paths of one file in a save would write it twice.
#[cfg(unix)]
#[test]
fn a_rename_never_replaces_another_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(root.join("a.rs"), "a").unwrap();
    fs::write(root.join("b.rs"), "b").unwrap();
    fs::create_dir(root.join("m")).unwrap();
    fs::create_dir(root.join("n")).unwrap();
    let moved = |from: &str, to: &str| {
        let plan = Plan {
            writes: Vec::new(),
            moves: vec![(root.join(from), root.join(to))],
        };
        plan.save().map_err(|error| error.failed)
    };
    let before = tree(&root);
    let refused = |result: Result<_, SaveError>, path: &str| matches!(result, Err(SaveError { path: at, error: WriteError::Changed }) if at == root.join(path));
    assert!(refused(moved("a.rs", "b.rs"), "b.rs"));
    assert!(refused(moved("m", "n"), "n"));
    assert_eq!(tree(&root), before);

    fs::hard_link(root.join("a.rs"), root.join("h.rs")).unwrap();
    assert!(refused(moved("a.rs", "h.rs"), "h.rs"));
    fs::remove_file(root.join("h.rs")).unwrap();

    moved("a.rs", "A.rs").unwrap();
    moved("m", "M").unwrap();
    assert_eq!(names(&root), ["A.rs", "M", "b.rs", "n"]);

    std::os::unix::fs::symlink("b.rs", root.join("l.rs")).unwrap();
    let plan = Plan {
        writes: edited(&root, &["b.rs", "l.rs"]),
        moves: Vec::new(),
    };
    let error = plan.save().unwrap_err();
    assert!(
        matches!(error.failed.error, WriteError::Io(error) if error.kind() == io::ErrorKind::InvalidInput)
    );
    assert_eq!(fs::read_to_string(root.join("b.rs")).unwrap(), "b");
    assert_eq!(names(&root), ["A.rs", "M", "b.rs", "l.rs", "n"]);
}
